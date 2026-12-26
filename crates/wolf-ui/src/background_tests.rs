//! What the app does on the wire and on screen against a stand-in Wolf ([`crate::mock_wolf`]):
//! the one event listener, idle refreshes and redraws, cached data on Back, and what a dropped
//! event stream resyncs.

use std::cell::Cell;
use std::collections::HashSet;
use std::time::Duration;

use rune::{AppSpec, Cx, El, Env, Runtime};

use crate::api::Api;
use crate::mock_wolf::MockWolf;
use crate::state::{Screen, State};
use crate::test_support::focused;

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
/// every settings permission, once its profiles and their avatars have loaded.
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
    icons_land(&mut rt, wolf);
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

/// Every icon path the loaded profiles and libraries draw.
fn icon_paths(s: &State) -> HashSet<&str> {
    let profiles = s
        .domain
        .profiles_ready()
        .into_iter()
        .flat_map(|data| &data.profiles)
        .map(|profile| profile.icon_png_path.as_str());
    let apps = s
        .domain
        .loaded_apps()
        .flat_map(|data| &data.apps)
        .filter_map(|app| app.icon_png_path.as_deref());
    profiles
        .chain(apps)
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .collect()
}

/// Run frames until every icon in [`icon_paths`] has landed. The stand-in Wolf has no icons
/// (`get-icon` is a 404), so each ends as a monogram. Until then its disk-cache read or fetch is
/// out and lands later as a request and a rebuild, inside a window a test expects to be quiet.
fn icons_land(rt: &mut Runtime<State>, wolf: &MockWolf) {
    let landed = |s: &State| {
        let wanted = icon_paths(s).len();
        let stats = crate::images::stats(s);
        stats.entries == wanted && stats.failed == wanted
    };
    assert!(
        pump(rt, landed),
        "every icon on screen lands: {:?} {:?}",
        crate::images::stats(&rt.state),
        wolf.log()
    );
    settle(rt);
}

