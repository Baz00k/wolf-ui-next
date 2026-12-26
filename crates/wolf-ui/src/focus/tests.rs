//! Focus through the production wiring (`crate::app(crate::spec(..))`: root view, poll hook,
//! key capture) when the focusable set changes under it (async loads, a control disappearing,
//! a dialog over the screen), and what focus costs at rest. The pure rules are
//! tested in `wolf_ui_core::focus`.

use rune::{Env, Key, Runtime};

use crate::api::{Update, commit};
use crate::audio::Sound;
use crate::dev::fixtures;
use crate::dialogs::Dialog;
use crate::input::Action;
use crate::mock_wolf::MockWolf;
use crate::permissions::{Capability, Permissions};
use crate::screens::settings::{DEVICE_RETRY_KEY, SOUNDS_KEY, device_key, pair_key};
use crate::state::{Screen, State};
use crate::test_support::{
    TV, app_runtime, assert_focus, element, find, fixture_state, focus_on, focused, key, navigate,
    pad, settle, shows_text,
};

fn runtime(init: fn() -> State) -> Runtime<State> {
    app_runtime(TV, init)
}

/// [`runtime`] answering Wolf requests from `wolf`.
fn runtime_with(init: fn() -> State, wolf: &MockWolf) -> Runtime<State> {
    let app = crate::app(crate::spec(TV, init));
    let handle = app.handle();
    let mut rt = app.headless_runtime(TV, Env::new(true, 1.0));
    let client = wolf.client();
    rt.update(move |s, tx| {
        s.api = Some(crate::api::Api::with_client(handle.clone(), client.clone()));
        tx.instant();
    });
    settle(&mut rt);
    rt
}

