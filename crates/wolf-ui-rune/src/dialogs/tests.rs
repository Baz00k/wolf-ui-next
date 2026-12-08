//! Headless behaviour tests for the dialogs: focus in, Escape/close out, keyboard PIN entry,
//! wrong-PIN feedback and the domain calls an action press makes.

use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime};

use crate::domain::AppAction;
use crate::domain::app_actions::PendingAppAction;
use crate::fixtures;
use crate::state::{Screen, State};
use crate::theme::palette;
use crate::ui::{Button, ButtonVariant};

use super::*;

const SIZE: (f32, f32) = (1000.0, 700.0);
const OPENER: &str = "apps/card/steam";

fn fixture_state() -> State {
    let mut s = State::default();
    fixtures::fill(&mut s);
    s.domain.pulls = Default::default();
    s
}

/// The proof host: one focusable opener (the app card) plus the modal overlay when open.
fn host_view(s: &State, cx: &mut Cx<State>) -> El {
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
    if let Some(overlay) = view(s, cx) {
        root = root.child(overlay);
    }
    root
}

fn runtime(state: State) -> Runtime<State> {
    let mut rt = Runtime::new(state, host_view, SIZE, Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn key(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
}

fn app_dialog() -> Dialog {
    Dialog::AppActions {
        profile_id: fixtures::ALICE_PROFILE_ID.to_string(),
        app_id: "254488297".to_string(),
    }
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
            Dialog::ProfilePin {
                profile_id: fixtures::PIN_PROFILE_ID.to_string(),
            },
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
            Dialog::ProfilePin {
                profile_id: fixtures::PIN_PROFILE_ID.to_string(),
            },
        )
    });
    rt.frame(1.0 / 60.0);

    for digit in ["1", "2", "3", "4"] {
        key(&mut rt, Key::Text(digit.to_string()));
    }
    assert_eq!(rt.state.dialogs.pin, vec![1, 2, 3, 4]);

    rt.update(|_, tx| tx.focus("dialog-pin-submit", true));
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
fn profile_pin_wrong_pin_keeps_the_dialog_open_with_feedback() {
    let mut rt = runtime(fixture_state());
    rt.update(|s, tx| {
        open(
            s,
            tx,
            Dialog::ProfilePin {
                profile_id: fixtures::PIN_PROFILE_ID.to_string(),
            },
        )
    });
    rt.frame(1.0 / 60.0);

    for _ in 0..4 {
        key(&mut rt, Key::Text("9".to_string()));
    }
    rt.update(|_, tx| tx.focus("dialog-pin-submit", true));
    rt.frame(1.0 / 60.0);
    key(&mut rt, Key::Text(" ".to_string()));

    assert!(matches!(
        rt.state.dialogs.open,
        Some(Dialog::ProfilePin { .. })
    ));
    assert_eq!(
        rt.state.dialogs.error.as_deref(),
        Some(crate::domain::app_actions::INCORRECT_PIN_MESSAGE)
    );
    assert!(rt.state.dialogs.pin.is_empty(), "the wrong PIN is cleared");
    assert_eq!(rt.state.screen, Screen::Profiles, "no navigation");
    let elements = rt.elements();
    assert!(
        elements.iter().any(|e| e.role == "alert"),
        "inline wrong-PIN feedback is an alert"
    );
    assert!(
        elements
            .iter()
            .any(|e| e.text.as_deref() == Some("Incorrect PIN. Try again.")),
        "wrong-PIN text is drawn"
    );
}

#[test]
fn start_on_an_app_calls_run_app_action() {
    // The domain action needs an API handle (it sets `pending_app_action` synchronously and runs
    // the request off the UI thread). Build a real headless app and install one after frame 0.
    let app = rune::App::new(rune::AppSpec::new(
        "dialogs-test",
        SIZE,
        fixture_state,
        host_view,
    ))
    // Exactly main.rs's hook: Enter/Space/gamepad A route through focus::activate_focused.
    .on_key_capture(crate::input::on_key_capture);
    let handle = app.handle();
    let mut rt = app.headless_runtime(SIZE, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(move |s, tx| {
        s.api = Some(crate::api::Api::start(handle.clone()));
        tx.instant();
    });
    rt.frame(0.0);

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
    let app = rune::App::new(rune::AppSpec::new(
        "dialogs-coop-test",
        SIZE,
        fixture_state,
        host_view,
    ));
    let handle = app.handle();
    let mut rt = app.headless_runtime(SIZE, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(move |s, tx| {
        s.api = Some(crate::api::Api::start(handle.clone()));
        tx.instant();
    });
    rt.frame(0.0);

    rt.update(|s, tx| open(s, tx, app_dialog()));
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);

    // Start Co-op -> "Protect lobby?" with No PIN focused.
    rt.update(|_, tx| tx.focus("dialog/app/coop", true));
    rt.frame(1.0 / 60.0);
    assert!(focused(&rt, "dialog/app/coop"));
    key(&mut rt, Key::Text(" ".to_string()));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.dialogs.step, DialogStep::ProtectCoop);
    assert!(
        focused(&rt, "dialog/protect/no"),
        "the question focuses No PIN"
    );

    // Add PIN -> keypad, then type 1234 and Create.
    rt.update(|_, tx| tx.focus("dialog/protect/add", true));
    rt.frame(1.0 / 60.0);
    key(&mut rt, Key::Text(" ".to_string()));
    assert_eq!(
        rt.state.dialogs.step,
        DialogStep::Pin(PinStep::Coop),
        "Add PIN opens the keypad"
    );
    for digit in ["1", "2", "3", "4"] {
        key(&mut rt, Key::Text(digit.to_string()));
    }
    rt.update(|_, tx| tx.focus("dialog-pin-submit", true));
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
        rt.state.dialogs.pin.is_empty(),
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

    rt.update(|s, tx| {
        open(
            s,
            tx,
            Dialog::LobbyActions {
                lobby_id: "bob-lobby".to_string(),
            },
        )
    });
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    rt.update(|_, tx| tx.focus("dialog/lobby/stop", true));
    rt.frame(1.0 / 60.0);
    assert!(focused(&rt, "dialog/lobby/stop"));
    key(&mut rt, Key::Text(" ".to_string()));
    assert_eq!(
        rt.state.dialogs.step,
        DialogStep::Pin(PinStep::Owner),
        "the owner's PIN is asked locally before stopping"
    );

    for _ in 0..4 {
        key(&mut rt, Key::Text("9".to_string()));
    }
    rt.update(|_, tx| tx.focus("dialog-pin-submit", true));
    rt.frame(1.0 / 60.0);
    key(&mut rt, Key::Text(" ".to_string()));
    assert!(
        rt.state.dialogs.open.is_some(),
        "wrong owner PIN stays open"
    );
    assert_eq!(
        rt.state.dialogs.error.as_deref(),
        Some(crate::domain::app_actions::INCORRECT_PIN_MESSAGE)
    );

    for digit in ["1", "2", "3", "4"] {
        key(&mut rt, Key::Text(digit.to_string()));
    }
    rt.update(|_, tx| tx.focus("dialog-pin-submit", true));
    rt.frame(1.0 / 60.0);
    key(&mut rt, Key::Text(" ".to_string()));
    assert!(
        rt.state.dialogs.open.is_none(),
        "right owner PIN stops and closes"
    );
}
