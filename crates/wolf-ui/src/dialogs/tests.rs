//! Headless behaviour tests for the dialogs: the ways back out, keyboard PIN entry, the domain
//! calls an action press makes and what a dialog does while Wolf works.

use rune::{Env, Key, PointerButton, Runtime};

use crate::audio::Sound;
use crate::dev::fixtures;
use crate::domain::app_actions::{ActionError, PendingAppAction};
use crate::domain::{AppAction, Outcome, PendingLobbyAction};
use crate::input::Action;
use crate::state::{Screen, State};
use crate::test_support::{
    TV, app_runtime, assert_focus, element, find, fixture_state, focus_on, key, pad, settle,
};

use super::*;

const ALICE: &str = fixtures::ALICE_PROFILE_ID;
const STEAM: &str = "254488297";
const STEAM_CARD: &str = "apps/card/254488297";
const COOP_LOBBY: &str = "fixture-lobby-coop";
/// A lobby Bob started, without a PIN of its own. Bob's profile has one.
const BOBS_LOBBY: &str = "bob-lobby";

/// Steam's action menu, opened from its card in Alice's library.
fn steam_menu() -> Runtime<State> {
    let mut rt = app_runtime(TV, || {
        let mut s = fixture_state();
        s.screen = Screen::ProfileApps {
            profile_id: ALICE.to_owned(),
        };
        s
    });
    open_from(&mut rt, STEAM_CARD);
    rt
}

/// A lobby's action menu, opened from its card on the profiles screen.
fn lobby_menu(lobby_id: &str) -> Runtime<State> {
    let mut rt = app_runtime(TV, || {
        let mut s = fixture_state();
        let mut lobby = s.domain.lobbies[0].clone();
        lobby.id = BOBS_LOBBY.to_string();
        lobby.name = "Bob's lobby".to_string();
        lobby.started_by_profile_id = fixtures::PIN_PROFILE_ID.to_string();
        lobby.pin_required = false;
        s.domain.lobbies.push(lobby);
        s
    });
    open_from(&mut rt, &crate::screens::profiles::lobby_key(lobby_id));
    rt
}

fn open_from(rt: &mut Runtime<State>, card: &str) {
    focus_on(rt, card);
    key(rt, Key::Enter);
    assert!(rt.state.dialogs.open.is_some());
    rt.state.audio.take_requested();
}

fn choose(rt: &mut Runtime<State>, control: &str) {
    focus_on(rt, control);
    key(rt, Key::Enter);
}

fn type_digits(rt: &mut Runtime<State>, digits: &str) {
    for digit in digits.chars() {
        key(rt, Key::Text(digit.to_string()));
    }
}

/// The open dialog's heading: which step is showing.
fn title(rt: &Runtime<State>) -> Option<String> {
    find(rt, "dialog-title").and_then(|e| e.text)
}

