//! Focus through the production wiring (`crate::app(crate::spec(..))`: root view, poll hook,
//! key capture) when the focusable set changes under it: async loads, a control enabling, a
//! re-sort, a control disappearing, a dialog over the screen.

use rune::{Env, Key, KeyEvent, Mods, Runtime};

use crate::api::{Update, commit};
use crate::audio::Sound;
use crate::dev::fixtures;
use crate::dialogs::Dialog;
use crate::input::{Action, dispatch};
use crate::mock_wolf::MockWolf;
use crate::permissions::{Capability, Permissions};
use crate::screens::settings::{DEVICE_RETRY_KEY, SOUNDS_KEY, device_key, pair_key};
use crate::state::{Screen, State};

const TV: (f32, f32) = (1920.0, 1080.0);

fn fixture_state() -> State {
    let mut s = State::default();
    fixtures::fill(&mut s);
    s.images.fixtures = true;
    s.domain.pulls = Default::default();
    s
}

fn runtime(init: fn() -> State) -> Runtime<State> {
    runtime_at(TV, init)
}

fn runtime_at(size: (f32, f32), init: fn() -> State) -> Runtime<State> {
    let mut rt = crate::app(crate::spec(size, init)).headless_runtime(size, Env::new(true, 1.0));
    settle(&mut rt);
    rt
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

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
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

fn key(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
}

/// A gamepad press: the gamepad thread calls `input::dispatch` directly.
fn pad(rt: &mut Runtime<State>, action: Action) {
    rt.update(move |s, tx| {
        dispatch(s, tx, action);
    });
    settle(rt);
}

/// The control Rune draws focused.
fn focused(rt: &Runtime<State>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

/// Rune's focus and the product's focus agree, and name `key`.
#[track_caller]
fn assert_focus(rt: &Runtime<State>, key: &str, why: &str) {
    assert_eq!(focused(rt).as_deref(), Some(key), "Rune focus: {why}");
    assert_eq!(rt.state.focus.current(), Some(key), "product focus: {why}");
}

/// A background result applied the way `Api::run` applies it.
fn land(rt: &mut Runtime<State>, apply: impl FnOnce(&mut State) -> Update + 'static) {
    rt.update(move |s, tx| {
        let update = apply(s);
        commit(s, tx, update);
    });
    settle(rt);
}

fn navigate(rt: &mut Runtime<State>, to: Screen) {
    rt.update(move |s, tx| crate::screens::navigate(s, tx, to));
    settle(rt);
}

// --- #1: the snapshot after a commit that changes the focusable set ---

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

    land_settings_sections(&mut rt);
    // The user moved on to sounds before the device loaded: focus stays where it is.
    assert_focus(
        &rt,
        SOUNDS_KEY,
        "a section landing does not steal placed focus",
    );

    key(&mut rt, Key::Up);
    assert_focus(
        &rt,
        &device_key(crate::domain::device::DeviceSetting::Scroll),
        "Up reaches the device row that loaded above",
    );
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
    let standing_in = focused(&rt);
    assert!(
        standing_in.is_some(),
        "something stands in while every section loads"
    );

    land_settings_sections(&mut rt);
    assert_focus(
        &rt,
        &device_key(crate::domain::device::DeviceSetting::Controller),
        "the entry row takes over from the stand-in when it loads",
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
        s.domain.device.land(Err("Couldn't load".to_string()));
        Update::Changed
    });
    assert_focus(
        &rt,
        DEVICE_RETRY_KEY,
        "the failed section's Retry is the entry",
    );
}

/// Digits 2-5-8-0 on the pairing pad, then Down from 0 must reach the submit button that the
/// last digit enabled.
#[test]
fn down_from_the_last_digit_reaches_the_submit_it_enabled() {
    let mut rt = runtime(|| {
        let mut s = fixture_state();
        s.domain.permissions = Permissions::only(&[Capability::Pairing]);
        s
    });
    navigate(&mut rt, Screen::Settings);
    pad(&mut rt, Action::Confirm);
    assert!(matches!(
        rt.state.dialogs.open,
        Some(Dialog::PairDevice { .. })
    ));
    pad(&mut rt, Action::Right);
    pad(&mut rt, Action::Confirm);
    for _ in 0..3 {
        pad(&mut rt, Action::Down);
        pad(&mut rt, Action::Confirm);
    }
    assert_eq!(rt.state.dialogs.pin(), vec![2, 5, 8, 0]);
    pad(&mut rt, Action::Down);
    assert_focus(&rt, "dialog-pin-submit", "Down from 0 reaches Pair");
    // Both footer buttons sit under the keypad's middle column; Up goes to the key that lines up.
    pad(&mut rt, Action::Up);
    assert_focus(
        &rt,
        "dialog-pin-clear",
        "Up from Pair reaches the key above it",
    );
}