/// Push `event`, then run frames until the app has applied it. Wolf has one stream and the app
/// applies its events in order, so a marker pushed after `event` proves it: this session joining
/// a lobby nobody lists, which changes nothing the view reads. Leaves the session in that lobby.
fn push_applied(rt: &mut Runtime<State>, wolf: &MockWolf, event: &str, data: &str) {
    assert!(!rt.state.domain.in_lobby());
    wolf.push_event(event, data);
    wolf.push_event(
        "wolf::core::events::JoinLobbyEvent",
        &format!(r#"{{"lobby_id":"marker","moonlight_session_id":"{SESSION_ID}"}}"#),
    );
    assert!(
        pump(rt, |s| s.domain.in_lobby()),
        "the event and the marker after it are applied"
    );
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

    navigate(&mut rt, alices_apps());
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

    push_applied(
        &mut rt,
        &wolf,
        "wolf::core::events::PairSignal",
        r#"{"client_ip":"192.168.1.77","host_ip":"192.168.1.2"}"#,
    );
    assert!(
        rt.state.domain.pairing.requests.data.is_not_loaded()
            && !rt.state.domain.pairing.requests.in_flight(),
        "nothing started loading the pair requests"
    );
    // Room for a request started some other way to reach the stand-in Wolf.
    std::thread::sleep(Duration::from_millis(100));
    for _ in 0..20 {
        assert!(!rt.frame(0.001), "nothing on the profiles screen changed");
    }
    assert_eq!(
        wolf.count("GET /api/v1/pair/pending"),
        0,
        "{:?}",
        wolf.log()
    );
    assert_eq!(views(), views_before, "and the view was not rebuilt");
}

#[test]
fn an_unchanged_refresh_does_not_rebuild_the_view() {
    let wolf = MockWolf::start();
    let mut rt = on_alices_apps(&wolf);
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
    push_applied(
        &mut rt,
        &wolf,
        "wolf::core::events::StopLobbyEvent",
        r#"{"lobby_id":"not-listed"}"#,
    );
    for _ in 0..20 {
        assert!(!rt.frame(0.001));
    }
    assert_eq!(views(), views_before);
}

/// Two minutes on the apps screen, on Rune's frame clock (one-second frames). A refresh that
/// starts lands before the clock moves on, as it would in the 15 s before the next one. Returns
/// the Wolf API requests made in that window.
fn two_idle_minutes(rt: &mut Runtime<State>, wolf: &MockWolf) -> Vec<String> {
    let before = wolf.log().len();
    for _ in 0..120 {
        rt.frame(1.0);
        assert!(
            pump(rt, |s| !s.domain.apps_in_flight(ALICE)),
            "the refresh lands: {:?}",
            wolf.log()
        );
    }
    // Room for a request started some other way to reach the stand-in Wolf.
    std::thread::sleep(Duration::from_millis(50));
    rt.frame(0.001);
    wolf.log().split_off(before)
}

fn on_alices_apps(wolf: &MockWolf) -> Runtime<State> {
    let mut rt = app(wolf);
    navigate(&mut rt, alices_apps());
    assert!(pump(&mut rt, apps_ready));
    icons_land(&mut rt, wolf);
    rt
}

/// How many library refreshes ran: each one starts with `GET /api/v1/profiles`.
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

/// Every view build asks for the icons it draws; one that is still on its way is not fetched
/// again.
#[test]
fn an_icon_on_its_way_is_fetched_once() {
    let wolf = MockWolf::start();
    wolf.hold();
    let mut rt = boot(&wolf);
    settle(&mut rt);
    rt.update(|s, _| crate::dev::fixtures::fill_profiles(s));
    settle(&mut rt);
    for key in [rune::Key::Right, rune::Key::Left, rune::Key::Right] {
        let before = views();
        press(&mut rt, key);
        assert!(views() > before, "moving focus builds the view");
    }
    let icons = icon_paths(&rt.state).len();
    let asked = || wolf.count("GET /api/v1/utils/get-icon");
    assert!(wolf.wait(|| asked() >= icons), "{:?}", wolf.log());
    // Room for a second request for the same icon to reach the stand-in Wolf.
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(asked(), icons, "{:?}", wolf.log());
    wolf.release();
}

/// Back and re-entry draw the cached list at once, focused on the card the player left, and the
/// refresh behind them never stacks while an earlier one is out.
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
    assert!(
        wolf.wait(|| wolf.count("GET /api/v1/profiles") - before >= 2),
        "the profiles reload and the library refresh go out: {:?}",
        wolf.log()
    );
    // Room for a stacked request, started in the same frames, to reach the stand-in Wolf.
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(
        wolf.count("GET /api/v1/profiles") - before,
        2,
        "one profiles reload and one library refresh, never a second of either: {:?}",
        wolf.log()
    );

    wolf.release();
    assert!(
        pump(&mut rt, |s| {
            !s.domain.apps_in_flight(ALICE) && !s.domain.profiles.in_flight()
        }),
        "both land once Wolf answers: {:?}",
        wolf.log()
    );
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
/// the root screen, with Retry focused.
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

/// Events sent while the stream was down are lost; on reconnect the lobby lists are fetched
/// again, so a lobby created meanwhile shows and one this session streams is followed again.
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

fn press(rt: &mut Runtime<State>, key: rune::Key) {
    crate::test_support::press(rt, key);
    settle(rt);
}

/// While a grid loads, nothing around the placeholder takes focus, so Confirm cannot end the
/// session or go back by accident. The first card has focus once the data is in, however many
/// frames that took.
#[test]
fn a_loading_grid_focuses_nothing_until_its_first_card_lands() {
    for frames in [0, 1, 2, 5] {
        let wolf = MockWolf::start();
        wolf.hold();
        let mut rt = boot(&wolf);
        for _ in 0..frames {
            rt.frame(1.0 / 60.0);
        }
        if frames == 5 {
            assert_eq!(focused(&rt), None, "End session is not focused");
            press(&mut rt, rune::Key::Enter);
            assert_eq!(rt.state.dialogs.open, None, "Confirm does nothing yet");
        }
        wolf.release();
        assert!(pump(&mut rt, |s| s.domain.profiles_ready().is_some()));
        settle(&mut rt);
        let alice = format!("profiles/card/{ALICE}");
        assert_eq!(focused(&rt).as_deref(), Some(alice.as_str()), "{frames}");

        wolf.hold();
        crate::test_support::press(&mut rt, rune::Key::Enter);
        for _ in 0..frames {
            rt.frame(1.0 / 60.0);
        }
        if frames == 5 {
            assert_eq!(focused(&rt), None, "the header's Back is not focused");
            press(&mut rt, rune::Key::Enter);
            assert_eq!(rt.state.screen, alices_apps(), "Confirm does not go back");
        }
        wolf.release();
        assert!(pump(&mut rt, apps_ready));
        settle(&mut rt);
        let first = crate::screens::entry_focus(&rt.state);
        assert!(first.is_some());
        assert_eq!(focused(&rt), first, "{frames}");
        let hint = first
            .as_deref()
            .and_then(|key| rt.state.focus.confirm_of(key));
        assert_eq!(hint, Some("Actions"), "the footer names the landed card");

        // Back and straight in again, before a frame shows either screen: the loaded library
        // draws its first card focused.
        navigate(&mut rt, Screen::Profiles);
        navigate(&mut rt, alices_apps());
        settle(&mut rt);
        assert_eq!(focused(&rt), first, "{frames}");
        assert_eq!(rt.state.focus.current(), first.as_deref(), "{frames}");
    }
}

#[test]
fn a_loading_library_can_still_be_left() {
    let wolf = MockWolf::start();
    let mut rt = app(&wolf);
    wolf.hold();
    navigate(&mut rt, alices_apps());
    settle(&mut rt);
    press(&mut rt, rune::Key::Up);
    assert!(focused(&rt).is_some(), "an arrow reaches the header");
    press(&mut rt, rune::Key::Escape);
    assert_eq!(
        rt.state.screen,
        Screen::Profiles,
        "Back works while loading"
    );
}
