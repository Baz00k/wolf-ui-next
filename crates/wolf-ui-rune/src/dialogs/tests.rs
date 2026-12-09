//! Headless behaviour tests for the dialogs: focus in, Escape/close out, keyboard PIN entry,
//! wrong-PIN feedback and the domain calls an action press makes.

use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime};

use crate::dev::fixtures;
use crate::domain::AppAction;
use crate::domain::app_actions::PendingAppAction;
use crate::state::{Screen, State};
use crate::theme::palette;
use crate::ui::{Button, ButtonVariant};

use super::*;
use crate::domain::apps::AppFilter;

const SIZE: (f32, f32) = (1000.0, 700.0);
const OPENER: &str = "apps/card/steam";

fn fixture_state() -> State {
    let mut s = State::default();
    fixtures::fill(&mut s);
    s.domain.pulls = Default::default();
    s
}

/// The proof host: one focusable opener (the app card) plus the modal overlay when open.
fn host_view(s: &State, _cx: &mut Cx<State>) -> El {
    let c = palette();
    let mut root = rune::col()
        .key("host")
        .w_full()
        .h_full()
        .fill(c.background)
        .padding(24.0)
        .child(
            Button::new("Steam")
                .key(OPENER)
                .variant(ButtonVariant::Secondary)
                .on_press(|_: &mut State| {}),
        );
    if let Some(overlay) = view(s) {
        root = root.child(overlay);
    }
    root
}

/// The host inside the production root's input tracker (`input::track_root`), in the app as
/// `main.rs` builds it (key hooks, poll), so Escape, Enter, digits and the mouse's back button
/// take their production path.
fn wired_view(s: &State, cx: &mut Cx<State>) -> El {
    crate::input::track_root(host_view(s, cx))
}

fn wired_app() -> rune::App<State> {
    crate::app(rune::AppSpec {
        view: wired_view,
        ..crate::spec(SIZE, State::default)
    })
}

fn runtime(state: State) -> Runtime<State> {
    let mut rt = wired_app().headless_runtime(SIZE, Env::new(true, 1.0));
    rt.state = state;
    rt.frame(0.0);
    rt
}

/// [`runtime`] with a live API handle, for presses whose domain action marks itself pending
/// synchronously and runs the request off the UI thread.
/// [`runtime`] with an API whose requests are never answered, so a started action stays pending
/// for the assertions. Keep the listener alive for the test.
fn runtime_with_api(state: State) -> (std::net::TcpListener, Runtime<State>) {
    let app = wired_app();
    let handle = app.handle();
    let mut rt = app.headless_runtime(SIZE, Env::new(true, 1.0));
    rt.state = state;
    rt.frame(0.0);
    let (listener, client) = crate::mock_wolf::MockWolf::unanswered();
    rt.update(move |s, tx| {
        s.api = Some(crate::api::Api::with_client(handle.clone(), client.clone()));
        tx.instant();
    });
    rt.frame(0.0);
    (listener, rt)
}

/// One key press through the app's key hook. Confirm presses the focused control with a
/// synthesised key that Rune delivers on the next frame, hence two frames.
fn key(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
}

fn app_dialog() -> Dialog {
    Dialog::app_actions(
        fixtures::ALICE_PROFILE_ID.to_string(),
        "254488297".to_string(),
    )
}

fn focused(rt: &Runtime<State>, key_name: &str) -> bool {
    rt.elements()
        .iter()
        .find(|e| e.key.as_deref() == Some(key_name))
        .is_some_and(|e| e.focused)
}

#[test]
fn app_dialog_lists_actions_and_focuses_the_first() {
    let mut rt = runtime(fixture_state());
    rt.update(|s, tx| open(s, tx, app_dialog()));
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);

    let elements = rt.elements();
    assert!(
        elements.iter().any(|e| e.role == "dialog"),
        "modal layer is drawn"
    );
    for label in ["Start", "Start Co-op", "Check for Update"] {
        assert!(
            elements.iter().any(|e| e.label.as_deref() == Some(label)),
            "missing {label} action: {:?}",
            elements
                .iter()
                .filter_map(|e| e.label.clone())
                .collect::<Vec<_>>()
        );
    }
    assert_eq!(
        rt.state.focus.current(),
        Some("dialog/app/start"),
        "open focuses the first action (focus::focus_key)"
    );
    assert!(focused(&rt, "dialog/app/start"));
}