/// The stress library's missing-image app moves up when its download finishes (Available
/// order): arrows then move by the new order, not the old one.
#[test]
fn arrows_follow_a_library_that_re_sorted_in_place() {
    let mut rt = runtime(fixture_state);
    let stress = fixtures::STRESS_PROFILE_ID;
    navigate(
        &mut rt,
        Screen::ProfileApps {
            profile_id: stress.to_string(),
        },
    );
    let order = |s: &State| -> Vec<String> {
        crate::screens::apps::cards_for(s, stress, s.domain.apps_ready(stress).unwrap())
            .iter()
            .map(crate::screens::apps::card_key)
            .collect()
    };
    let before = order(&rt.state);
    let moved = |a: &[String], b: &[String]| {
        b.iter()
            .position(|key| a.iter().position(|k| k == key) != b.iter().position(|k| k == key))
    };

    // Park focus above where the downloaded app will land: that card does not move.
    let mut probe = State::default();
    std::mem::swap(&mut probe.domain, &mut rt.state.domain);
    let preview = {
        probe
            .domain
            .pulls
            .start(fixtures::MISSING_IMAGE, crate::domain::PullKind::Download);
        probe.domain.pulls.finish(
            fixtures::MISSING_IMAGE,
            crate::domain::PullOutcome::Downloaded,
        );
        probe.domain.apps_revision = probe.domain.apps_revision.wrapping_add(1);
        let after = order(&probe);
        probe.domain.pulls = Default::default();
        after
    };
    std::mem::swap(&mut probe.domain, &mut rt.state.domain);
    let landing = moved(&before, &preview).expect("the download moves a card");
    let top = |rt: &Runtime<State>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .map(|e| e.rect[1])
    };
    // Cells, not cards: the focused card is lifted off its row.
    let columns = (0..before.len())
        .take_while(|index| top(&rt, &format!("apps/cell/{index}")) == top(&rt, "apps/cell/0"))
        .count();
    assert!(landing >= columns, "a card stays put above: {preview:?}");
    let above = preview[landing - columns].clone();
    rt.update({
        let above = above.clone();
        move |s, tx| crate::focus::focus_key(s, tx, above)
    });
    settle(&mut rt);
    assert_focus(&rt, &above, "parked on the card above the landing spot");

    land(&mut rt, |s| {
        s.domain
            .pulls
            .start(fixtures::MISSING_IMAGE, crate::domain::PullKind::Download);
        s.domain.pulls.finish(
            fixtures::MISSING_IMAGE,
            crate::domain::PullOutcome::Downloaded,
        );
        s.domain.apps_revision = s.domain.apps_revision.wrapping_add(1);
        Update::Done(crate::domain::Outcome::PullFinished {
            kind: crate::domain::PullKind::Download,
            title: "Missing".to_string(),
            outcome: crate::domain::PullOutcome::Downloaded,
        })
    });
    let after = order(&rt.state);
    assert_eq!(after, preview, "the download re-sorted the library");
    assert_ne!(before[landing], after[landing]);

    key(&mut rt, Key::Down);
    assert_focus(
        &rt,
        &after[landing],
        "Down moves to the card now below, not the one that sat there before",
    );
}

// --- #1: what the fresh-snapshot rule costs ---

/// After settling, 120 idle frames draw nothing, build no view and read no elements.
#[track_caller]
fn assert_idle(rt: &mut Runtime<State>, where_: &str) {
    settle(rt);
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
    assert_idle(&mut rt, "profiles");
    pad(&mut rt, Action::Confirm);
    assert_idle(&mut rt, "alice's apps");
    pad(&mut rt, Action::Confirm);
    assert!(rt.state.dialogs.open.is_some());
    assert_idle(&mut rt, "app dialog");
    pad(&mut rt, Action::Back);
    assert!(rt.state.dialogs.open.is_none());
    assert_idle(&mut rt, "after the dialog returned focus");
    let mut rt = runtime(|| {
        let mut s = fixture_state();
        s.domain.permissions = Permissions::all();
        s
    });
    navigate(&mut rt, Screen::Settings);
    assert_idle(&mut rt, "settings");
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
            dispatch(s, tx, action);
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
// --- #3: Menu and Page belong to the dialog while one is open ---

#[test]
fn menu_and_page_do_nothing_behind_an_open_dialog() {
    // 720p: the stress library scrolls.
    let mut rt = runtime_at((1280.0, 720.0), fixture_state);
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
    let scroll = |rt: &Runtime<State>| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(crate::screens::apps::SCROLL_KEY))
            .map(|e| e.scrolled)
    };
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

