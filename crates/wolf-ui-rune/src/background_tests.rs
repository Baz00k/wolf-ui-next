//! What the app does on the wire and on screen while nobody touches it, against a stand-in Wolf
//! ([`crate::mock_wolf`]): the one event listener, idle refreshes, and redraws.

use std::cell::Cell;
use std::time::Duration;

use rune::{App, AppSpec, Cx, El, Env, Runtime};

use crate::api::Api;
use crate::mock_wolf::MockWolf;
use crate::state::{Screen, State};

const SESSION_ID: &str = "4242";
const ALICE: &str = crate::dev::fixtures::ALICE_PROFILE_ID;

thread_local! {
    /// Root view builds on this test's thread.
    static VIEWS: Cell<usize> = const { Cell::new(0) };
}

fn counting_view(s: &State, cx: &mut Cx<State>) -> El {
    VIEWS.with(|views| views.set(views.get() + 1));
    crate::root_view(s, cx)
}

fn views() -> usize {
    VIEWS.with(Cell::get)
}

/// The production app (poll hook, services on ready) talking to `wolf`, as session 4242 with
/// every settings permission.
fn app(wolf: &MockWolf) -> Runtime<State> {
    let client = wolf.client();
    let spec = AppSpec {
        poll: Some(crate::state::poll),
        ..AppSpec::new("background", (1280.0, 720.0), State::default, counting_view)
    };
    let app = App::new(spec);
    let handle = app.handle();
    let mut rt = app
        .on_ready(move |_| {
            let api = Api::with_client(handle.clone(), client.clone());
            handle.update(move |s, tx| {
                tx.instant();
                s.api = Some(api);
                crate::domain::on_services_started(s);
                s.domain.session_id = Ok(SESSION_ID.to_string());
                s.domain.permissions = crate::permissions::Permissions::all();
            });
        })
        .headless_runtime_with_on_ready((1280.0, 720.0), Env::new(true, 1.0));
    assert!(
        pump(&mut rt, |s| s.domain.profiles_ready().is_some()),
        "profiles load from the stand-in Wolf"
    );
    assert!(
        wolf.wait(|| wolf.event_streams() == 1),
        "the event stream opens"
    );
    rt
}