#[test]
fn escape_closes_and_restores_the_opener() {
    let mut rt = runtime(fixture_state());
    rt.update(|s, tx| crate::focus::focus_key(s, tx, OPENER));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.focus.current(), Some(OPENER));

    rt.update(|s, tx| {
        open(
            s,
            tx,
            Dialog::profile_pin(fixtures::PIN_PROFILE_ID.to_string()),
        )
    });
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.dialogs.open.is_some());

    key(&mut rt, Key::Escape);
    rt.frame(1.0 / 60.0);

    assert!(rt.state.dialogs.open.is_none(), "Escape closes the dialog");
    assert_eq!(
        rt.state.focus.current(),
        Some(OPENER),
        "focus is back on the opener"
    );
    assert!(focused(&rt, OPENER));
}

#[test]
fn clicking_cancel_requests_one_back() {
    let mut rt = runtime(fixture_state());
    rt.update(|s, tx| open(s, tx, app_dialog()));
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);

    let (x, y) = rt.find("dialog/app/cancel").expect("cancel button");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);

    assert_eq!(
        rt.state.audio.take_requested(),
        vec![crate::audio::Sound::Back],
        "a pointer Cancel is a Back blip, never Select too"
    );
    assert!(rt.state.dialogs.open.is_none(), "Cancel closed the dialog");
}

#[test]
fn tapping_outside_requests_one_back() {
    let mut rt = runtime(fixture_state());
    rt.update(|s, tx| open(s, tx, app_dialog()));
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);

    // The scrim: any point outside the centred panel dismisses.
    rt.pointer_down(8.0, 8.0);
    rt.pointer_up(8.0, 8.0);
    rt.frame(1.0 / 60.0);

    assert_eq!(
        rt.state.audio.take_requested(),
        vec![crate::audio::Sound::Back],
        "dismissing a dialog with the pointer is Back"
    );
    assert!(
        rt.state.dialogs.open.is_none(),
        "the scrim closed the dialog"
    );
}

#[test]
fn close_returns_focus_and_clears_the_dialog() {
    let mut rt = runtime(fixture_state());
    rt.update(|s, tx| crate::focus::focus_key(s, tx, OPENER));
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| open(s, tx, app_dialog()));
    rt.frame(1.0 / 60.0);

    rt.update(|s, tx| {
        assert!(close(s, tx));
        assert!(!close(s, tx), "a second close is a no-op");
    });
    rt.frame(1.0 / 60.0);

    assert!(rt.state.dialogs.open.is_none());
    assert_eq!(rt.state.focus.current(), Some(OPENER));
    assert!(focused(&rt, OPENER));
}

#[test]
fn profile_pin_accepts_keyboard_digits_and_navigates() {
    let mut rt = runtime(fixture_state());
    rt.update(|s, tx| {
        open(
            s,
            tx,
            Dialog::profile_pin(fixtures::PIN_PROFILE_ID.to_string()),
        )
    });
    rt.frame(1.0 / 60.0);

    for digit in ["1", "2", "3", "4"] {
        key(&mut rt, Key::Text(digit.to_string()));
    }
    assert_eq!(rt.state.dialogs.pin(), vec![1, 2, 3, 4]);

    rt.update(|s, tx| crate::focus::focus_key(s, tx, "dialog-pin-submit"));
    rt.frame(1.0 / 60.0);
    key(&mut rt, Key::Text(" ".to_string()));

    assert!(
        rt.state.dialogs.open.is_none(),
        "the right PIN closes the dialog"
    );
    assert_eq!(
        rt.state.screen,
        Screen::ProfileApps {
            profile_id: fixtures::PIN_PROFILE_ID.to_string()
        },
        "success navigates into the profile"
    );
}