/// Short frames until `ready`, for up to five seconds of real time (network replies land).
fn pump(rt: &mut Runtime<State>, ready: impl Fn(&State) -> bool) -> bool {
    for _ in 0..1000 {
        rt.frame(0.001);
        if ready(&rt.state) {
            settle(rt);
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    false
}

/// A background result applied the way `Api::run` applies it.
fn land(rt: &mut Runtime<State>, apply: impl FnOnce(&mut State) -> Update + 'static) {
    rt.update(move |s, tx| {
        let update = apply(s);
        commit(s, tx, update);
    });
    settle(rt);
}

/// Settings before any section loaded: device, pairing and update still loading.
fn settings_loading() -> State {
    let mut s = fixture_state();
    s.domain.permissions = Permissions::all();
    s.domain.device = Default::default();
    s.domain.pairing = Default::default();
    s.domain.wolf_ui_image = Default::default();
    s
}

fn land_settings_sections(rt: &mut Runtime<State>) {
    land(rt, |s| {
        s.domain
            .device
            .data
            .set_ready(crate::domain::device::Device::Streaming(fixtures::device()));
        s.domain
            .pairing
            .requests
            .data
            .set_ready(fixtures::pair_requests());
        s.domain
            .wolf_ui_image
            .data
            .set_ready(fixtures::wolf_ui_image());
        Update::Changed
    });
}

#[test]
fn settings_rows_that_load_after_entry_are_one_press_away() {
    let mut rt = runtime(settings_loading);
    navigate(&mut rt, Screen::Settings);
    assert_focus(
        &rt,
        SOUNDS_KEY,
        "sounds is the first row that can act while loading",
    );
    let scroll = device_key(crate::domain::device::DeviceSetting::Scroll);
    assert!(find(&rt, &scroll).is_none());
    assert!(!element(&rt, &format!("{scroll}/loading")).focusable);
    let top = element(&rt, SOUNDS_KEY).rect[1];

    land_settings_sections(&mut rt);
    assert_eq!(
        element(&rt, SOUNDS_KEY).rect[1],
        top,
        "the placeholders held the rows' height"
    );
    // The user moved on to sounds before the device loaded: focus stays where it is.
    assert_focus(
        &rt,
        SOUNDS_KEY,
        "a section landing does not steal placed focus",
    );

    key(&mut rt, Key::Up);
    assert_focus(&rt, &scroll, "Up reaches the device row that loaded above");
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Down);
    assert_focus(
        &rt,
        &pair_key(&fixtures::pair_requests()[0]),
        "Down reaches the pair request that loaded below",
    );
    key(&mut rt, Key::Down);
    assert_focus(
        &rt,
        crate::screens::image_updates::UPDATE_KEY,
        "Down reaches the update row that loaded below",
    );
}

#[test]
fn settings_entry_moves_to_its_entry_row_when_the_section_loads() {
    let mut rt = runtime(|| {
        let mut s = settings_loading();
        s.domain.permissions =
            Permissions::only(&[Capability::Device, Capability::Pairing, Capability::Update]);
        s
    });
    navigate(&mut rt, Screen::Settings);
    assert_eq!(focused(&rt), None, "nothing is focused while it all loads");

    land_settings_sections(&mut rt);
    assert_focus(
        &rt,
        &device_key(crate::domain::device::DeviceSetting::Controller),
        "the entry row takes focus when it loads",
    );
}

#[test]
fn settings_entry_lands_on_retry_when_the_device_fails_to_load() {
    let mut rt = runtime(|| {
        let mut s = settings_loading();
        s.domain.permissions = Permissions::only(&[Capability::Device]);
        s
    });
    navigate(&mut rt, Screen::Settings);
    land(&mut rt, |s| {
        s.domain
            .device
            .land(Err(crate::domain::device::LOAD_ERROR.to_string()));
        Update::Changed
    });
    assert_focus(
        &rt,
        DEVICE_RETRY_KEY,
        "the failed section's Retry is the entry",
    );
    assert!(shows_text(&rt, crate::domain::device::LOAD_ERROR));
}

/// After settling, no wake is armed except the apps screen's refresh timer (`refreshes`), and 120
/// idle frames draw nothing, build no view and read no elements.
#[track_caller]
fn assert_idle(rt: &mut Runtime<State>, where_: &str, refreshes: bool) {
    settle(rt);
    assert_eq!(rt.wake_deadline().is_some(), refreshes, "{where_}: wakes");
    let commits = rt.state.focus.commits();
    let stores = rt.state.focus.stores;
    for i in 0..120 {
        assert!(!rt.frame(1.0 / 60.0), "{where_}: idle frame {i} drew");
    }
    assert_eq!(rt.state.focus.commits(), commits, "{where_}: no view built");
    assert_eq!(rt.state.focus.stores, stores, "{where_}: no element read");
}

#[test]
fn idle_screens_and_dialogs_read_nothing() {
    let mut rt = runtime(fixture_state);
    assert_idle(&mut rt, "profiles", false);
    pad(&mut rt, Action::Confirm);
    assert_idle(&mut rt, "alice's apps", true);
    pad(&mut rt, Action::Confirm);
    assert!(rt.state.dialogs.open.is_some());
    assert_idle(&mut rt, "app dialog", true);
    pad(&mut rt, Action::Back);
    assert!(rt.state.dialogs.open.is_none());
    assert_idle(&mut rt, "after the dialog returned focus", true);
    let mut rt = runtime(|| {
        let mut s = fixture_state();
        s.domain.permissions = Permissions::all();
        s
    });
    navigate(&mut rt, Screen::Settings);
    assert_idle(&mut rt, "settings", false);
}

#[test]
fn a_press_reads_the_frame_at_most_once() {
    let mut rt = runtime(fixture_state);
    pad(&mut rt, Action::Confirm);
    for (action, why) in [
        (Action::Right, "move"),
        (Action::Down, "move"),
        (Action::Up, "move"),
        (Action::Left, "move"),
        (Action::Left, "edge"),
    ] {
        let stores = rt.state.focus.stores;
        rt.update(move |s, tx| {
            crate::input::dispatch(s, tx, action);
        });
        rt.frame(1.0 / 60.0);
        assert!(
            rt.state.focus.stores - stores <= 1,
            "{action:?} ({why}) read {} times",
            rt.state.focus.stores - stores
        );
        settle(&mut rt);
    }
}

#[test]
fn menu_and_page_do_nothing_behind_an_open_dialog() {
    // 720p: the stress library scrolls.
    let mut rt = app_runtime((1280.0, 720.0), fixture_state);
    navigate(
        &mut rt,
        Screen::ProfileApps {
            profile_id: fixtures::STRESS_PROFILE_ID.to_string(),
        },
    );
    pad(&mut rt, Action::Confirm);
    assert!(
        rt.state.dialogs.open.is_some(),
        "A opened the app's actions"
    );
    let first = focused(&rt).expect("a dialog control has focus");
    pad(&mut rt, Action::Down);
    let in_dialog = focused(&rt).expect("a dialog control has focus");
    assert_ne!(first, in_dialog, "Down moved to the second action");
    let scroll = |rt: &Runtime<State>| element(rt, crate::screens::apps::SCROLL_KEY).scrolled;
    let scrolled = scroll(&rt);
    rt.state.audio.take_requested();

    pad(&mut rt, Action::Menu);
    pad(&mut rt, Action::PageDown);
    key(&mut rt, Key::PageDown);

    assert_focus(&rt, &in_dialog, "Menu leaves focus in the dialog");
    assert_eq!(
        scroll(&rt),
        scrolled,
        "Page does not scroll the grid behind"
    );
    assert_eq!(
        rt.state.audio.take_requested(),
        Vec::<Sound>::new(),
        "nothing happened, so nothing sounds"
    );
}

const COOP_LOBBY: &str = "fixture-lobby-coop";

#[test]
fn stopping_a_lobby_from_its_card_leaves_focus_on_a_live_control() {
    let wolf = MockWolf::start();
    let mut rt = runtime_with(fixture_state, &wolf);
    let card = crate::screens::profiles::lobby_key(COOP_LOBBY);
    focus_on(&mut rt, card.clone());
    assert_focus(&rt, &card, "the lobby card is focused");
    pad(&mut rt, Action::Confirm);
    assert!(matches!(
        rt.state.dialogs.open,
        Some(Dialog::LobbyActions { .. })
    ));

    rt.update(|s, _tx| {
        crate::domain::app_actions::run_lobby_action(
            s,
            crate::domain::LobbyAction::Stop,
            COOP_LOBBY.to_string(),
            Some(vec![1, 2, 3, 4]),
        )
    });
    assert!(
        pump(&mut rt, |s| s.dialogs.open.is_none()),
        "{:?}",
        wolf.log()
    );
    assert!(rt.state.domain.lobbies.is_empty(), "the lobby is gone");

    let now = focused(&rt).expect("a live control has focus after the lobby stopped");
    assert_ne!(now, card);
    assert_eq!(rt.state.focus.current(), Some(now.as_str()), "one focus");
    let dispatched = rt.state.focus.activations;
    pad(&mut rt, Action::Confirm);
    assert_eq!(rt.state.focus.activations, dispatched + 1);
}

#[test]
fn pairing_completion_leaves_focus_on_a_live_row() {
    let mut rt = runtime(|| {
        let mut s = fixture_state();
        s.domain.permissions = Permissions::only(&[Capability::Pairing, Capability::Sounds]);
        s
    });
    navigate(&mut rt, Screen::Settings);
    let row = pair_key(&fixtures::pair_requests()[0]);
    focus_on(&mut rt, row.clone());
    pad(&mut rt, Action::Confirm);
    assert!(matches!(
        rt.state.dialogs.open,
        Some(Dialog::PairDevice { .. })
    ));

    // Wolf took the PIN; the attempt finishes and the refreshed list no longer has the request.
    land(&mut rt, |s| {
        let request = fixtures::pair_requests().remove(0);
        let outcome =
            crate::domain::pairing::finish(s, request, crate::domain::pairing::PairOutcome::Paired);
        s.domain.pairing.requests.data.set_ready(Vec::new());
        Update::Done(outcome)
    });
    assert!(rt.state.dialogs.open.is_none(), "the pad closed");

    assert_focus(
        &rt,
        crate::screens::settings::PAIRING_REFRESH_KEY,
        "focus moves to the row that replaced the request",
    );
}

#[test]
fn a_lobby_stopped_event_moves_focus_off_the_removed_card() {
    let mut rt = runtime(fixture_state);
    let card = crate::screens::profiles::lobby_key(COOP_LOBBY);
    focus_on(&mut rt, card.clone());
    assert_focus(&rt, &card, "the lobby card is focused");

    land(&mut rt, |s| {
        let event = wolf_api::events::WolfEvent::LobbyStopped(COOP_LOBBY.to_string());
        crate::domain::events::apply(s, &event).update
    });

    let now = focused(&rt).expect("a live control has focus");
    assert_ne!(now, card);
    assert_eq!(rt.state.focus.current(), Some(now.as_str()), "one focus");
}

#[test]
fn a_library_landing_behind_a_dialog_keeps_focus_in_the_dialog() {
    let mut rt = runtime(|| {
        let mut s = fixture_state();
        s.domain.profile_apps.clear();
        s.domain.session_id = Ok("4242".to_string());
        s
    });
    navigate(
        &mut rt,
        Screen::ProfileApps {
            profile_id: fixtures::ALICE_PROFILE_ID.to_string(),
        },
    );
    rt.update(|s, tx| crate::dialogs::open(s, tx, Dialog::EndSession { failed: false }));
    settle(&mut rt);
    assert_focus(
        &rt,
        crate::dialogs::end_session::CANCEL_KEY,
        "End session opens on Cancel",
    );

    land(&mut rt, |s| {
        fixtures::fill_apps(s, fixtures::ALICE_PROFILE_ID);
        Update::Done(crate::domain::Outcome::AppsLoaded {
            profile_id: fixtures::ALICE_PROFILE_ID.to_string(),
            first: true,
            changed: true,
        })
    });
    assert_focus(
        &rt,
        crate::dialogs::end_session::CANCEL_KEY,
        "the library behind the dialog does not take focus",
    );
}

#[test]
fn a_failed_end_session_leaves_a_focused_control() {
    let wolf = MockWolf::start();
    let mut rt = runtime_with(
        || {
            let mut s = fixture_state();
            s.domain.session_id = Ok("4242".to_string());
            s
        },
        &wolf,
    );
    rt.update(|s, tx| crate::dialogs::open(s, tx, Dialog::EndSession { failed: false }));
    settle(&mut rt);
    pad(&mut rt, Action::Right);
    assert_focus(
        &rt,
        crate::dialogs::end_session::CONFIRM_KEY,
        "Right to End session",
    );
    pad(&mut rt, Action::Confirm);
    // The mock Wolf has no session stop: the request fails.
    assert!(
        pump(&mut rt, |s| matches!(
            s.dialogs.open,
            Some(Dialog::EndSession { failed: true })
        )),
        "{:?}",
        wolf.log()
    );
    assert_focus(
        &rt,
        crate::dialogs::end_session::CONFIRM_KEY,
        "focus is back on the button the player pressed",
    );
    let retry = element(&rt, crate::dialogs::end_session::CONFIRM_KEY);
    assert_eq!(retry.label.as_deref(), Some("Retry"));
    assert!(rt.elements().iter().any(|e| e.role == "alert"));
    assert_eq!(rt.state.toasts.messages().len(), 1);
}

#[test]
fn an_app_menu_with_nothing_to_run_opens_on_cancel() {
    let mut rt = runtime(fixture_state);
    let stress = fixtures::STRESS_PROFILE_ID;
    navigate(
        &mut rt,
        Screen::ProfileApps {
            profile_id: stress.to_string(),
        },
    );
    // The missing-image app is downloading: its only action (Download) is busy.
    let app = rt
        .state
        .domain
        .apps_ready(stress)
        .unwrap()
        .apps
        .iter()
        .find(|app| crate::domain::apps::docker_image(app) == Some(fixtures::MISSING_IMAGE))
        .map(|app| app.id.clone())
        .expect("the stress library has a missing-image app");
    let card = format!("apps/card/{app}");
    rt.update({
        let card = card.clone();
        move |s, tx| {
            s.domain
                .pulls
                .start(fixtures::MISSING_IMAGE, crate::domain::PullKind::Download);
            crate::focus::focus_key(s, tx, card);
            tx.instant();
        }
    });
    settle(&mut rt);
    assert_focus(&rt, &card, "the downloading card is focused");
    pad(&mut rt, Action::Confirm);
    assert!(rt.state.dialogs.open.is_some());
    assert_focus(&rt, "dialog/app/cancel", "the menu opens on Cancel");
}

#[test]
fn an_unavailable_dialog_opens_on_cancel() {
    let mut rt = runtime(fixture_state);
    let card = crate::screens::profiles::lobby_key(COOP_LOBBY);
    focus_on(&mut rt, card.clone());
    rt.update(|s, tx| {
        crate::dialogs::open(s, tx, Dialog::lobby_actions("no-such-lobby"));
    });
    settle(&mut rt);
    assert_focus(
        &rt,
        "dialog-missing-cancel",
        "the unavailable dialog opens on Cancel",
    );
}

#[test]
fn back_over_a_busy_dialog_is_silent() {
    let (_listener, client) = MockWolf::unanswered();
    let app = crate::app(crate::spec(TV, || {
        let mut s = fixture_state();
        s.domain.session_id = Ok("4242".to_string());
        s
    }));
    let handle = app.handle();
    let mut rt = app.headless_runtime(TV, Env::new(true, 1.0));
    rt.update(move |s, tx| {
        s.api = Some(crate::api::Api::with_client(handle.clone(), client.clone()));
        tx.instant();
    });
    settle(&mut rt);
    rt.update(|s, tx| crate::dialogs::open(s, tx, Dialog::EndSession { failed: false }));
    settle(&mut rt);
    pad(&mut rt, Action::Right);
    pad(&mut rt, Action::Confirm);
    assert!(rt.state.domain.stopping_session, "the stop is in flight");
    rt.state.audio.take_requested();

    let (x, y) = rt.find("shell/session-dialog-panel").expect("panel");
    rt.button_down(x, y, rune::PointerButton::Back);
    rt.button_up(x, y, rune::PointerButton::Back);
    settle(&mut rt);
    assert!(rt.state.dialogs.open.is_some(), "a busy dialog stays open");
    assert_eq!(
        rt.state.audio.take_requested(),
        Vec::<Sound>::new(),
        "nothing went back, so no Back sound"
    );

    // Off the card (the scrim) too.
    rt.button_down(4.0, 4.0, rune::PointerButton::Back);
    rt.button_up(4.0, 4.0, rune::PointerButton::Back);
    settle(&mut rt);
    assert!(rt.state.dialogs.open.is_some());
    assert_eq!(rt.state.audio.take_requested(), Vec::<Sound>::new());

    // Escape and gamepad B are refused the same way, and stay on the dialog's screen.
    let screen = rt.state.screen.clone();
    key(&mut rt, Key::Escape);
    pad(&mut rt, Action::Back);
    assert!(rt.state.dialogs.open.is_some());
    assert_eq!(
        rt.state.screen, screen,
        "Back is consumed, not passed to the screen"
    );
    assert_eq!(rt.state.audio.take_requested(), Vec::<Sound>::new());
}

/// A laptop canvas: narrower than the TV, still above `sm`, so the apps header is one row.
const LAPTOP: (f32, f32) = (1366.0, 768.0);

/// Focus `start` in the header, then walk the row: Right (gamepad) through `row`, Left (arrow
/// key) back to `start`. Every step must land on a neighbouring header control, never on the body.
fn walk_header_row(size: (f32, f32), screen: Option<Screen>, row: &[&str]) {
    let mut rt = app_runtime(size, || {
        let mut s = fixture_state();
        s.domain.permissions = Permissions::all();
        s
    });
    if let Some(screen) = screen {
        navigate(&mut rt, screen);
    }
    let start = row[0];
    focus_on(&mut rt, start);
    assert_focus(&rt, start, "the walk starts on the header's first control");
    let at = format!("{}x{}", size.0, size.1);
    for next in &row[1..] {
        pad(&mut rt, Action::Right);
        assert_focus(&rt, next, &format!("Right along the header at {at}"));
    }
    for previous in row[..row.len() - 1].iter().rev() {
        key(&mut rt, Key::Left);
        assert_focus(&rt, previous, &format!("Left along the header at {at}"));
    }
}

/// Arrows stay in the header row, though cards sit nearer below: Right from Back reaches the
/// filter, and Settings and End session reach each other across the whole row.
#[test]
fn left_and_right_walk_the_header_row() {
    let apps = Screen::ProfileApps {
        profile_id: fixtures::STRESS_PROFILE_ID.to_string(),
    };
    let row = [
        "shell/back",
        "apps/filter/available",
        "apps/filter/alphabetical",
        "shell/session",
    ];
    for size in [TV, LAPTOP] {
        walk_header_row(size, Some(apps.clone()), &row);
        walk_header_row(size, None, &["shell/settings", "shell/session"]);
    }
}
