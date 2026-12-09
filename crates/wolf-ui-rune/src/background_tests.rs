//! What the app does on the wire and on screen against a stand-in Wolf ([`crate::mock_wolf`]):
//! the one event listener, idle refreshes and redraws, cached data on Back, and what a dropped
//! event stream resyncs.

use std::cell::Cell;
use std::time::Duration;

use rune::{AppSpec, Cx, El, Env, Runtime};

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
/// every settings permission, once its profiles have loaded.
fn app(wolf: &MockWolf) -> Runtime<State> {
    let mut rt = boot(wolf);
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

/// [`app`] without waiting for anything.
fn boot(wolf: &MockWolf) -> Runtime<State> {
    let client = wolf.client();
    let app = crate::app(AppSpec {
        view: counting_view,
        ..crate::spec((1280.0, 720.0), State::default)
    });
    let handle = app.handle();
    app.on_ready(move |_| {
        let api = Api::with_client(handle.clone(), client.clone());
        handle.update(move |s, tx| {
            tx.instant();
            s.api = Some(api);
            crate::domain::on_services_started(s);
            s.domain.session_id = Ok(SESSION_ID.to_string());
            s.domain.permissions = crate::permissions::Permissions::all();
        });
    })
    .headless_runtime_with_on_ready((1280.0, 720.0), Env::new(true, 1.0))
}

fn focused(rt: &Runtime<State>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

/// Whether any element on screen has a key starting with `prefix`.
fn shows(rt: &Runtime<State>, prefix: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.key.as_deref().is_some_and(|key| key.starts_with(prefix)))
}

fn alices_apps() -> Screen {
    Screen::ProfileApps {
        profile_id: ALICE.to_string(),
    }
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
        assert!(crate::domain::apps::refresh_apps(s, ALICE));
    });
    rt.frame(0.001);
    let views_after_update = views();
    assert!(
        pump(&mut rt, |s| !s.domain.apps_in_flight(ALICE)),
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
    assert!((7..=8).contains(&refreshes(&visible)), "{visible:?}");

    // The window is hidden or covered.
    let wolf = MockWolf::start();
    let mut rt = on_alices_apps(&wolf);
    rt.set_live_visible(false);
    let hidden = two_idle_minutes(&mut rt, &wolf);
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

/// Back to Profiles and back into a library already on screen once: the cached data draws in the
/// very next frame (no skeleton, focus on the card the player left), and the quiet refresh behind
/// it never stacks a second request while one is out, however often the player goes back and
/// forth or the refresh timer comes due.
#[test]
fn back_and_re_entry_show_cached_data_and_refresh_without_stacking() {
    let wolf = MockWolf::start();
    let mut rt = app(&wolf);
    settle(&mut rt);
    let alice_card = format!("profiles/card/{ALICE}");
    assert_eq!(focused(&rt).as_deref(), Some(alice_card.as_str()));
    navigate(&mut rt, alices_apps());
    assert!(pump(&mut rt, apps_ready));
    settle(&mut rt);

    // Wolf stops answering: every refresh from here on stays in flight.
    wolf.hold();
    let before = wolf.count("GET /api/v1/profiles");

    navigate(&mut rt, Screen::Profiles);
    rt.frame(0.001);
    assert!(
        rt.state.domain.profiles_ready().is_some(),
        "Back keeps the loaded list"
    );
    assert!(!shows(&rt, "persona-skeleton/"), "no loading frame on Back");
    assert!(rt.find(&alice_card).is_some(), "the cards draw at once");
    assert_eq!(
        focused(&rt).as_deref(),
        Some(alice_card.as_str()),
        "focus is back on the card the player left"
    );

    navigate(&mut rt, alices_apps());
    rt.frame(0.001);
    assert!(apps_ready(&rt.state), "re-entry keeps the loaded library");
    assert!(
        !shows(&rt, "apps/skeleton/"),
        "no loading frame on re-entry"
    );
    assert!(shows(&rt, "apps/card/"), "the cards draw at once");

    // Back and forth again, then the refresh timer comes due, all while both requests are out.
    navigate(&mut rt, Screen::Profiles);
    rt.frame(0.001);
    navigate(&mut rt, alices_apps());
    rt.frame(0.001);
    rt.frame(crate::screens::apps::ACTIVE_POLL_DELAY.as_secs_f64() + 1.0);
    rt.frame(0.001);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(
        wolf.count("GET /api/v1/profiles") - before,
        2,
        "one profiles reload and one library refresh, never a second of either: {:?}",
        wolf.log()
    );

    wolf.release();
    assert!(wolf.wait(|| wolf.count("GET /api/v1/docker") > 0));
    settle(&mut rt);
    std::thread::sleep(Duration::from_millis(100));
    settle(&mut rt);
    assert!(apps_ready(&rt.state));
    assert!(shows(&rt, "apps/card/"));
}

/// Another profile's library landing says nothing about this one's refresh: the timer must not
/// start a second request for the library on screen while its own is still out.
#[test]
fn another_profiles_response_does_not_unblock_this_librarys_refresh() {
    let wolf = MockWolf::start();
    let mut rt = on_alices_apps(&wolf);
    wolf.hold();
    let before = wolf.count("GET /api/v1/profiles");
    let poll = crate::screens::apps::ACTIVE_POLL_DELAY.as_secs_f64() + 1.0;

    rt.frame(poll);
    assert!(wolf.wait(|| wolf.count("GET /api/v1/profiles") == before + 1));
    rt.update(|s, tx| {
        crate::state::react(
            s,
            tx,
            crate::domain::Outcome::AppsLoaded {
                profile_id: crate::dev::fixtures::STRESS_PROFILE_ID.to_string(),
                first: false,
                changed: false,
            },
        );
    });
    rt.frame(poll);
    rt.frame(0.001);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(
        wolf.count("GET /api/v1/profiles"),
        before + 1,
        "{:?}",
        wolf.log()
    );
    wolf.release();
}

/// Wolf answering the profile list with `success: false` is a failure the player can retry from
/// the root screen, with Retry focused, like the apps screen's.
#[test]
fn an_unsuccessful_profiles_response_offers_a_focused_retry() {
    let wolf = MockWolf::start();
    wolf.set_profiles(r#"{"success":false,"profiles":[]}"#);
    let mut rt = boot(&wolf);
    let retry = crate::screens::profiles::RETRY_KEY;
    let mut offered = false;
    for _ in 0..1000 {
        rt.frame(0.001);
        if shows(&rt, retry) {
            offered = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(offered, "the failure offers Retry");
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some(retry), "Retry takes focus");

    wolf.set_profiles(crate::dev::fixtures::PROFILES_JSON);
    rt.update(|s, tx| {
        crate::input::dispatch(s, tx, crate::input::Action::Confirm);
    });
    let alice_card = format!("profiles/card/{ALICE}");
    assert!(pump(&mut rt, |s| s.domain.profiles_ready().is_some()));
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some(alice_card.as_str()));
}

/// Events sent while the stream was down are lost. When it reconnects, the lobby lists are
/// fetched again: a lobby created meanwhile shows on Profiles and marks its game as playing, and
/// a lobby this session streams is followed again.
#[test]
fn a_reconnected_event_stream_resyncs_the_lobbies() {
    let wolf = MockWolf::start();
    let mut rt = on_alices_apps(&wolf);
    let revision = rt.state.domain.apps_revision;
    let mut lobbies = crate::dev::fixtures::lobbies();
    lobbies[0].connected_sessions.push(SESSION_ID.to_string());
    wolf.set_lobbies(&serde_json::json!({ "success": true, "lobbies": lobbies }).to_string());

    wolf.end_event_streams();
    assert!(
        wolf.wait(|| wolf.event_streams() == 2),
        "the stream reconnects"
    );
    assert!(
        pump(&mut rt, |s| s
            .domain
            .lobbies
            .iter()
            .any(|lobby| lobby.id == "fixture-lobby-coop")),
        "the lobby created while disconnected shows: {:?}",
        wolf.log()
    );
    assert!(
        rt.state
            .domain
            .apps_ready(ALICE)
            .is_some_and(|data| data.lobbies.len() == 2),
        "the loaded library hears about it too"
    );
    assert_ne!(rt.state.domain.apps_revision, revision, "its cards rebuild");
    assert_eq!(
        rt.state.domain.joined_lobby.as_deref(),
        Some("fixture-lobby-coop"),
        "this session streams that lobby"
    );
}

/// The settings page lists pair requests; one that arrived while the stream was down is listed
/// once it reconnects.
#[test]
fn a_reconnected_event_stream_resyncs_pair_requests_on_settings() {
    let wolf = MockWolf::start();
    let mut rt = app(&wolf);
    navigate(&mut rt, Screen::Settings);
    assert!(pump(&mut rt, |s| {
        s.domain.pairing.requests.data.ready().is_some()
    }));
    wolf.set_pending(
        r#"{"success":true,"requests":[{"client_ip":"192.168.1.77","pair_secret":"s"}]}"#,
    );

    wolf.end_event_streams();
    assert!(
        wolf.wait(|| wolf.event_streams() == 2),
        "the stream reconnects"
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
        "the missed request is listed: {:?}",
        wolf.log()
    );
}