#[test]
fn profile_pin_wrong_pin_closes_the_dialog_and_toasts() {
    let mut rt = runtime(fixture_state());
    rt.update(|s, tx| crate::focus::focus_key(s, tx, OPENER));
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| {
        open(
            s,
            tx,
            Dialog::profile_pin(fixtures::PIN_PROFILE_ID.to_string()),
        )
    });
    rt.frame(1.0 / 60.0);

    for _ in 0..4 {
        key(&mut rt, Key::Text("9".to_string()));
    }
    rt.update(|s, tx| crate::focus::focus_key(s, tx, "dialog-pin-submit"));
    rt.frame(1.0 / 60.0);
    key(&mut rt, Key::Text(" ".to_string()));

    assert!(
        rt.state.dialogs.open.is_none(),
        "Dioxus closes the prompt on a wrong profile PIN"
    );
    assert!(
        rt.state
            .toasts
            .messages()
            .iter()
            .any(|toast| toast.kind == crate::ui::toast::ToastKind::Error
                && toast.title == crate::domain::app_actions::INCORRECT_PIN_MESSAGE),
        "the wrong PIN is reported as an error toast"
    );
    assert_eq!(rt.state.screen, Screen::Profiles, "no navigation");
    assert_eq!(
        rt.state.focus.current(),
        Some(OPENER),
        "focus returns to the profile card that opened the prompt"
    );
}

#[test]
fn start_on_an_app_calls_run_app_action() {
    // The domain action needs an API handle (it sets `pending_app_action` synchronously and runs
    // the request off the UI thread). Build a real headless app and install one after frame 0.
    let (_wolf, mut rt) = runtime_with_api(fixture_state());

    rt.update(|s, tx| open(s, tx, app_dialog()));
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.focus.current(), Some("dialog/app/start"));

    // Enter is the keyboard/gamepad-A path in the real app (input::on_key_capture -> focus).
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);

    assert_eq!(
        rt.state.domain.pending_app_action,
        Some(PendingAppAction {
            profile_id: fixtures::ALICE_PROFILE_ID.to_string(),
            app_id: "254488297".to_string(),
            action: AppAction::Start,
        }),
        "Start runs domain::run_app_action, which marks the action pending"
    );
    assert!(
        rt.state.dialogs.open.is_some(),
        "the menu stays open while the action runs (it closes on completion)"
    );
}

#[test]
fn busy_dialog_shows_a_spinner_and_disables_the_other_actions() {
    let mut state = fixture_state();
    state.domain.pending_app_action = Some(PendingAppAction {
        profile_id: fixtures::ALICE_PROFILE_ID.to_string(),
        app_id: "254488297".to_string(),
        action: AppAction::Start,
    });
    let mut rt = runtime(state);
    rt.update(|s, tx| open(s, tx, app_dialog()));
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);

    let elements = rt.elements();
    assert!(
        elements.iter().any(|e| e.key.as_deref() == Some("spinner")),
        "the running action row shows a spinner"
    );
    let start = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("dialog/app/start"))
        .expect("Start row");
    assert!(
        !start.focusable,
        "the running action cannot be pressed again"
    );
    let coop = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("dialog/app/coop"))
        .expect("Start Co-op row");
    assert!(!coop.focusable, "other actions are disabled while one runs");
}

#[test]
fn coop_pin_question_runs_start_coop_with_the_entered_pin() {
    let (_wolf, mut rt) = runtime_with_api(fixture_state());

    rt.update(|s, tx| open(s, tx, app_dialog()));
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);

    // Start Co-op -> "Protect lobby?" with No PIN focused.
    rt.update(|s, tx| crate::focus::focus_key(s, tx, "dialog/app/coop"));
    rt.frame(1.0 / 60.0);
    assert!(focused(&rt, "dialog/app/coop"));
    key(&mut rt, Key::Text(" ".to_string()));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.dialogs.app_step(), Some(&AppStep::ProtectCoop));
    assert!(
        focused(&rt, "dialog/protect/no"),
        "the question focuses No PIN"
    );

    // Add PIN -> keypad, then type 1234 and Create.
    rt.update(|s, tx| crate::focus::focus_key(s, tx, "dialog/protect/add"));
    rt.frame(1.0 / 60.0);
    key(&mut rt, Key::Text(" ".to_string()));
    assert_eq!(
        rt.state.dialogs.app_step(),
        Some(&AppStep::CoopPin(Vec::new())),
        "Add PIN opens the keypad"
    );
    for digit in ["1", "2", "3", "4"] {
        key(&mut rt, Key::Text(digit.to_string()));
    }
    rt.update(|s, tx| crate::focus::focus_key(s, tx, "dialog-pin-submit"));
    rt.frame(1.0 / 60.0);
    key(&mut rt, Key::Text(" ".to_string()));

    assert_eq!(
        rt.state.domain.pending_app_action,
        Some(PendingAppAction {
            profile_id: fixtures::ALICE_PROFILE_ID.to_string(),
            app_id: "254488297".to_string(),
            action: AppAction::StartCoop,
        }),
        "Create runs Start Co-op with the PIN, which the domain marks pending"
    );
    assert!(
        rt.state.dialogs.pin().is_empty(),
        "the PIN is not kept after submit"
    );
}