// --- #4: the control focus would return to is gone ---

const COOP_LOBBY: &str = "fixture-lobby-coop";

#[test]
fn stopping_a_lobby_from_its_card_leaves_focus_on_a_live_control() {
    let wolf = MockWolf::start();
    let mut rt = runtime_with(fixture_state, &wolf);
    let card = crate::screens::profiles::lobby_key(COOP_LOBBY);
    rt.update({
        let card = card.clone();
        move |s, tx| crate::focus::focus_key(s, tx, card)
    });
    settle(&mut rt);
    assert_focus(&rt, &card, "the lobby card is focused");
    pad(&mut rt, Action::Confirm);
    assert!(matches!(
        rt.state.dialogs.open,
        Some(Dialog::LobbyActions { .. })
    ));

    rt.update(|s, _tx| {
        crate::domain::app_actions::stop_lobby(s, COOP_LOBBY.to_string(), Some(vec![1, 2, 3, 4]))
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
    rt.update({
        let row = row.clone();
        move |s, tx| crate::focus::focus_key(s, tx, row)
    });
    settle(&mut rt);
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
    rt.update({
        let card = card.clone();
        move |s, tx| crate::focus::focus_key(s, tx, card)
    });
    settle(&mut rt);
    assert_focus(&rt, &card, "the lobby card is focused");

    land(&mut rt, |s| {
        let event = wolf_api::events::WolfEvent::LobbyStopped(COOP_LOBBY.to_string());
        let mut tx = rune::Tx::default();
        crate::domain::events::apply(s, &mut tx, &event)
    });

    let now = focused(&rt).expect("a live control has focus");
    assert_ne!(now, card);
    assert_eq!(rt.state.focus.current(), Some(now.as_str()), "one focus");
}

// --- #7: async results and dialogs that open with nothing to act on ---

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
        "focus is back on the button the player pressed, now Retry",
    );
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
    rt.update({
        let card = card.clone();
        move |s, tx| crate::focus::focus_key(s, tx, card)
    });
    settle(&mut rt);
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

// --- #13: Back over a busy dialog ---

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

// --- The header row: Left / Right stay in it ---

/// A laptop canvas: narrower than the TV, still above `sm`, so the apps header is one row.
const LAPTOP: (f32, f32) = (1366.0, 768.0);

/// Focus `start` in the header, then walk the row: Right (gamepad) through `row` and Left (arrow
/// key) back to `start`. Each step must land on the neighbouring header control, never on the
/// body below it.
fn walk_header_row(size: (f32, f32), screen: Option<Screen>, row: &[&str]) {
    let mut rt = runtime_at(size, || {
        let mut s = fixture_state();
        s.domain.permissions = Permissions::all();
        s
    });
    if let Some(screen) = screen {
        navigate(&mut rt, screen);
    }
    let start = row[0];
    rt.update(move |s, tx| crate::focus::focus_key(s, tx, start));
    settle(&mut rt);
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

/// Right from the apps header's Back reaches the filter, not the first card below it.
#[test]
fn left_and_right_walk_the_apps_header_row() {
    let apps = || Screen::ProfileApps {
        profile_id: fixtures::STRESS_PROFILE_ID.to_string(),
    };
    let row = [
        "shell/back",
        "apps/filter/available",
        "apps/filter/alphabetical",
        "shell/session",
    ];
    walk_header_row(TV, Some(apps()), &row);
    walk_header_row(LAPTOP, Some(apps()), &row);
}

/// The profiles header: Settings and End session sit at the two ends of the row, with the cards
/// nearer than End session below.
#[test]
fn left_and_right_walk_the_profiles_header_row() {
    let row = ["shell/settings", "shell/session"];
    walk_header_row(TV, None, &row);
    walk_header_row(LAPTOP, None, &row);
}

/// Keeping arrows inside an area must not strand the end of a row: Down from the last profile
/// card reaches the lobby that starts the short row below, far to the left, through the body's
/// own 85° pass (there is no area below the body to cross into).
#[test]
fn down_from_the_end_of_a_row_reaches_a_short_row_below() {
    let mut rt = runtime(fixture_state);
    rt.update(|s, tx| crate::focus::focus_key(s, tx, "profiles/card/stress"));
    settle(&mut rt);
    assert_focus(
        &rt,
        "profiles/card/stress",
        "the last card of the first row",
    );
    pad(&mut rt, Action::Down);
    assert_focus(
        &rt,
        &format!("profiles/lobby/{COOP_LOBBY}"),
        "Down from the end of the row",
    );
}
