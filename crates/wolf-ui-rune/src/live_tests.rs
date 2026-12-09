//! Live integration test against a running dev Wolf.
//!
//! ```sh
//! WOLF_SOCKET_PATH=/tmp/sockets/wolf.sock cargo test -- --ignored
//! ```
//!
//! The `State` entry points (`load_profiles`, `load_apps`) need a running Rune runtime because
//! they push results back through `AppHandle::update`. This test instead drives the tokio runtime
//! directly and calls the same `fetch_profiles` / `fetch_apps` functions those loaders run off the
//! UI thread, which is where all the HTTP, JSON parsing and image-inspection logic lives. The
//! state transitions on top of the fetched data are covered by the unit tests.

#[test]
#[ignore = "needs the dev Wolf API; takes ~16 s"]
fn live_wolf_refreshes_the_apps_screen_on_the_timer() {
    use rune::{App, AppSpec, Env};

    unsafe {
        std::env::set_var("WOLF_SOCKET_PATH", "/tmp/sockets/wolf.sock");
    }

    let spec = AppSpec {
        setup: Some(crate::images::setup),
        poll: Some(crate::state::poll),
        ..AppSpec::new(
            "live-poll",
            (1280.0, 720.0),
            crate::state::State::default,
            crate::root_view,
        )
    };
    let app = App::new(spec);
    let handle = app.handle();
    let mut rt = app
        .on_ready(move |_| {
            let api = crate::api::Api::start(handle.clone());
            handle.update(move |s, tx| {
                tx.instant();
                s.api = Some(api);
                crate::domain::on_services_started(s);
            });
        })
        .headless_runtime_with_on_ready((1280.0, 720.0), Env::new(true, 1.0));

    let wait = |rt: &mut rune::Runtime<crate::state::State>,
                ready: &dyn Fn(&crate::state::State) -> bool| {
        for _ in 0..400 {
            std::thread::sleep(std::time::Duration::from_millis(25));
            rt.frame(1.0 / 60.0);
            if ready(&rt.state) {
                return true;
            }
        }
        false
    };
    assert!(
        wait(&mut rt, &|s| s.domain.profiles_ready().is_some()),
        "profiles load from the dev Wolf"
    );
    let profile_id = rt
        .state
        .domain
        .profiles_ready()
        .and_then(|profiles| {
            profiles
                .profiles()
                .iter()
                .find(|profile| !profile.apps.is_empty())
                .map(|profile| profile.id.clone())
        })
        .expect("dev Wolf has a profile with apps");
    let navigate_id = profile_id.clone();
    rt.update(move |s, tx| {
        crate::screens::navigate(
            s,
            tx,
            crate::state::Screen::ProfileApps {
                profile_id: navigate_id.clone(),
            },
        );
    });
    assert!(
        wait(&mut rt, &|s| {
            matches!(
                s.domain.apps(&profile_id),
                Some(crate::domain::Loadable::Ready(_))
            )
        }),
        "apps load from the dev Wolf"
    );

    let first_due = rt.state.apps.poll_due.expect("the apps timer is armed");
    let revision_before = rt.state.domain.apps_revision;
    let mut now = 0.0;
    rt.update(|_, tx| now = tx.clock());
    // Advance the virtual clock to the deadline: the tick starts the live refresh, re-arms the
    // next interval and draws nothing because the data has not changed yet.
    let drew = rt.frame(first_due - now + 0.05);
    let second_due = rt.state.apps.poll_due.expect("the timer re-arms");
    let in_flight = rt.state.domain.apps_in_flight(&profile_id);
    println!(
        "live poll: apps timer {first_due:.2} -> {second_due:.2}; refresh in flight={in_flight}; drew={drew}"
    );
    assert!(
        second_due > first_due + 14.0,
        "a timed refresh ran and armed the next 15 s tick ({first_due:.2} -> {second_due:.2})"
    );
    assert!(
        in_flight,
        "the due tick asked the live Wolf for the apps again"
    );

    let started = std::time::Instant::now();
    while rt.state.domain.apps_in_flight(&profile_id)
        && started.elapsed() < std::time::Duration::from_secs(5)
    {
        std::thread::sleep(std::time::Duration::from_millis(25));
        rt.frame(1.0 / 60.0);
    }
    println!(
        "live poll: refresh landed after {:.2} s; apps_revision {revision_before} -> {}; ready={}",
        started.elapsed().as_secs_f64(),
        rt.state.domain.apps_revision,
        rt.state.domain.apps_ready(&profile_id).is_some()
    );
    assert!(
        !rt.state.domain.apps_in_flight(&profile_id),
        "the live refresh landed"
    );
    assert!(
        rt.state.domain.apps_ready(&profile_id).is_some(),
        "the live refresh kept the library loaded"
    );
}

#[test]
#[ignore = "needs the dev Wolf API; run with WOLF_SOCKET_PATH=/tmp/sockets/wolf.sock cargo test -- --ignored"]
fn loads_profiles_and_apps_from_live_wolf() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    let api = wolf_api::client().expect("build Wolf client from WOLF_SOCKET_PATH");

    runtime.block_on(async move {
        let (profiles, lobbies) = crate::domain::profiles::fetch_profiles(&api)
            .await
            .expect("live Wolf returns profiles and lobbies");
        assert!(!profiles.is_empty(), "dev Wolf has profiles");
        assert!(
            lobbies.iter().all(|lobby| lobby.multi_user),
            "the profiles loader keeps only multi-user lobbies"
        );
        println!(
            "live profiles: {} ({:?})",
            profiles.profiles().len(),
            profiles
                .profiles()
                .iter()
                .map(|profile| profile.id.as_str())
                .collect::<Vec<_>>()
        );

        let target = profiles
            .profiles()
            .iter()
            .find(|profile| !profile.apps.is_empty())
            .expect("dev Wolf has at least one profile with apps");
        let data = crate::domain::apps::fetch_apps(&api, &target.id)
            .await
            .expect("live Wolf returns apps for the profile");
        assert_eq!(
            data.apps.len(),
            target.apps.len(),
            "fetch_apps returns the profile's apps"
        );
        assert!(
            data.images.len() <= data.apps.len(),
            "image availability is deduplicated per image"
        );
        println!(
            "live profile {:?}: {} apps, {} docker images checked",
            target.id,
            data.apps.len(),
            data.images.len()
        );
    });
}