#[test]
fn stopping_a_lobby_that_belongs_to_a_pin_profile_asks_for_the_owner_pin() {
    let mut state = fixture_state();
    let mut lobby = state
        .domain
        .lobbies
        .first()
        .cloned()
        .expect("fixture lobby");
    lobby.id = "bob-lobby".to_string();
    lobby.name = "Bob's lobby".to_string();
    lobby.started_by_profile_id = fixtures::PIN_PROFILE_ID.to_string();
    lobby.pin_required = false;
    state.domain.lobbies.push(lobby);
    let mut rt = runtime(state);

    rt.update(|s, tx| open(s, tx, Dialog::lobby_actions("bob-lobby".to_string())));
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| crate::focus::focus_key(s, tx, "dialog/lobby/stop"));
    rt.frame(1.0 / 60.0);
    assert!(focused(&rt, "dialog/lobby/stop"));
    key(&mut rt, Key::Text(" ".to_string()));
    assert_eq!(
        rt.state.dialogs.lobby_step(),
        Some(&LobbyStep::OwnerPin(Vec::new())),
        "the owner's PIN is asked locally before stopping"
    );

    // A wrong owner PIN returns to the action list with an error toast (Dioxus).
    for _ in 0..4 {
        key(&mut rt, Key::Text("9".to_string()));
    }
    rt.update(|s, tx| crate::focus::focus_key(s, tx, "dialog-pin-submit"));
    rt.frame(1.0 / 60.0);
    key(&mut rt, Key::Text(" ".to_string()));
    assert!(rt.state.dialogs.open.is_some(), "the lobby menu stays open");
    assert_eq!(
        rt.state.dialogs.lobby_step(),
        Some(&LobbyStep::Actions),
        "a wrong owner PIN backs out to the action list"
    );
    assert!(
        rt.state
            .toasts
            .messages()
            .iter()
            .any(|toast| toast.title == crate::domain::app_actions::INCORRECT_PIN_MESSAGE),
        "the wrong PIN is toasted"
    );

    // The right PIN runs Stop; with no API in this fixture the request never starts, so drive
    // the completion the API callback would call.
    rt.update(|s, tx| crate::focus::focus_key(s, tx, "dialog/lobby/stop"));
    rt.frame(1.0 / 60.0);
    key(&mut rt, Key::Text(" ".to_string()));
    assert_eq!(
        rt.state.dialogs.lobby_step(),
        Some(&LobbyStep::OwnerPin(Vec::new()))
    );
    for digit in ["1", "2", "3", "4"] {
        key(&mut rt, Key::Text(digit.to_string()));
    }
    rt.update(|s, tx| crate::focus::focus_key(s, tx, "dialog-pin-submit"));
    rt.frame(1.0 / 60.0);
    key(&mut rt, Key::Text(" ".to_string()));
    assert_eq!(
        rt.state.dialogs.lobby_step(),
        Some(&LobbyStep::Actions),
        "the right owner PIN returns to the busy action list"
    );
    assert!(rt.state.dialogs.pin().is_empty());

    rt.update(|s, tx| crate::dialogs::lobby_action_complete(s, tx, "bob-lobby"));
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state.dialogs.open.is_none(),
        "the request completion closes the menu"
    );
}