fn click_at(rt: &mut Runtime<State>, (x, y): (f32, f32)) {
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn mouse_back(rt: &mut Runtime<State>, (x, y): (f32, f32)) {
    rt.button_down(x, y, PointerButton::Back);
    rt.button_up(x, y, PointerButton::Back);
    settle(rt);
}

const SCRIM: (f32, f32) = (8.0, 8.0);

/// Every way out of a dialog goes back one step with one Back sound, and lands on the control
/// that led there: keypad → "Protect lobby?" → Steam's actions → closed.
#[test]
fn every_way_back_steps_out_one_level_at_a_time() {
    type Way = fn(&mut Runtime<State>);
    let ways: [(&str, Way); 6] = [
        ("Escape", |rt| key(rt, Key::Escape)),
        ("gamepad B", |rt| pad(rt, Action::Back)),
        ("scrim press", |rt| click_at(rt, SCRIM)),
        ("mouse Back on the scrim", |rt| mouse_back(rt, SCRIM)),
        ("mouse Back on the panel", |rt| {
            let panel = rt.find("dialog-panel").expect("panel");
            mouse_back(rt, panel);
        }),
        ("Cancel", |rt| {
            // "Protect lobby?" has no Cancel button: its answers are the footer.
            let cancel = ["dialog-pin-cancel", "dialog/app/cancel"]
                .into_iter()
                .find(|key| find(rt, key).is_some());
            match cancel {
                Some(cancel) => {
                    rt.click(cancel);
                    settle(rt);
                }
                None => key(rt, Key::Escape),
            }
        }),
    ];
    for (way, back) in ways {
        let mut rt = steam_menu();
        choose(&mut rt, "dialog/app/coop");
        choose(&mut rt, "dialog/protect/add");
        assert_eq!(title(&rt).as_deref(), Some("Choose lobby PIN"));
        rt.state.audio.take_requested();

        for (step, focus) in [
            (Some("Protect lobby?"), "dialog/protect/no"),
            (Some("Steam"), "dialog/app/coop"),
            (None, STEAM_CARD),
        ] {
            back(&mut rt);
            assert_eq!(title(&rt).as_deref(), step, "{way}");
            assert_focus(&rt, focus, way);
            assert_eq!(
                rt.state.audio.take_requested(),
                vec![Sound::Back],
                "{way}: one Back blip"
            );
        }
        assert!(
            matches!(rt.state.screen, Screen::ProfileApps { .. }),
            "{way}: the screen underneath hears none of it"
        );
    }
}

#[test]
fn a_press_inside_the_panel_does_not_dismiss() {
    let mut rt = steam_menu();
    let heading = rt.find("dialog-title").expect("heading");
    click_at(&mut rt, heading);
    assert!(rt.state.dialogs.open.is_some());
}

#[test]
fn backing_out_of_a_lobby_pin_returns_to_the_row_that_asked() {
    for (lobby, row, prompt) in [
        (COOP_LOBBY, "dialog/lobby/join", "Lobby PIN required"),
        (BOBS_LOBBY, "dialog/lobby/stop", "PIN required"),
    ] {
        let mut rt = lobby_menu(lobby);
        let menu = title(&rt);
        choose(&mut rt, row);
        assert_eq!(title(&rt).as_deref(), Some(prompt));
        key(&mut rt, Key::Escape);
        assert_eq!(title(&rt), menu);
        assert_focus(&rt, row, prompt);
    }
}

#[test]
fn backing_out_of_protect_lobby_falls_back_to_the_first_enabled_action() {
    let mut rt = steam_menu();
    choose(&mut rt, "dialog/app/coop");

    // Steam starts playing while the question is up: its menu is now Connect / Stop.
    rt.update(|s, _| {
        let mut lobby = s.domain.lobbies[0].clone();
        lobby.id = "steam-session".to_string();
        lobby.name = "Steam".to_string();
        lobby.multi_user = false;
        s.domain
            .profile_apps
            .get_mut(ALICE)
            .and_then(|remote| remote.data.ready_mut())
            .expect("alice's apps")
            .lobbies
            .push(lobby);
    });
    settle(&mut rt);

    key(&mut rt, Key::Escape);
    assert!(find(&rt, "dialog/app/coop").is_none());
    assert_focus(&rt, "dialog/app/connect", "the first enabled action");
}

/// The menu with an API whose requests are never answered, so a started action stays pending.
/// Keep the listener alive for the test.
fn steam_menu_with_api() -> (std::net::TcpListener, Runtime<State>) {
    let app = crate::app(crate::spec(TV, || {
        let mut s = fixture_state();
        s.screen = Screen::ProfileApps {
            profile_id: ALICE.to_owned(),
        };
        s
    }));
    let handle = app.handle();
    let mut rt = app.headless_runtime(TV, Env::new(true, 1.0));
    let (listener, client) = crate::mock_wolf::MockWolf::unanswered();
    rt.update(move |s, _| {
        s.api = Some(crate::api::Api::with_client(handle.clone(), client.clone()));
    });
    settle(&mut rt);
    open_from(&mut rt, STEAM_CARD);
    (listener, rt)
}

fn pending(action: AppAction) -> PendingAppAction {
    PendingAppAction {
        profile_id: ALICE.to_string(),
        app_id: STEAM.to_string(),
        action,
    }
}

#[test]
fn start_runs_the_action_and_keeps_the_menu_up_while_it_does() {
    let (_wolf, mut rt) = steam_menu_with_api();
    key(&mut rt, Key::Enter);
    assert_eq!(
        rt.state.domain.pending_app_action,
        Some(pending(AppAction::Start))
    );
    assert!(rt.state.dialogs.open.is_some());
}

#[test]
fn a_chosen_coop_pin_starts_the_lobby() {
    let (_wolf, mut rt) = steam_menu_with_api();
    choose(&mut rt, "dialog/app/coop");
    choose(&mut rt, "dialog/protect/add");
    type_digits(&mut rt, "1234");
    choose(&mut rt, "dialog-pin-submit");
    assert_eq!(
        rt.state.domain.pending_app_action,
        Some(pending(AppAction::StartCoop))
    );
    assert!(rt.state.dialogs.pin().is_empty(), "the PIN is not kept");
}

/// While Wolf works on a menu's action its row spins, nothing in it can be pressed and Back is
/// refused. The answer closes it, whatever it is, and focus returns to the card.
#[test]
fn a_busy_menu_stays_up_until_wolf_answers() {
    let start_app: fn(&mut State) =
        |s| s.domain.pending_app_action = Some(pending(AppAction::Start));
    let join_lobby: fn(&mut State) = |s| {
        s.domain.pending_lobby_action = Some(PendingLobbyAction {
            lobby_id: COOP_LOBBY.to_string(),
            action: LobbyAction::Join,
        });
    };
    let error = || Err(ActionError::Other("Wolf said no.".to_owned()));
    for (mut rt, start, rows, outcome, card) in [
        (
            steam_menu(),
            start_app,
            ["start", "coop", "cancel"].map(|row| format!("dialog/app/{row}")),
            Outcome::AppAction {
                profile_id: ALICE.to_owned(),
                app_id: STEAM.to_owned(),
                action: AppAction::Start,
                result: error(),
            },
            STEAM_CARD.to_owned(),
        ),
        (
            lobby_menu(COOP_LOBBY),
            join_lobby,
            ["join", "stop", "cancel"].map(|row| format!("dialog/lobby/{row}")),
            Outcome::LobbyAction {
                lobby_id: COOP_LOBBY.to_owned(),
                action: LobbyAction::Join,
                result: error(),
            },
            crate::screens::profiles::lobby_key(COOP_LOBBY),
        ),
    ] {
        rt.update(move |s, _| start(s));
        settle(&mut rt);
        element(&rt, "spinner");
        for row in &rows {
            assert!(!element(&rt, row).focusable, "{row} is disabled");
        }
        key(&mut rt, Key::Escape);
        assert!(rt.state.dialogs.open.is_some(), "Back is refused");

        rt.update(move |s, tx| {
            s.domain.pending_app_action = None;
            s.domain.pending_lobby_action = None;
            crate::state::react(s, tx, outcome);
        });
        settle(&mut rt);
        assert_eq!(rt.state.dialogs.open, None);
        assert_focus(&rt, &card, "the card that opened the menu");
        assert_eq!(rt.state.toasts.messages().len(), 1, "the failure shows");
        assert!(!rt.animating, "the spinner costs nothing once it is gone");
    }
}

#[test]
fn stopping_a_pin_profiles_lobby_asks_for_the_owners_pin() {
    let mut rt = lobby_menu(BOBS_LOBBY);
    for (digits, wrong) in [("9999", true), ("1234", false)] {
        choose(&mut rt, "dialog/lobby/stop");
        assert_eq!(
            rt.state.dialogs.lobby_step(),
            Some(&LobbyStep::OwnerPin(Vec::new()))
        );
        type_digits(&mut rt, digits);
        focus_on(&mut rt, "dialog-pin-submit");
        rt.state.toasts = Default::default();
        key(&mut rt, Key::Enter);
        assert_eq!(rt.state.dialogs.lobby_step(), Some(&LobbyStep::Actions));
        let reported = rt
            .state
            .toasts
            .messages()
            .iter()
            .any(|toast| toast.title == crate::domain::app_actions::INCORRECT_PIN_MESSAGE);
        assert_eq!(reported, wrong, "{digits}");
    }
}

#[test]
fn pin_entry_stops_at_eight_digits_and_delete_clear_work() {
    let mut rt = lobby_menu(COOP_LOBBY);
    choose(&mut rt, "dialog/lobby/join");
    type_digits(&mut rt, "123456789");
    assert_eq!(rt.state.dialogs.pin(), vec![1, 2, 3, 4, 5, 6, 7, 8]);
    key(&mut rt, Key::Backspace);
    assert_eq!(rt.state.dialogs.pin().len(), 7);
    rt.click("dialog-pin-backspace");
    settle(&mut rt);
    assert_eq!(rt.state.dialogs.pin().len(), 6);
    rt.click("dialog-pin-clear");
    settle(&mut rt);
    assert!(rt.state.dialogs.pin().is_empty());
}