/// Run short frames (1 ms of frame clock each) until `ready`, for up to five seconds of real
/// time, so network replies land without the frame clock reaching any timer.
fn pump(rt: &mut Runtime<State>, ready: impl Fn(&State) -> bool) -> bool {
    for _ in 0..1000 {
        rt.frame(0.001);
        if ready(&rt.state) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

/// Let focus, layout and the first commits finish before counting anything.
fn settle(rt: &mut Runtime<State>) {
    for _ in 0..30 {
        rt.frame(0.001);
    }
}

fn navigate(rt: &mut Runtime<State>, to: Screen) {
    rt.update(move |s, tx| crate::screens::navigate(s, tx, to));
}

fn apps_ready(s: &State) -> bool {
    s.domain.apps_ready(ALICE).is_some()
}

#[test]
fn one_event_listener_serves_every_screen_and_pair_requests_reach_settings() {
    let wolf = MockWolf::start();
    let mut rt = app(&wolf);

    navigate(
        &mut rt,
        Screen::ProfileApps {
            profile_id: ALICE.to_string(),
        },
    );
    assert!(pump(&mut rt, apps_ready));
    navigate(&mut rt, Screen::Profiles);
    assert!(pump(&mut rt, |s| s.domain.profiles_ready().is_some()));
    navigate(&mut rt, Screen::Settings);
    assert!(pump(&mut rt, |s| {
        s.domain.pairing.requests.data.ready().is_some()
    }));
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(
        wolf.event_streams(),
        1,
        "Profiles -> apps -> back -> Settings keeps the one connection: {:?}",
        wolf.log()
    );

    let listed = wolf.count("GET /api/v1/pair/pending");
    wolf.set_pending(
        r#"{"success":true,"requests":[{"client_ip":"192.168.1.77","pair_secret":"s"}]}"#,
    );
    wolf.push_event(
        "wolf::core::events::PairSignal",
        r#"{"client_ip":"192.168.1.77","host_ip":"192.168.1.2"}"#,
    );
    assert!(
        pump(&mut rt, |s| {
            s.domain
                .pairing
                .requests
                .data
                .ready()
                .is_some_and(|requests| requests.iter().any(|r| r.client_ip == "192.168.1.77"))
        }),
        "the pair request reaches the open Settings page"
    );
    assert_eq!(wolf.count("GET /api/v1/pair/pending"), listed + 1);
    assert_eq!(wolf.event_streams(), 1);
}

#[test]
fn a_pair_request_away_from_settings_fetches_nothing() {
    let wolf = MockWolf::start();
    let mut rt = app(&wolf);
    settle(&mut rt);
    let views_before = views();

    wolf.push_event(
        "wolf::core::events::PairSignal",
        r#"{"client_ip":"192.168.1.77","host_ip":"192.168.1.2"}"#,
    );
    std::thread::sleep(Duration::from_millis(100));
    for _ in 0..20 {
        assert!(!rt.frame(0.001), "nothing on the profiles screen changed");
    }
    assert_eq!(wolf.count("GET /api/v1/pair/pending"), 0);
    assert_eq!(views(), views_before, "and the view was not rebuilt");
}

#[test]
fn an_unchanged_refresh_does_not_rebuild_the_view() {
    let wolf = MockWolf::start();
    let mut rt = app(&wolf);
    navigate(
        &mut rt,
        Screen::ProfileApps {
            profile_id: ALICE.to_string(),
        },
    );
    assert!(pump(&mut rt, apps_ready));
    settle(&mut rt);
    let views_before = views();
    let requests_before = wolf.count("GET /api/v1/profiles");

    rt.update(|s, _| {
        s.apps.poll_in_flight = true;
        assert!(crate::domain::apps::refresh_apps(s, ALICE));
    });
    rt.frame(0.001);
    let views_after_update = views();
    assert!(
        pump(&mut rt, |s| !s.apps.poll_in_flight),
        "the refresh lands"
    );
    assert_eq!(wolf.count("GET /api/v1/profiles"), requests_before + 1);
    for _ in 0..20 {
        assert!(!rt.frame(0.001), "an identical library draws nothing");
    }
    assert_eq!(
        views(),
        views_after_update,
        "an identical library does not rebuild the view (before the refresh: {views_before})"
    );

    // A lobby event for a lobby nobody lists is noise too.
    let views_before = views();
    wolf.push_event(
        "wolf::core::events::StopLobbyEvent",
        r#"{"lobby_id":"not-listed"}"#,
    );
    std::thread::sleep(Duration::from_millis(100));
    for _ in 0..20 {
        assert!(!rt.frame(0.001));
    }
    assert_eq!(views(), views_before);
}

/// Two minutes on the apps screen, on Rune's frame clock (one-second frames; replies land in
/// real time between them). Returns the Wolf API requests made in that window.
fn two_idle_minutes(rt: &mut Runtime<State>, wolf: &MockWolf) -> Vec<String> {
    let before = wolf.log().len();
    for _ in 0..120 {
        rt.frame(1.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(50));
    rt.frame(0.001);
    wolf.log().split_off(before)
}

fn on_alices_apps(wolf: &MockWolf) -> Runtime<State> {
    let mut rt = app(wolf);
    navigate(
        &mut rt,
        Screen::ProfileApps {
            profile_id: ALICE.to_string(),
        },
    );
    assert!(pump(&mut rt, apps_ready));
    settle(&mut rt);
    rt
}

/// One refresh = the profiles list (apps), the lobby list, and one image check per Docker app.
fn refreshes(requests: &[String]) -> usize {
    requests
        .iter()
        .filter(|r| r.as_str() == "GET /api/v1/profiles")
        .count()
}

#[test]
fn an_apps_screen_nobody_sees_makes_no_requests() {
    // Visible, on Wolf UI: the 15 s refresh the player benefits from.
    let wolf = MockWolf::start();
    let mut rt = on_alices_apps(&wolf);
    let visible = two_idle_minutes(&mut rt, &wolf);
    eprintln!(
        "IDLE visible: {} requests, {} refreshes in 120 s",
        visible.len(),
        refreshes(&visible)
    );
    assert!((7..=8).contains(&refreshes(&visible)), "{visible:?}");

    // The window is hidden or covered.
    let wolf = MockWolf::start();
    let mut rt = on_alices_apps(&wolf);
    rt.set_live_visible(false);
    let hidden = two_idle_minutes(&mut rt, &wolf);
    eprintln!("IDLE hidden: {} requests", hidden.len());
    assert_eq!(hidden, Vec::<String>::new());
    assert_eq!(wolf.event_streams(), 1);

    // The player launched a game: Wolf streams the lobby and says so on the event stream. The
    // window itself is never told.
    let wolf = MockWolf::start();
    let mut rt = on_alices_apps(&wolf);
    wolf.push_event(
        "wolf::core::events::JoinLobbyEvent",
        &format!(r#"{{"lobby_id":"game","moonlight_session_id":"{SESSION_ID}"}}"#),
    );
    assert!(pump(&mut rt, |s| s.domain.in_lobby()));
    let in_game = two_idle_minutes(&mut rt, &wolf);
    eprintln!("IDLE in game: {} requests", in_game.len());
    assert_eq!(in_game, Vec::<String>::new());

    // Back on Wolf UI after the game: one catch-up refresh right away, then the timer.
    wolf.push_event(
        "wolf::core::events::LeaveLobbyEvent",
        &format!(r#"{{"lobby_id":"game","moonlight_session_id":"{SESSION_ID}"}}"#),
    );
    assert!(pump(&mut rt, |s| !s.domain.in_lobby()));
    assert!(
        wolf.wait(|| wolf.count("GET /api/v1/profiles") > 1),
        "the stale library refreshes on return: {:?}",
        wolf.log()
    );
    assert_eq!(wolf.event_streams(), 1);
}