#[test]
fn lobby_busy_keeps_the_menu_open_until_the_request_completes() {
    let mut state = fixture_state();
    let lobby_id = state.domain.lobbies[0].id.clone();
    state.domain.pending_lobby_action = Some(crate::domain::PendingLobbyAction {
        lobby_id: lobby_id.clone(),
        action: crate::domain::LobbyAction::Join,
    });
    let mut rt = runtime(state);
    rt.update(|s, tx| crate::focus::focus_key(s, tx, OPENER));
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| open(s, tx, Dialog::lobby_actions(lobby_id.clone())));
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);

    let elements = rt.elements();
    assert!(
        elements.iter().any(|e| e.key.as_deref() == Some("spinner")),
        "the joining row spins while the request is in flight"
    );
    for key_name in ["dialog/lobby/join", "dialog/lobby/stop"] {
        let row = elements
            .iter()
            .find(|e| e.key.as_deref() == Some(key_name))
            .unwrap_or_else(|| panic!("{key_name} row"));
        assert!(!row.focusable, "{key_name} is disabled while busy");
    }
    let cancel = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("dialog/lobby/cancel"))
        .expect("cancel");
    assert!(!cancel.focusable, "Cancel is disabled while busy");

    // Escape and close are consumed while the request runs.
    key(&mut rt, Key::Escape);
    assert!(
        rt.state.dialogs.open.is_some(),
        "Escape must not close a busy menu"
    );

    rt.update(|s, tx| {
        s.domain.pending_lobby_action = None;
        crate::dialogs::lobby_action_complete(s, tx, &lobby_id);
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state.dialogs.open.is_none(),
        "the completion closes the menu"
    );
    assert_eq!(
        rt.state.focus.current(),
        Some(OPENER),
        "focus returns to the card that opened the menu"
    );
}

#[test]
fn cancelling_the_coop_pin_returns_to_the_protect_question() {
    let mut rt = runtime(fixture_state());
    rt.update(|s, tx| open(s, tx, app_dialog()));
    rt.frame(1.0 / 60.0);
    rt.update(|s, _tx| s.dialogs.set_app_step(AppStep::CoopPin(vec![1, 2])));
    rt.frame(1.0 / 60.0);
    rt.click("dialog-pin-cancel");
    rt.frame(1.0 / 60.0);

    assert_eq!(
        rt.state.dialogs.app_step(),
        Some(&AppStep::ProtectCoop),
        "Dioxus returns the co-op PIN prompt to 'Protect lobby?'"
    );
    assert!(focused(&rt, "dialog/protect/no"));
}

#[test]
fn cancelling_the_lobby_pin_returns_to_the_action_list() {
    let state = fixture_state();
    let lobby_id = state.domain.lobbies[0].id.clone();
    let mut rt = runtime(state);
    rt.update(|s, tx| open(s, tx, Dialog::lobby_actions(lobby_id.clone())));
    rt.frame(1.0 / 60.0);
    rt.update(|s, _tx| {
        s.dialogs.set_lobby_step(LobbyStep::LobbyPin {
            action: crate::domain::LobbyAction::Join,
            pin: vec![1],
        })
    });
    rt.frame(1.0 / 60.0);
    rt.click("dialog-pin-cancel");
    rt.frame(1.0 / 60.0);

    assert_eq!(
        rt.state.dialogs.lobby_step(),
        Some(&LobbyStep::Actions),
        "Dioxus dismisses the PIN prompt back to the lobby action list"
    );
    assert!(focused(&rt, "dialog/lobby/join"));
}

#[test]
fn app_busy_cancel_and_escape_are_ignored() {
    let mut state = fixture_state();
    state.domain.pending_app_action = Some(PendingAppAction {
        profile_id: fixtures::ALICE_PROFILE_ID.to_string(),
        app_id: "254488297".to_string(),
        action: AppAction::Start,
    });
    let mut rt = runtime(state);
    rt.update(|s, tx| open(s, tx, app_dialog()));
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);

    let cancel = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("dialog/app/cancel"))
        .expect("cancel");
    assert!(!cancel.focusable, "Cancel is disabled while an action runs");

    key(&mut rt, Key::Escape);
    assert!(
        rt.state.dialogs.open.is_some(),
        "Dioxus refuses to close a loading action menu"
    );
}

#[test]
fn pin_entry_stops_at_eight_digits_and_delete_clear_work() {
    let mut rt = runtime(fixture_state());
    rt.update(|s, tx| {
        open(
            s,
            tx,
            Dialog::profile_pin(fixtures::PIN_PROFILE_ID.to_string()),
        )
    });
    rt.frame(1.0 / 60.0);

    for digit in ["1", "2", "3", "4", "5", "6", "7", "8", "9"] {
        key(&mut rt, Key::Text(digit.to_string()));
    }
    assert_eq!(
        rt.state.dialogs.pin(),
        vec![1, 2, 3, 4, 5, 6, 7, 8],
        "MAX_PIN_DIGITS is 8"
    );

    key(&mut rt, Key::Backspace);
    assert_eq!(
        rt.state.dialogs.pin().len(),
        7,
        "Backspace removes one digit"
    );

    rt.click("dialog-pin-clear");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.dialogs.pin().is_empty(), "Clear empties the PIN");
}

#[test]
fn dialog_widths_match_the_dioxus_max_widths() {
    let mut rt = runtime(fixture_state());
    rt.update(|s, tx| open(s, tx, app_dialog()));
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    let panel = |rt: &Runtime<State>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("{key}"))
            .rect[2]
    };
    assert!(
        (panel(&rt, "dialog-panel") - crate::ui::dialog::WIDTH_LG).abs() < 0.5,
        "action menu is max-w-lg"
    );

    rt.update(|s, tx| {
        open(
            s,
            tx,
            Dialog::profile_pin(fixtures::PIN_PROFILE_ID.to_string()),
        )
    });
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert!(
        (panel(&rt, "dialog-panel") - crate::ui::dialog::WIDTH_MD).abs() < 0.5,
        "PIN keypad is max-w-md"
    );
}

// The open dialog's heading (which step is showing).
fn title(rt: &Runtime<State>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("dialog-title"))
        .and_then(|e| e.text)
}

/// Long enough for a step change or a dialog's exit to finish animating.
fn settle(rt: &mut Runtime<State>) {
    for _ in 0..4 {
        rt.frame(0.25);
    }
}

/// The mouse's back side button, pressed over `(x, y)`.
fn mouse_back(rt: &mut Runtime<State>, (x, y): (f32, f32)) {
    rt.button_down(x, y, rune::PointerButton::Back);
    rt.button_up(x, y, rune::PointerButton::Back);
    settle(rt);
}

fn panel_centre(rt: &Runtime<State>) -> (f32, f32) {
    let [x, y, w, h] = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("dialog-panel"))
        .expect("dialog panel")
        .rect;
    (x + w / 2.0, y + h / 2.0)
}

fn open_lobby(rt: &mut Runtime<State>, lobby_id: &str) {
    let lobby_id = lobby_id.to_string();
    rt.update(|s, tx| crate::focus::focus_key(s, tx, OPENER));
    settle(rt);
    rt.update(move |s, tx| open(s, tx, Dialog::lobby_actions(lobby_id)));
    settle(rt);
}

#[test]
fn the_mouse_back_button_closes_the_profile_pin_gate() {
    let mut rt = runtime(fixture_state());
    rt.update(|s, tx| crate::focus::focus_key(s, tx, OPENER));
    settle(&mut rt);
    rt.update(|s, tx| {
        open(
            s,
            tx,
            Dialog::profile_pin(fixtures::PIN_PROFILE_ID.to_string()),
        )
    });
    settle(&mut rt);
    assert_eq!(title(&rt).as_deref(), Some("Profile PIN required"));

    let centre = panel_centre(&rt);
    mouse_back(&mut rt, centre);
    assert!(
        rt.state.dialogs.open.is_none(),
        "mouse Back dismisses the PIN gate like Escape"
    );
    assert!(focused(&rt, OPENER));
    assert_eq!(
        rt.state.audio.take_requested(),
        vec![crate::audio::Sound::Back]
    );
}

#[test]
fn mouse_back_on_the_owner_pin_returns_to_stop() {
    let mut state = fixture_state();
    let mut lobby = state.domain.lobbies[0].clone();
    lobby.id = "bob-lobby".to_string();
    lobby.name = "Bob's lobby".to_string();
    lobby.started_by_profile_id = fixtures::PIN_PROFILE_ID.to_string();
    lobby.pin_required = false;
    state.domain.lobbies.push(lobby);
    let mut rt = runtime(state);
    open_lobby(&mut rt, "bob-lobby");
    rt.click("dialog/lobby/stop");
    settle(&mut rt);
    assert_eq!(title(&rt).as_deref(), Some("PIN required"));

    let centre = panel_centre(&rt);
    mouse_back(&mut rt, centre);
    assert_eq!(title(&rt).as_deref(), Some("Bob's lobby"));
    assert!(focused(&rt, "dialog/lobby/stop"));
}

/// Opener focused, Steam's action menu open, then Start Co-op -> Add PIN by pointer, as a player
/// would reach "Choose lobby PIN".
fn open_coop_pin() -> Runtime<State> {
    let mut rt = runtime(fixture_state());
    rt.update(|s, tx| crate::focus::focus_key(s, tx, OPENER));
    settle(&mut rt);
    rt.update(|s, tx| open(s, tx, app_dialog()));
    settle(&mut rt);
    rt.click("dialog/app/coop");
    settle(&mut rt);
    assert_eq!(title(&rt).as_deref(), Some("Protect lobby?"));
    rt.click("dialog/protect/add");
    settle(&mut rt);
    assert_eq!(title(&rt).as_deref(), Some("Choose lobby PIN"));
    let _ = rt.state.audio.take_requested();
    rt
}

#[test]
fn escape_steps_back_through_the_coop_flow_one_level_at_a_time() {
    let mut rt = open_coop_pin();

    key(&mut rt, Key::Escape);
    settle(&mut rt);
    assert_eq!(
        title(&rt).as_deref(),
        Some("Protect lobby?"),
        "Escape on the co-op keypad backs out to 'Protect lobby?', like its Cancel"
    );
    assert!(focused(&rt, "dialog/protect/no"));

    key(&mut rt, Key::Escape);
    settle(&mut rt);
    assert!(
        rt.state.dialogs.open.is_some(),
        "the action menu itself is still open"
    );
    assert_eq!(title(&rt).as_deref(), Some("Steam"));
    assert!(
        focused(&rt, "dialog/app/coop"),
        "focus returns to the Start Co-op row the player pressed"
    );

    key(&mut rt, Key::Escape);
    settle(&mut rt);
    assert!(
        rt.state.dialogs.open.is_none(),
        "Escape on the top level closes"
    );
    assert!(focused(&rt, OPENER));
}

#[test]
fn gamepad_b_steps_back_like_escape() {
    let mut rt = open_coop_pin();
    // What the gamepad thread does for B.
    rt.update(|s, tx| {
        crate::input::dispatch(s, tx, crate::input::Action::Back);
    });
    settle(&mut rt);
    assert_eq!(title(&rt).as_deref(), Some("Protect lobby?"));
    assert!(focused(&rt, "dialog/protect/no"));
    assert_eq!(
        rt.state.audio.take_requested(),
        vec![crate::audio::Sound::Back]
    );
}

#[test]
fn the_mouse_back_button_steps_back_in_a_pin_prompt() {
    let mut rt = open_coop_pin();

    let centre = panel_centre(&rt);
    mouse_back(&mut rt, centre);
    assert_eq!(
        title(&rt).as_deref(),
        Some("Protect lobby?"),
        "mouse Back over the keypad steps back one level"
    );
    assert_eq!(
        rt.state.audio.take_requested(),
        vec![crate::audio::Sound::Back],
        "one Back blip"
    );

    // Over the scrim this time.
    mouse_back(&mut rt, (8.0, 8.0));
    assert_eq!(title(&rt).as_deref(), Some("Steam"));
    assert_eq!(
        rt.state.audio.take_requested(),
        vec![crate::audio::Sound::Back]
    );
    assert!(focused(&rt, "dialog/app/coop"));
}

#[test]
fn escape_on_a_lobby_pin_prompt_returns_to_the_action_list() {
    let state = fixture_state();
    let lobby_id = state.domain.lobbies[0].id.clone();
    assert!(
        state.domain.lobbies[0].pin_required,
        "fixture lobby has a PIN"
    );
    let mut rt = runtime(state);
    open_lobby(&mut rt, &lobby_id);
    rt.click("dialog/lobby/join");
    settle(&mut rt);
    assert_eq!(title(&rt).as_deref(), Some("Lobby PIN required"));

    key(&mut rt, Key::Escape);
    settle(&mut rt);
    assert!(rt.state.dialogs.open.is_some(), "the lobby menu stays open");
    assert_eq!(
        title(&rt).as_deref(),
        Some(rt.state.domain.lobbies[0].name.as_str())
    );
    assert!(focused(&rt, "dialog/lobby/join"));
}

#[test]
fn backing_out_of_protect_lobby_returns_to_the_coop_row() {
    let mut rt = runtime(fixture_state());
    rt.update(|s, tx| open(s, tx, app_dialog()));
    settle(&mut rt);
    rt.click("dialog/app/coop");
    settle(&mut rt);
    assert_eq!(title(&rt).as_deref(), Some("Protect lobby?"));

    // A scrim press is the pointer's way back.
    rt.pointer_down(8.0, 8.0);
    rt.pointer_up(8.0, 8.0);
    settle(&mut rt);
    assert_eq!(title(&rt).as_deref(), Some("Steam"));
    assert!(
        focused(&rt, "dialog/app/coop"),
        "focus goes back to the row the player pressed, not the first one"
    );
}

#[test]
fn backing_out_of_protect_lobby_falls_back_to_the_first_enabled_action() {
    let mut rt = runtime(fixture_state());
    rt.update(|s, tx| open(s, tx, app_dialog()));
    settle(&mut rt);
    rt.click("dialog/app/coop");
    settle(&mut rt);
    assert_eq!(title(&rt).as_deref(), Some("Protect lobby?"));

    // Steam starts playing while the question is up: its menu is now Connect / Stop.
    rt.update(|s, _| {
        let mut lobby = s.domain.lobbies[0].clone();
        lobby.id = "steam-session".to_string();
        lobby.name = "Steam".to_string();
        lobby.started_by_profile_id = fixtures::ALICE_PROFILE_ID.to_string();
        lobby.multi_user = false;
        s.domain
            .profile_apps
            .get_mut(fixtures::ALICE_PROFILE_ID)
            .and_then(crate::domain::Loadable::ready_mut)
            .expect("alice's apps")
            .lobbies
            .push(lobby);
    });
    settle(&mut rt);

    key(&mut rt, Key::Escape);
    settle(&mut rt);
    assert_eq!(title(&rt).as_deref(), Some("Steam"));
    assert!(
        rt.elements()
            .iter()
            .all(|e| e.key.as_deref() != Some("dialog/app/coop")),
        "no co-op row on a playing app"
    );
    assert!(
        focused(&rt, "dialog/app/connect"),
        "focus lands on the first enabled action"
    );
}

#[test]
fn choosing_a_lobby_action_keeps_the_menu_open_for_its_busy_row() {
    let mut state = fixture_state();
    let mut lobby = state.domain.lobbies[0].clone();
    lobby.pin_required = false;
    lobby.started_by_profile_id = fixtures::ALICE_PROFILE_ID.to_string();
    let lobby_id = lobby.id.clone();
    state.domain.lobbies[0] = lobby;
    let mut rt = runtime(state);
    rt.update(|s, tx| open(s, tx, Dialog::lobby_actions(lobby_id.clone())));
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| crate::focus::focus_key(s, tx, "dialog/lobby/join"));
    rt.frame(1.0 / 60.0);
    key(&mut rt, Key::Text(" ".to_string()));

    assert!(
        rt.state.dialogs.open.is_some(),
        "Dioxus does not close the lobby menu when the request starts"
    );
    assert_eq!(rt.state.dialogs.lobby_step(), Some(&LobbyStep::Actions));
}

#[test]
fn the_mouse_back_button_over_the_scrim_closes_a_top_level_dialog_once() {
    let mut rt = runtime(fixture_state());
    rt.update(|s, tx| crate::focus::focus_key(s, tx, OPENER));
    settle(&mut rt);
    rt.update(|s, tx| open(s, tx, app_dialog()));
    settle(&mut rt);
    let _ = rt.state.audio.take_requested();

    mouse_back(&mut rt, (8.0, 8.0));
    assert!(
        rt.state.dialogs.open.is_none(),
        "Rune drops the back button off a modal panel; the dialog must still hear it"
    );
    assert_eq!(
        rt.state.audio.take_requested(),
        vec![crate::audio::Sound::Back]
    );
    assert_eq!(
        rt.state.input.dispatched, 0,
        "the press is the dialog's, not a second Back for the screen underneath"
    );
    assert!(focused(&rt, OPENER));
}

#[test]
fn the_dialog_card_is_the_library_card() {
    let s = fixture_state();
    let mut checked = 0;
    for (profile_id, apps) in &s.domain.profile_apps {
        let Some(data) = apps.ready() else { continue };
        for card in crate::dev::fixtures::app_cards(data, profile_id, AppFilter::Alphabetical) {
            assert_eq!(app_card(&s, profile_id, &card.id).as_ref(), Some(&card));
            checked += 1;
        }
        assert_eq!(app_card(&s, profile_id, "no-such-app"), None);
    }
    assert!(checked > 0, "fixtures have apps");
}
