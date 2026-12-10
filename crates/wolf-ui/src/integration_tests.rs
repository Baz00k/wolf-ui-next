//! End-to-end tests across the real shell, screens, dialogs and input.
//!
//! Every test drives the production view (`screens::view`) through the window-wide key capture
//! hooks `main.rs` installs, the gamepad reader's path, or real pointer and touch events, so a
//! failure here is a failure a player would hit.

use std::time::Duration;

use rune::{AppSpec, Env, Key, KeyEvent, Mods, Runtime, TouchPhase};

use crate::dev::fixtures;
use crate::dialogs::{self, Dialog};
use crate::domain::Loadable;
use crate::input::{self, Action};
use crate::state::{Screen, State};

const SIZE: (f32, f32) = (1280.0, 720.0);
const ALICE: &str = fixtures::ALICE_PROFILE_ID;
const BOB: &str = fixtures::PIN_PROFILE_ID;

fn state() -> State {
    let mut s = State::default();
    fixtures::fill(&mut s);
    s.images.fixtures = true;
    s.domain.pulls = Default::default();
    s.screen = Screen::Profiles;
    s
}

/// The app exactly as `main` builds it (root view, poll hook, key capture hooks), on the fixture
/// profiles, at `size` in a window of `scale` device pixels per point.
fn runtime_scaled(size: (f32, f32), scale: f32) -> Runtime<State> {
    let app = crate::app(crate::spec(size, state));
    let mut rt = app.headless_runtime(size, Env::new(true, scale));
    settle(&mut rt);
    rt
}

fn runtime_at(size: (f32, f32)) -> Runtime<State> {
    runtime_scaled(size, 1.0)
}

fn runtime() -> Runtime<State> {
    runtime_at(SIZE)
}

/// A 1920×1080 window: five persona cards fit one row, so Right x3 from Alice lands on Stress
/// (the 4th card). At 1280 the grid wraps after three cards and the same keys instead test the
/// wrap.
const WIDE: (f32, f32) = (1920.0, 1080.0);

fn wide_runtime() -> Runtime<State> {
    runtime_at(WIDE)
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
}

fn key(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
}

/// Enter through the window capture hook.
fn enter(rt: &mut Runtime<State>) {
    key(rt, Key::Enter);
}

/// Space is Rune's own control-press key, also routed by the capture hook.
fn space(rt: &mut Runtime<State>) {
    key(rt, Key::Text(" ".to_owned()));
}

/// A gamepad A press as the reader thread delivers it: `input::dispatch(Confirm)`.
fn gamepad_a(rt: &mut Runtime<State>) {
    rt.update(|s, tx| {
        input::dispatch(s, tx, Action::Confirm);
    });
    settle(rt);
}

/// One dispatched action with no animation time after it. The gamepad reader and a background
/// `AppHandle::update` can both deliver presses before the next frame steps, and each must act; a
/// frame-time latch cannot tell them apart from the synthetic key a single activation sends.
fn action_now(rt: &mut Runtime<State>, action: Action) {
    rt.update(|s, tx| {
        input::dispatch(s, tx, action);
    });
    rt.frame(0.0);
}

fn back(rt: &mut Runtime<State>) {
    key(rt, Key::Escape);
}

fn focused(rt: &Runtime<State>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

fn app_card_keys(s: &State, profile_id: &str) -> Vec<String> {
    let data = s
        .domain
        .apps_ready(profile_id)
        .expect("fixture apps are loaded");
    crate::dev::fixtures::app_cards(data, profile_id, s.apps.filter)
        .iter()
        .map(|card| format!("apps/card/{}", card.id))
        .collect()
}

fn assert_pressed_once(rt: &Runtime<State>, dispatched: u64, activations: u64) {
    assert_eq!(
        rt.state.input.dispatched,
        dispatched + 1,
        "one physical Confirm reaches dispatch"
    );
    assert_eq!(
        rt.state.focus.activations,
        activations + 1,
        "one physical Confirm presses the focused control once"
    );
}

/// The production app with the `AppHandle` the gamepad reader thread posts to.
fn gamepad_runtime() -> (rune::AppHandle<State>, Runtime<State>) {
    let app = crate::app(crate::spec(WIDE, state));
    let handle = app.handle();
    let mut rt = app.headless_runtime(WIDE, Env::new(true, 1.0));
    settle(&mut rt);
    (handle, rt)
}

/// One physical press and release on the real reader path: gilrs' exact event sequence through
/// the reader's `PadState`, each action posted as the reader thread does. Every post is settled
/// before the next, so the next post meets the UI the last one left.
fn gamepad_press(
    handle: &rune::AppHandle<State>,
    rt: &mut Runtime<State>,
    pad: &mut input::PadState,
    button: gilrs::Button,
) {
    for event in input::gilrs_press(button) {
        if let Some(action) = pad.apply(event) {
            input::apply_gamepad(
                handle,
                input::GamepadEvent::Action(action, input::GamepadFamily::Xbox),
            );
            settle(rt);
        }
    }
}

fn center(rt: &Runtime<State>, key: &str) -> (f32, f32) {
    rt.find(key).unwrap_or_else(|| panic!("{key} is on screen"))
}

fn click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = center(rt, key);
    rt.pointer_move(x, y);
    settle(rt);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn tap(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = center(rt, key);
    rt.touch(1, TouchPhase::Started, x, y, 1.0);
    rt.touch(1, TouchPhase::Ended, x, y, 1.0);
    settle(rt);
}

/// The mouse's back side button.
fn pointer_back(rt: &mut Runtime<State>) {
    let (x, y) = (SIZE.0 / 2.0, SIZE.1 / 2.0);
    rt.button_down(x, y, rune::PointerButton::Back);
    rt.button_up(x, y, rune::PointerButton::Back);
    settle(rt);
}

#[derive(Clone, Copy, Debug)]
enum Device {
    Keyboard,
    Gamepad,
    Mouse,
    Touch,
}

/// One device walking [`every_input_device_walks_the_same_journey`].
struct Walk {
    device: Device,
    handle: rune::AppHandle<State>,
    rt: Runtime<State>,
    pad: input::PadState,
}

impl Walk {
    fn new(device: Device) -> Self {
        let (handle, rt) = gamepad_runtime();
        Self {
            device,
            handle,
            rt,
            pad: input::PadState::default(),
        }
    }

    /// Confirm `key`: Enter or gamepad A on the control it must already focus, or a click/tap.
    fn activate(&mut self, key: &str) {
        match self.device {
            Device::Keyboard => {
                self.expect_focus(key);
                enter(&mut self.rt);
            }
            Device::Gamepad => {
                self.expect_focus(key);
                gamepad_press(
                    &self.handle,
                    &mut self.rt,
                    &mut self.pad,
                    gilrs::Button::South,
                );
            }
            Device::Mouse => click(&mut self.rt, key),
            Device::Touch => tap(&mut self.rt, key),
        }
    }

    /// Back: Escape, gamepad B, the mouse's side button, or on touch the on-screen `touch_back`
    /// control (the footer hints take no input).
    fn back(&mut self, touch_back: &str) {
        match self.device {
            Device::Keyboard => back(&mut self.rt),
            Device::Gamepad => gamepad_press(
                &self.handle,
                &mut self.rt,
                &mut self.pad,
                gilrs::Button::East,
            ),
            Device::Mouse => pointer_back(&mut self.rt),
            Device::Touch => tap(&mut self.rt, touch_back),
        }
    }

    /// Rune's focused element and the product's focus agree on `key`.
    fn expect_focus(&self, key: &str) {
        assert_eq!(
            focused(&self.rt).as_deref(),
            Some(key),
            "{:?}: Rune focuses {key}",
            self.device
        );
        assert_eq!(
            self.rt.state.focus.current(),
            Some(key),
            "{:?}: the next arrow starts from {key}",
            self.device
        );
    }
}

/// Profiles → Alice's apps → the app dialog → back → back → Settings → back, on keyboard,
/// gamepad, mouse and touch: every step lands on the control it should, and the next arrow starts
/// from there.
#[test]
fn every_input_device_walks_the_same_journey() {
    let alice = format!("profiles/card/{ALICE}");
    let apps = Screen::ProfileApps {
        profile_id: ALICE.to_owned(),
    };
    for device in [
        Device::Keyboard,
        Device::Gamepad,
        Device::Mouse,
        Device::Touch,
    ] {
        let mut w = Walk::new(device);
        assert_eq!(w.rt.state.screen, Screen::Profiles, "{device:?}");
        w.expect_focus(&alice);

        // The library mounts and focuses its first card, whatever device entered it.
        w.activate(&alice);
        assert_eq!(w.rt.state.screen, apps, "{device:?}");
        let cards = app_card_keys(&w.rt.state, ALICE);
        w.expect_focus(&cards[0]);

        // One card right (a pointer goes straight for it), so every restore below has to find the
        // card the user actually used instead of the screen's first one.
        if matches!(device, Device::Keyboard | Device::Gamepad) {
            match device {
                Device::Keyboard => key(&mut w.rt, Key::Right),
                _ => gamepad_press(&w.handle, &mut w.rt, &mut w.pad, gilrs::Button::DPadRight),
            }
            w.expect_focus(&cards[1]);
        }
        let card = &cards[1];

        // The action menu focuses its first enabled action.
        w.activate(card);
        assert!(
            matches!(w.rt.state.dialogs.open, Some(Dialog::AppActions { .. })),
            "{device:?}: the app's action dialog opens"
        );
        w.expect_focus("dialog/app/start");

        // Closing the dialog hands focus back to the card that opened it.
        w.back("dialog/app/cancel");
        assert!(
            w.rt.state.dialogs.open.is_none(),
            "{device:?}: Back closes the dialog"
        );
        assert_eq!(w.rt.state.screen, apps, "{device:?}");
        w.expect_focus(card);

        // Back to Profiles restores the card the user came from.
        w.back("shell/back");
        assert_eq!(w.rt.state.screen, Screen::Profiles, "{device:?}");
        w.expect_focus(&alice);

        // Up reaches the header's Settings cog for the keyboard and gamepad; a pointer goes to it.
        if matches!(device, Device::Keyboard | Device::Gamepad) {
            match device {
                Device::Keyboard => key(&mut w.rt, Key::Up),
                _ => gamepad_press(&w.handle, &mut w.rt, &mut w.pad, gilrs::Button::DPadUp),
            }
            w.expect_focus("shell/settings");
        }
        w.activate("shell/settings");
        assert_eq!(w.rt.state.screen, Screen::Settings, "{device:?}");
        w.expect_focus("settings/device/controller");

        // Back from Settings lands on the cog that opened it.
        w.back("shell/back");
        assert_eq!(w.rt.state.screen, Screen::Profiles, "{device:?}");
        w.expect_focus("shell/settings");
    }
}

/// One gilrs press arrives as `ButtonPressed` and `ButtonChanged`, so a reader that acts on both
/// counts every button twice: A opening the app dialog would also press the dialog's first action.
#[test]
fn one_gamepad_press_opens_the_app_dialog_without_pressing_inside_it() {
    let (handle, mut rt) = gamepad_runtime();
    let mut pad = input::PadState::default();
    assert_eq!(focused(&rt).as_deref(), Some("profiles/card/alice"));

    let dispatched = rt.state.input.dispatched;
    gamepad_press(&handle, &mut rt, &mut pad, gilrs::Button::South);
    assert_eq!(
        rt.state.input.dispatched,
        dispatched + 1,
        "one press, one action"
    );
    assert_eq!(
        rt.state.screen,
        Screen::ProfileApps {
            profile_id: ALICE.to_string()
        }
    );
    let cards = app_card_keys(&rt.state, ALICE);
    assert_eq!(
        focused(&rt).as_deref(),
        Some(cards[0].as_str()),
        "A on Alice opens her apps and does not also press the first card"
    );
    assert!(rt.state.dialogs.open.is_none());

    let dispatched = rt.state.input.dispatched;
    gamepad_press(&handle, &mut rt, &mut pad, gilrs::Button::South);
    assert_eq!(
        rt.state.input.dispatched,
        dispatched + 1,
        "one press, one action"
    );
    assert!(
        matches!(rt.state.dialogs.open, Some(Dialog::AppActions { .. })),
        "A opens the app dialog and does not also press its first action"
    );
    assert_eq!(focused(&rt).as_deref(), Some("dialog/app/start"));
}

/// Bob's PIN gate: a wrong PIN closes the prompt with an error toast; the right one enters his
/// apps. Digits arrive as typed keys, not through the numpad.
#[test]
fn pin_dialog_accepts_keyboard_digits_and_reports_a_wrong_pin_as_a_toast() {
    let mut rt = runtime();
    key(&mut rt, Key::Right); // Bob
    assert_eq!(focused(&rt).as_deref(), Some("profiles/card/bob"));

    enter(&mut rt);
    assert_eq!(
        rt.state.dialogs.open,
        Some(Dialog::profile_pin(BOB.to_string()))
    );
    settle(&mut rt);
    assert_eq!(
        focused(&rt).as_deref(),
        Some("dialog-pin-1"),
        "the keypad's first digit takes focus"
    );

    for digit in ["9", "9", "9", "9"] {
        key(&mut rt, Key::Text(digit.to_owned()));
        assert!(
            rt.state.dialogs.open.is_some(),
            "typing digits keeps the PIN dialog open"
        );
    }
    assert_eq!(
        rt.state.dialogs.pin(),
        vec![9, 9, 9, 9],
        "digits are recorded"
    );

    rt.update(|_, tx| tx.focus("dialog-pin-submit", true));
    settle(&mut rt);
    enter(&mut rt);

    assert!(
        rt.state.dialogs.open.is_none(),
        "a wrong PIN closes the prompt"
    );
    assert_eq!(
        rt.state.screen,
        Screen::Profiles,
        "no navigation on failure"
    );
    assert_eq!(
        focused(&rt).as_deref(),
        Some("profiles/card/bob"),
        "focus is back on the profile card"
    );
    assert!(
        rt.state.toasts.messages().iter().any(|toast| {
            toast.kind == crate::ui::toast::ToastKind::Error
                && toast.title == crate::domain::app_actions::INCORRECT_PIN_MESSAGE
        }),
        "the wrong-PIN message is an error toast"
    );

    // Reopen and enter the right PIN.
    enter(&mut rt);
    settle(&mut rt);
    assert!(matches!(
        rt.state.dialogs.open,
        Some(Dialog::ProfilePin { .. })
    ));
    for digit in ["1", "2", "3", "4"] {
        key(&mut rt, Key::Text(digit.to_owned()));
    }
    rt.update(|_, tx| tx.focus("dialog-pin-submit", true));
    settle(&mut rt);
    enter(&mut rt);

    assert!(rt.state.dialogs.open.is_none(), "the right PIN closes it");
    assert_eq!(
        rt.state.screen,
        Screen::ProfileApps {
            profile_id: BOB.to_string()
        }
    );
    assert_eq!(
        focused(&rt).as_deref(),
        app_card_keys(&rt.state, BOB).first().map(String::as_str),
        "entering Bob's apps focuses its first card"
    );
}

/// A finger tap on the persona card, an app card, a dialog action and the header Back reaches the
/// same places a click does.
#[test]
fn touch_taps_a_profile_a_card_a_dialog_action_and_the_header_back() {
    let mut rt = runtime();
    tap(&mut rt, "profiles/card/alice");
    assert_eq!(
        rt.state.screen,
        Screen::ProfileApps {
            profile_id: ALICE.to_string()
        },
        "tapping Alice opens her apps"
    );

    tap(&mut rt, "apps/card/254488297");
    assert_eq!(
        rt.state.dialogs.open,
        Some(Dialog::app_actions(
            ALICE.to_string(),
            "254488297".to_string()
        )),
        "tapping Steam opens its action dialog"
    );

    tap(&mut rt, "dialog/app/update");
    assert!(
        rt.state.dialogs.open.is_none(),
        "tapping Check for Update starts the pull and closes the menu"
    );
    assert!(matches!(rt.state.screen, Screen::ProfileApps { .. }));

    tap(&mut rt, "shell/back");
    assert_eq!(
        rt.state.screen,
        Screen::Profiles,
        "the header Back button is the touch back path (the footer hints are informational)"
    );
    assert_eq!(focused(&rt).as_deref(), Some("profiles/card/alice"));
}

/// Enter, Space and gamepad A each press exactly one control on every real surface.
#[test]
fn confirm_presses_once_on_every_screen_and_in_dialogs() {
    enum Step {
        Profiles,
        Apps,
        Settings,
        ImageUpdates,
        AppDialog,
        SessionDialog,
    }
    let steps = [
        Step::Profiles,
        Step::Apps,
        Step::Settings,
        Step::ImageUpdates,
        Step::AppDialog,
        Step::SessionDialog,
    ];
    for step in steps {
        for device in ["enter", "space", "gamepad"] {
            let mut rt = runtime();
            // Land on the surface under test.
            match step {
                Step::Profiles => {
                    assert_eq!(focused(&rt).as_deref(), Some("profiles/card/alice"));
                }
                Step::Apps => {
                    enter(&mut rt);
                    assert!(matches!(rt.state.screen, Screen::ProfileApps { .. }));
                }
                Step::Settings => {
                    rt.update(|s, tx| {
                        crate::screens::navigate(s, tx, Screen::Settings);
                    });
                    settle(&mut rt);
                    assert_eq!(focused(&rt).as_deref(), Some("settings/device/controller"));
                }
                Step::ImageUpdates => {
                    rt.update(|s, tx| {
                        crate::screens::navigate(s, tx, Screen::Settings);
                    });
                    settle(&mut rt);
                    rt.update(|s, tx| {
                        crate::focus::focus_key(s, tx, crate::screens::image_updates::UPDATE_KEY);
                    });
                    settle(&mut rt);
                    assert_eq!(focused(&rt).as_deref(), Some("settings/updates/update"));
                }
                Step::AppDialog => {
                    enter(&mut rt);
                    enter(&mut rt);
                    settle(&mut rt);
                    assert_eq!(focused(&rt).as_deref(), Some("dialog/app/start"));
                    rt.update(|_, tx| tx.focus("dialog/app/coop", true));
                    settle(&mut rt);
                    assert_eq!(focused(&rt).as_deref(), Some("dialog/app/coop"));
                }
                Step::SessionDialog => {
                    // No API in tests: make the confirm take the local "session id missing"
                    // path, which pushes exactly one toast per press.
                    rt.update(|s, _| s.domain.session_id = Err("test".to_owned()));
                    rt.update(|s, tx| crate::focus::focus_key(s, tx, "shell/session"));
                    settle(&mut rt);
                    enter(&mut rt);
                    settle(&mut rt);
                    // The dialog starts on Cancel; this step is about the destructive action.
                    rt.update(|s, tx| {
                        crate::focus::focus_key(s, tx, crate::dialogs::end_session::CONFIRM_KEY);
                    });
                    settle(&mut rt);
                    assert_eq!(
                        focused(&rt).as_deref(),
                        Some(crate::dialogs::end_session::CONFIRM_KEY),
                        "the session dialog takes focus"
                    );
                    // Exercise the destructive press from its focused state.
                    rt.update(|_, tx| tx.focus("shell/session/confirm", true));
                    settle(&mut rt);
                    assert_eq!(focused(&rt).as_deref(), Some("shell/session/confirm"));
                }
            }

            let dispatched = rt.state.input.dispatched;
            let activations = rt.state.focus.activations;
            match device {
                "enter" => enter(&mut rt),
                "space" => space(&mut rt),
                _ => gamepad_a(&mut rt),
            }
            assert_pressed_once(&rt, dispatched, activations);

            // The focused control's effect happened once.
            match step {
                Step::Profiles => assert!(matches!(
                    rt.state.screen,
                    Screen::ProfileApps { ref profile_id } if profile_id == ALICE
                )),
                Step::Apps => assert!(
                    matches!(rt.state.dialogs.open, Some(Dialog::AppActions { .. })),
                    "{device} on apps opens the app dialog"
                ),
                Step::Settings => assert_eq!(
                    rt.state.dialogs.open,
                    Some(Dialog::DeviceSetting {
                        setting: crate::domain::device::DeviceSetting::Controller
                    }),
                    "{device} on Controller type opens its picker"
                ),
                Step::ImageUpdates => {
                    assert!(
                        !rt.state.domain.wolf_ui_image.data.is_loading(),
                        "no API in tests: the update press returns without a request"
                    );
                    assert_eq!(
                        focused(&rt).as_deref(),
                        Some("settings/updates/update"),
                        "the update row keeps focus"
                    );
                }
                Step::AppDialog => assert!(
                    rt.state.dialogs.app_step() == Some(&dialogs::AppStep::ProtectCoop),
                    "{device} on Start Co-op asks the protect question"
                ),
                Step::SessionDialog => {
                    assert_eq!(
                        rt.state.toasts.messages().len(),
                        1,
                        "{device} on End session ran stop_current_session exactly once"
                    );
                }
            }
        }
    }
}

/// Dialogs over the real screens: app actions over apps, lobby and PIN over profiles. Focus goes
/// in on open and back to the opener on Escape, and the screen underneath never changes.
#[test]
fn dialogs_over_real_screens_trap_and_restore_focus() {
    // App actions over the apps grid.
    let mut rt = runtime();
    enter(&mut rt);
    let cards = app_card_keys(&rt.state, ALICE);
    let first = cards[0].clone();
    enter(&mut rt);
    assert!(matches!(
        rt.state.dialogs.open,
        Some(Dialog::AppActions { .. })
    ));
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("dialog/app/start"));
    back(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some(first.as_str()));

    // Lobby actions over the profiles screen.
    let mut rt = runtime();
    rt.update(|s, tx| crate::focus::focus_key(s, tx, "profiles/lobby/fixture-lobby-coop"));
    settle(&mut rt);
    enter(&mut rt);
    assert!(matches!(
        rt.state.dialogs.open,
        Some(Dialog::LobbyActions { .. })
    ));
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("dialog/lobby/join"));
    back(&mut rt);
    assert_eq!(
        focused(&rt).as_deref(),
        Some("profiles/lobby/fixture-lobby-coop")
    );
    assert_eq!(rt.state.screen, Screen::Profiles);

    // Profile PIN over the profiles screen.
    let mut rt = runtime();
    key(&mut rt, Key::Right);
    enter(&mut rt);
    assert!(matches!(
        rt.state.dialogs.open,
        Some(Dialog::ProfilePin { .. })
    ));
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("dialog-pin-1"));
    back(&mut rt);
    assert!(rt.state.dialogs.open.is_none());
    assert_eq!(focused(&rt).as_deref(), Some("profiles/card/bob"));
    assert_eq!(rt.state.screen, Screen::Profiles);
}

/// The shell's End session dialog starts on Cancel and restores the opener.
#[test]
fn session_dialog_focuses_cancel_and_returns_to_its_opener() {
    let mut rt = runtime();
    rt.update(|s, tx| crate::focus::focus_key(s, tx, "shell/session"));
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("shell/session"));

    enter(&mut rt);
    assert!(matches!(
        rt.state.dialogs.open,
        Some(Dialog::EndSession { .. })
    ));
    settle(&mut rt);
    assert_eq!(
        focused(&rt).as_deref(),
        Some(crate::dialogs::end_session::CANCEL_KEY)
    );

    back(&mut rt);
    assert!(!matches!(
        rt.state.dialogs.open,
        Some(Dialog::EndSession { .. })
    ));
    assert_eq!(
        focused(&rt).as_deref(),
        Some("shell/session"),
        "Escape gives focus back to the End session control"
    );
}

/// End session with no session to end (`WOLF_SESSION_ID` unset): the confirmation stays open with
/// its inline failure and Retry, and one error toast reports it.
#[test]
fn ending_a_session_that_cannot_be_ended_reports_it_in_place() {
    use crate::dialogs::end_session::{CANCEL_KEY, CONFIRM_KEY};

    let mut rt = runtime();
    rt.update(|s, tx| {
        s.domain.session_id = Err("WOLF_SESSION_ID is not set.".to_owned());
        crate::focus::focus_key(s, tx, "shell/session");
    });
    settle(&mut rt);

    enter(&mut rt);
    assert_eq!(
        rt.state.dialogs.open,
        Some(Dialog::EndSession { failed: false })
    );
    assert_eq!(focused(&rt).as_deref(), Some(CANCEL_KEY));

    key(&mut rt, Key::Right);
    assert_eq!(focused(&rt).as_deref(), Some(CONFIRM_KEY));
    enter(&mut rt);
    assert_eq!(
        rt.state.dialogs.open,
        Some(Dialog::EndSession { failed: true }),
        "the confirmation stays open and turns into Retry"
    );
    assert!(!rt.state.domain.stopping_session);
    assert_eq!(
        rt.state.toasts.messages().len(),
        1,
        "one error toast reports the failure"
    );
}

/// A game action that settles (success or error) dismisses its dialog.
#[test]
fn app_action_completion_closes_the_dialog_and_restores_focus() {
    let mut rt = runtime();
    enter(&mut rt); // into apps
    let first = app_card_keys(&rt.state, ALICE)[0].clone();
    enter(&mut rt); // app dialog
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("dialog/app/start"));

    rt.update(|s, tx| {
        dialogs::app_action_complete(s, tx, ALICE, first.trim_start_matches("apps/card/"));
    });
    settle(&mut rt);
    assert!(
        rt.state.dialogs.open.is_none(),
        "completion closes the app dialog"
    );
    assert_eq!(
        focused(&rt).as_deref(),
        Some(first.as_str()),
        "the card that opened the dialog gets focus back"
    );
}

/// A settled Profiles screen costs nothing. A settled apps screen keeps its 15 s refresh timer
/// armed, but draws nothing until the timer is due; leaving apps cancels it.
#[test]
fn profiles_and_apps_are_idle_after_settling() {
    let mut rt = runtime();
    for _ in 0..120 {
        rt.frame(1.0 / 60.0);
    }
    assert!(
        rt.wake_deadline().is_none(),
        "a settled profiles screen must not schedule a wake"
    );
    for i in 0..120 {
        assert!(
            !rt.frame(1.0 / 60.0),
            "profiles frame {i}: an idle screen draws nothing"
        );
    }

    enter(&mut rt); // apps
    assert!(matches!(rt.state.screen, Screen::ProfileApps { .. }));
    for _ in 0..120 {
        rt.frame(1.0 / 60.0);
    }
    assert!(
        rt.state.apps.poll_due.is_some(),
        "the apps screen arms its periodic refresh"
    );
    assert!(
        rt.wake_deadline().is_some(),
        "and keeps exactly that one timer wake armed"
    );
    for i in 0..120 {
        assert!(
            !rt.frame(1.0 / 60.0),
            "apps frame {i}: nothing redraws before the refresh is due"
        );
    }

    back(&mut rt);
    assert_eq!(rt.state.screen, Screen::Profiles);
    assert!(
        rt.wake_deadline().is_none(),
        "leaving the apps screen cancels its refresh timer"
    );
}

/// The card view models are built once per domain revision, not per focus move.
#[test]
fn focus_moves_do_not_rebuild_the_app_card_models() {
    let mut rt = runtime();
    rt.update(|s, tx| {
        crate::screens::navigate(
            s,
            tx,
            Screen::ProfileApps {
                profile_id: ALICE.to_string(),
            },
        );
    });
    settle(&mut rt);
    let first = app_card_keys(&rt.state, ALICE)[0].clone();
    let ptr_before = crate::screens::apps::cached_cards_ptr(&rt.state, ALICE)
        .expect("cards are cached after the first view");

    rt.update(|s, tx| crate::focus::focus_key(s, tx, first));
    settle(&mut rt);
    let ptr_after =
        crate::screens::apps::cached_cards_ptr(&rt.state, ALICE).expect("cards are cached");
    assert_eq!(
        ptr_before, ptr_after,
        "moving focus reuses the cached card list instead of cloning the apps"
    );
}

/// The keypad must register every press the input thread delivers: presses can arrive with no
/// rendered frame between them, and each is still a press, not a repeat to swallow.
#[test]
fn the_pin_keypad_registers_every_press_between_frames() {
    for (moves, digits) in [
        (
            vec![Action::Confirm, Action::Right, Action::Confirm],
            vec![1, 2],
        ),
        (vec![Action::Confirm, Action::Confirm], vec![1, 1]),
    ] {
        let mut rt = runtime();
        key(&mut rt, Key::Right); // Bob
        enter(&mut rt);
        settle(&mut rt);
        assert_eq!(focused(&rt).as_deref(), Some("dialog-pin-1"));

        for action in moves {
            action_now(&mut rt, action);
        }
        assert_eq!(
            rt.state.dialogs.pin(),
            digits,
            "every delivered press enters a digit"
        );
    }
}

/// Close the PIN dialog, walk back to Alice and confirm. Escape restores focus on Bob, Left moves
/// to Alice, and Enter opens her apps. All three actions arrive in one update (they are queued
/// gamepad events), so Enter must follow the product's focus (Alice), not Rune's focus, which is
/// still the dialog control the Escape is unmounting.
#[test]
fn escape_then_left_then_enter_opens_alices_apps() {
    let mut rt = runtime();
    action_now(&mut rt, Action::Right); // Bob
    action_now(&mut rt, Action::Confirm);
    assert!(matches!(
        rt.state.dialogs.open,
        Some(Dialog::ProfilePin { .. })
    ));

    // Escape, Left and Enter, each delivered and committed before the next one, but with no
    // animation time between them: a gamepad burst looks like this. The Enter must not be eaten by
    // the earlier activation, and it must follow the focus Left moved to (Alice), not the dialog
    // control that Escape unmounted.
    action_now(&mut rt, Action::Back);
    assert!(
        rt.state.dialogs.open.is_none(),
        "Escape closes the PIN dialog"
    );

    action_now(&mut rt, Action::Left);
    assert_eq!(focused(&rt).as_deref(), Some("profiles/card/alice"));

    action_now(&mut rt, Action::Confirm);
    assert_eq!(
        rt.state.screen,
        Screen::ProfileApps {
            profile_id: ALICE.to_string()
        },
        "Enter on Alice opens her apps"
    );
}

/// Start Co-op replaces the action list with "Protect lobby?". The very next Confirm must press
/// the focused "No PIN" button; a step that changes focus cannot eat a press.
#[test]
fn the_first_press_after_the_protect_lobby_step_is_not_dropped() {
    let mut rt = runtime();
    enter(&mut rt); // profiles -> apps
    enter(&mut rt); // apps -> app dialog
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("dialog/app/start"));
    rt.update(|s, tx| crate::focus::focus_key(s, tx, "dialog/app/coop"));
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("dialog/app/coop"));

    // Start Co-op, then the next Confirm with no rendered frame in between: the step change must
    // not eat that press.
    action_now(&mut rt, Action::Confirm);
    assert_eq!(
        rt.state.dialogs.app_step(),
        Some(&dialogs::AppStep::ProtectCoop),
        "Start Co-op asks the protect question"
    );
    assert_eq!(focused(&rt).as_deref(), Some("dialog/protect/no"));

    action_now(&mut rt, Action::Confirm);
    assert_eq!(
        rt.state.dialogs.app_step(),
        Some(&dialogs::AppStep::Actions),
        "the first press after the step change runs No PIN instead of being dropped"
    );
}

/// Back from a profile's apps returns focus to the card that opened it, whichever profile it was:
/// focus is product state, and the card the user left is where the next arrow press must continue
/// from (not the header chrome).
#[test]
fn back_from_apps_restores_focus_to_the_profile_you_came_from() {
    let stress = fixtures::STRESS_PROFILE_ID;
    for (rights, profile_id) in [(0usize, ALICE), (3, stress)] {
        let mut rt = wide_runtime();
        let card = format!("profiles/card/{profile_id}");
        for _ in 0..rights {
            action_now(&mut rt, Action::Right);
        }
        assert_eq!(
            focused(&rt).as_deref(),
            Some(card.as_str()),
            "{card} is reachable"
        );

        // {card}'s card press and the Escape back arrive as gamepad actions: each is one
        // `AppHandle::update` with no animation time in between, the input thread's real shape.
        action_now(&mut rt, Action::Confirm);
        assert_eq!(
            rt.state.screen,
            Screen::ProfileApps {
                profile_id: profile_id.to_string()
            },
            "Enter on {card} opens its apps"
        );

        action_now(&mut rt, Action::Back);
        assert_eq!(
            rt.state.screen,
            Screen::Profiles,
            "Back returns to the grid"
        );
        assert_eq!(
            focused(&rt).as_deref(),
            Some(card.as_str()),
            "Back restores focus to {card}, the card the user came from"
        );
        assert_eq!(
            rt.state.focus.current(),
            Some(card.as_str()),
            "the product focus and the drawn ring rest on the same card"
        );
    }
}

/// Rune resolves a focus ask when the change that asked commits, not on the animation clock. An
/// ask for a control that was never built must not strand the next arrow on it: with a still
/// clock the ask stays "pending", so arrows have to start from the control Rune still focuses.
#[test]
fn an_ask_that_cannot_land_does_not_strand_the_next_arrow() {
    let mut rt = runtime();
    assert_eq!(focused(&rt).as_deref(), Some("profiles/card/alice"));

    rt.update(|s, tx| crate::focus::request(s, tx, "dialog/never-built"));
    rt.frame(0.0);
    rt.update(|s, tx| {
        input::dispatch(s, tx, Action::Right);
    });
    rt.frame(0.0);
    settle(&mut rt);

    assert_eq!(
        focused(&rt).as_deref(),
        Some("profiles/card/bob"),
        "Right moves on from the card Rune still focuses"
    );
}

/// No visible dead frame: the restored card holds the drawn focus ring from the first frame after
/// Back, with nothing focused in between. A frame with no ring (or a stray header ring) is a
/// product bug.
#[test]
fn the_restored_card_draws_the_focus_ring_in_the_first_frame_after_back() {
    let mut rt = wide_runtime();
    for _ in 0..3 {
        key(&mut rt, Key::Right);
    }
    enter(&mut rt);
    assert_eq!(
        rt.state.screen,
        Screen::ProfileApps {
            profile_id: fixtures::STRESS_PROFILE_ID.to_string()
        }
    );

    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    for frame in 0..3 {
        let ring = rt
            .elements()
            .into_iter()
            .find(|e| e.focus_visible)
            .unwrap_or_else(|| panic!("frame {frame}: nothing draws a focus ring"));
        assert_eq!(
            ring.key.as_deref(),
            Some("profiles/card/stress"),
            "frame {frame}: the restored card owns the ring"
        );
        assert_eq!(
            rt.state.focus.current(),
            Some("profiles/card/stress"),
            "frame {frame}: the product focus agrees"
        );
        rt.frame(1.0 / 60.0);
    }
}

// --- Late image decodes (avatars and covers) ---

/// The app wired exactly like `main`: image decodes commit the view through
/// `ImagesState::wake_on_load` (`state::initial_state`), not fixtures. Every icon therefore draws
/// a placeholder first and the decoded pixels a later commit, as on a fresh launch against Wolf.
/// The 1600×900 window: `auto-fit` fits three tracks here, and these tests only care about the
/// image commits and focus restoration, not the persona columns.
const REPRO: (f32, f32) = (1600.0, 900.0);

/// The 1920 window where four 22 rem persona tracks fit one row, so four profiles fill row 1 and
/// "Alice's lobby" wraps beneath Alice on row 2.
const LOBBY_REPRO: (f32, f32) = (1920.0, 1080.0);

fn decoding_runtime_at(size: (f32, f32)) -> Runtime<State> {
    let app = crate::app(AppSpec {
        setup: Some(crate::images::setup),
        ..crate::spec(size, State::default)
    });
    let handle = app.handle();
    let mut rt = app
        .init(move || crate::state::initial_state(handle))
        .headless_runtime(size, Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn decoding_runtime() -> Runtime<State> {
    decoding_runtime_at(REPRO)
}

fn alice_avatar_path() -> String {
    fixtures::profiles()
        .profiles
        .into_iter()
        .find(|profile| profile.id == ALICE)
        .map(|profile| profile.icon_png_path)
        .expect("Alice's avatar path")
        .trim()
        .to_owned()
}

fn fixture_bytes(name: &str) -> Vec<u8> {
    std::fs::read(crate::dev::fixtures::image_dir().join(name)).expect("fixture image")
}

/// Wait for `expected` decodes to become drawable. The decode runs on Rune's worker threads; the
/// test thread only reads the cache, and the completion update stays queued until a frame.
fn wait_ready(rt: &mut Runtime<State>, expected: usize) -> bool {
    for _ in 0..1000 {
        if crate::images::stats(&rt.state).ready >= expected {
            return true;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    false
}

/// Let the app apply the queued decode-completion updates (a headless frame drains them), as the
/// real event loop does, until no new completion arrives for a few frames. Returns how many
/// completions reached the app.
fn apply_decodes(rt: &mut Runtime<State>) -> usize {
    let mut completed = crate::images::stats(&rt.state).completed;
    let mut idle = 0;
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(2));
        rt.frame(1.0 / 60.0);
        let now = crate::images::stats(&rt.state).completed;
        idle = if now == completed { idle + 1 } else { 0 };
        completed = now;
        if idle >= 10 {
            break;
        }
    }
    completed
}

/// The fetch lands, bytes are in the decoder, and the decode finishes later: the real ordering
/// for an avatar or a cover on a fresh launch.
fn land_decode(rt: &mut Runtime<State>, path: &str, bytes: Vec<u8>, expected_ready: usize) {
    rt.update(|s, tx| {
        crate::images::finish_fetch_for_test(s, path, 267.0, Ok(bytes));
        tx.instant();
    });
    rt.frame(1.0 / 60.0);
    assert!(
        wait_ready(rt, expected_ready),
        "{path} did not decode (stats: {:?})",
        crate::images::stats(&rt.state)
    );
    apply_decodes(rt);
}

/// The real first launch: profiles and their avatar land, the decode finishes after the grid has
/// settled, and only then does the user press Down. The late commit must not move focus or drop the
/// layout snapshot.
#[test]
fn a_late_avatar_decode_keeps_focus_and_the_next_down_still_moves() {
    let mut rt = decoding_runtime_at(LOBBY_REPRO);

    // The profiles fetch lands after the skeleton's first layout.
    rt.update(|s, tx| {
        fixtures::fill_profiles(s);
        s.domain.permissions = crate::permissions::Permissions::all();
        tx.instant();
    });
    settle(&mut rt);
    assert_eq!(
        focused(&rt).as_deref(),
        Some("profiles/card/alice"),
        "the first profile takes focus when the list arrives"
    );

    // Alice's avatar bytes arrive, then her decode completes after the screen settled.
    land_decode(
        &mut rt,
        &alice_avatar_path(),
        fixture_bytes("test_ball_icon.png"),
        1,
    );
    settle(&mut rt);

    assert_eq!(
        focused(&rt).as_deref(),
        Some("profiles/card/alice"),
        "the avatar decode commit must not move focus off the card"
    );
    assert_eq!(
        rt.state.focus.current(),
        Some("profiles/card/alice"),
        "the product focus agrees after the late commit"
    );

    // Down must still move from Alice to the "Alice's lobby" card on the second row.
    key(&mut rt, Key::Down);
    assert_eq!(
        focused(&rt).as_deref(),
        Some("profiles/lobby/fixture-lobby-coop"),
        "Down after the avatar decode reaches Alice's lobby"
    );
}

/// The real launch ordering, with the race late image-decode commits create: Enter opens Alice's
/// library and the local Wolf request lands a frame later, while the new screen's first layout is
/// still the loading skeleton. The library's `focus_when_shown` for its first card must survive
/// that screen-change fallback (which only sees the header's Back button). Then the covers decode,
/// and the next Enter must open the card's dialog instead of pressing Back.
#[test]
fn a_library_landing_before_the_first_layout_keeps_the_first_card_focused() {
    let mut rt = decoding_runtime();
    rt.update(|s, tx| {
        fixtures::fill_profiles(s);
        s.domain.permissions = crate::permissions::Permissions::all();
        tx.instant();
    });
    settle(&mut rt);
    // The profile avatar decodes while the user is still on the grid.
    land_decode(
        &mut rt,
        &alice_avatar_path(),
        fixture_bytes("test_ball_icon.png"),
        1,
    );
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("profiles/card/alice"));

    // Enter opens the library. One frame later it is still the loading skeleton: the new
    // content wrapper has laid out, so the screen-change fallback is queued against header chrome.
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.screen,
        Screen::ProfileApps {
            profile_id: ALICE.to_string()
        }
    );

    // The apps request lands exactly like `load_apps`'s apply: the ready grid mounts in this
    // change, and `focus_after_load` asks Rune for the first card with `focus_when_shown`.
    let data = fixtures::apps_data(ALICE);
    rt.update(|s, tx| {
        if crate::domain::apps::store_apps_result(s, ALICE, Ok(data)) {
            crate::screens::apps::focus_after_load(s, tx, ALICE);
            tx.instant();
        }
    });
    settle(&mut rt);

    let cards = app_card_keys(&rt.state, ALICE);
    assert_eq!(
        focused(&rt).as_deref(),
        Some(cards[0].as_str()),
        "the first app card takes focus when the library lands, not the loading screen's Back button"
    );
    assert_eq!(
        rt.state.focus.current(),
        Some(cards[0].as_str()),
        "the product focus agrees with the drawn ring"
    );
    assert_eq!(
        rt.state.focus.confirm_of(&cards[0]),
        Some("Actions"),
        "the snapshot caught up with the loaded grid: the footer can name the focused card"
    );

    // Steam's cover fetches and decodes after that, on the settled apps screen. (Broken Pull
    // shares the avatar's ball icon, already decoded above, so one late decode is the whole
    // remaining async work here.)
    land_decode(&mut rt, "icons/blue.png", fixture_bytes("blue.png"), 2);
    settle(&mut rt);

    assert_eq!(
        focused(&rt).as_deref(),
        Some(cards[0].as_str()),
        "a late cover decode must not move focus to the header Back button"
    );

    // And the next Enter presses the first card, not Back.
    enter(&mut rt);
    assert!(
        matches!(
            rt.state.dialogs.open,
            Some(Dialog::AppActions { ref app_id, .. }) if app_id == cards[0].trim_start_matches("apps/card/")
        ),
        "the second Enter opens the first card's actions dialog, not Back (open: {:?})",
        rt.state.dialogs.open
    );
}

/// Live Wolf: the profiles list lands first and the lobby list a moment later, after the grid has
/// laid out and taken focus. The lobby row grows the card grid but not the screen root (its
/// wrapper has a min-height), so the focus snapshot must still learn the new card: Down from Alice
/// reaches "Alice's lobby".
#[test]
fn a_lobby_landing_after_the_grid_settled_is_reachable_with_down() {
    let mut rt = decoding_runtime_at(LOBBY_REPRO);
    rt.update(|s, tx| {
        fixtures::fill_profiles(s);
        s.domain.lobbies.clear();
        tx.instant();
    });
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("profiles/card/alice"));

    rt.update(|s, tx| {
        s.domain.lobbies = crate::domain::profiles::multi_user_lobbies(fixtures::lobbies());
        tx.instant();
    });
    settle(&mut rt);

    key(&mut rt, Key::Down);
    assert_eq!(
        focused(&rt).as_deref(),
        Some("profiles/lobby/fixture-lobby-coop"),
        "Down reaches a lobby card that arrived after the grid settled"
    );
}

// --- Pointer: hover is focus. ---

fn hover(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is on screen"));
    rt.pointer_move(x, y);
    settle(rt);
}

fn element(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is on screen"))
}

/// Whether `key` paints any focus look: Rune's ring (`focus_visible`) or its focus fill/border,
/// which `ElementInfo::hover` reports as 1 while they show.
fn paints_focus(rt: &Runtime<State>, key: &str) -> bool {
    let e = element(rt, key);
    e.focus_visible || e.hover > 0.0
}

/// A library whose cards take exactly the loading skeleton's rect (eight placeholders, eight
/// cards, two rows at four columns) never re-reports its layout, so the focus snapshot would keep
/// the skeleton's header-only targets and hovering a card would do nothing until an arrow press.
#[test]
fn hovering_a_card_works_right_after_the_library_replaces_its_skeleton() {
    let mut rt = runtime_at(WIDE);
    let profile = fixtures::STRESS_PROFILE_ID;
    rt.update(|s, tx| {
        s.domain
            .profile_apps
            .insert(profile.to_owned(), Loadable::Loading.into());
        crate::screens::navigate(
            s,
            tx,
            Screen::ProfileApps {
                profile_id: profile.to_owned(),
            },
        );
    });
    settle(&mut rt);

    let mut data = fixtures::apps_data(profile);
    data.apps.truncate(8);
    rt.update(|s, tx| {
        if crate::domain::apps::store_apps_result(s, profile, Ok(data)) {
            crate::screens::apps::focus_after_load(s, tx, profile);
        }
    });
    settle(&mut rt);
    let cards = app_card_keys(&rt.state, profile);
    assert_eq!(focused(&rt).as_deref(), Some(cards[0].as_str()));

    hover(&mut rt, &cards[5]);
    assert_eq!(
        focused(&rt).as_deref(),
        Some(cards[5].as_str()),
        "the card under the mouse takes focus without a key press first"
    );
    assert!(paints_focus(&rt, &cards[5]));
}

/// After a press on the background (which blurs Rune's focus), hovering the control the product
/// still remembers as focused must focus it again, not no-op, so the header Back button shows its
/// focus look.
#[test]
fn hovering_back_again_after_a_background_click_focuses_it() {
    let mut rt = runtime_at(SIZE);
    enter(&mut rt);
    hover(&mut rt, "shell/back");
    assert_eq!(focused(&rt).as_deref(), Some("shell/back"));

    // A click on the empty header between the title and the filter.
    rt.pointer_move(700.0, 70.0);
    rt.pointer_down(700.0, 70.0);
    rt.pointer_up(700.0, 70.0);
    settle(&mut rt);
    assert_eq!(focused(&rt), None, "a background press blurs");

    hover(&mut rt, "shell/back");
    assert_eq!(focused(&rt).as_deref(), Some("shell/back"));
    assert!(
        paints_focus(&rt, "shell/back"),
        "Back shows focus under the mouse"
    );
}

/// Hovering a control inside a dialog focuses it too: the modal layer owns the pointer, so the
/// root never heard those moves.
#[test]
fn hovering_a_dialog_row_focuses_it() {
    let mut rt = runtime_at(SIZE);
    enter(&mut rt);
    enter(&mut rt);
    assert!(rt.state.dialogs.open.is_some(), "the app dialog is open");
    let start = focused(&rt).expect("a dialog row is focused");
    let other = rt
        .elements()
        .into_iter()
        .filter(|e| e.focusable && !e.inert)
        .filter_map(|e| e.key)
        .find(|key| key.starts_with("dialog/app/") && *key != start)
        .expect("a second action row");

    hover(&mut rt, &other);
    assert_eq!(focused(&rt).as_deref(), Some(other.as_str()));
}

/// Pressing End session disables both buttons while the request runs. Rune moves focus off the
/// disabled control onto the modal panel, which is focus-visible, so a descendant that inherits
/// the panel's focus style would paint both buttons as focused.
#[test]
fn a_pending_end_session_paints_no_focus_on_its_disabled_buttons() {
    use crate::dialogs::end_session::{CANCEL_KEY, CONFIRM_KEY};
    let mut rt = runtime_at(SIZE);
    enter(&mut rt);
    rt.update(|s, tx| {
        s.focus.seed("shell/session");
        crate::dialogs::open(s, tx, Dialog::EndSession { failed: false });
    });
    settle(&mut rt);
    key(&mut rt, Key::Right);
    assert_eq!(focused(&rt).as_deref(), Some(CONFIRM_KEY));

    // What `stop_current_session` does while the request is in flight.
    rt.update(|s, _| s.domain.stopping_session = true);
    settle(&mut rt);
    for key in [CANCEL_KEY, CONFIRM_KEY] {
        let e = element(&rt, key);
        assert!(!e.focusable, "{key} is disabled while pending");
        assert!(!paints_focus(&rt, key), "{key} must not look focused");
        assert_eq!(e.layer_opacity, crate::theme::opacity::DISABLED);
    }

    // The same under the mouse: the hovered button loses its focus look too.
    rt.update(|s, _| s.domain.stopping_session = false);
    settle(&mut rt);
    hover(&mut rt, CONFIRM_KEY);
    assert!(paints_focus(&rt, CONFIRM_KEY));
    rt.update(|s, _| s.domain.stopping_session = true);
    settle(&mut rt);
    for key in [CANCEL_KEY, CONFIRM_KEY] {
        assert!(!paints_focus(&rt, key), "{key} must not look focused");
    }
    // Hovering a disabled control changes nothing.
    hover(&mut rt, CANCEL_KEY);
    assert!(!paints_focus(&rt, CANCEL_KEY));
}

/// The app actions menu while an action runs: the running row's siblings are disabled and none of
/// them may keep (or inherit) the focus look.
#[test]
fn a_busy_app_action_menu_paints_no_focus_on_its_disabled_rows() {
    let mut rt = runtime_at(SIZE);
    enter(&mut rt);
    enter(&mut rt);
    let Some(Dialog::AppActions {
        profile_id, app_id, ..
    }) = rt.state.dialogs.open.clone()
    else {
        panic!("the app dialog is open");
    };
    let rows: Vec<String> = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.key)
        .filter(|key| key.starts_with("dialog/app/"))
        .collect();
    assert!(!rows.is_empty());
    rt.update(move |s, _| {
        s.domain.pending_app_action = Some(crate::domain::PendingAppAction {
            profile_id: profile_id.clone(),
            app_id: app_id.clone(),
            action: crate::domain::AppAction::Start,
        });
    });
    settle(&mut rt);
    for key in &rows {
        if !element(&rt, key).focusable {
            assert!(
                !paints_focus(&rt, key),
                "{key} is disabled and must not look focused"
            );
        }
    }
}

/// The hovered look of the header icon button is the keyboard focus look, pixel for pixel: the
/// same subtree captured once focused from the keyboard and once under the mouse.
#[test]
fn the_hovered_header_button_looks_exactly_like_the_focused_one() {
    let capture = |hovered: bool| {
        let mut rt = runtime_at(SIZE);
        enter(&mut rt);
        if hovered {
            hover(&mut rt, "shell/back");
        } else {
            rt.update(|s, tx| crate::focus::focus_key(s, tx, "shell/back"));
            settle(&mut rt);
        }
        assert_eq!(focused(&rt).as_deref(), Some("shell/back"));
        rt.capture_subtree_pixels("shell/back")
            .expect("the header button rasterizes")
            .rgba()
    };
    let (focused_px, hovered_px) = (capture(false), capture(true));
    assert_eq!(focused_px.len(), hovered_px.len());
    assert!(
        focused_px == hovered_px,
        "hovered and keyboard-focused Back must paint the same pixels"
    );
}

// --- UI scale: one zoom for every resolution (`theme::ui_scale`). ---

const UHD: (f32, f32) = (3840.0, 2160.0);

/// Moves the pointer to the middle of `key` the way a compositor reports it: in device pixels,
/// which the host divides by Rune's input scale.
fn hover_device_px(rt: &mut Runtime<State>, key: &str) {
    let e = element(rt, key);
    let scale = rt.input_scale();
    let (px, py) = (
        (e.rect[0] + e.rect[2] * 0.5) * scale,
        (e.rect[1] + e.rect[3] * 0.5) * scale,
    );
    rt.pointer_move(px / scale, py / scale);
    settle(rt);
}

/// Wolf can hand the app a new resolution mid-session (the client reconnects at another size).
/// The new size re-lays the same screen out at its own scale, and the focused card keeps focus,
/// its ring and a working arrow and pointer path.
#[test]
fn resizing_mid_session_rescales_and_keeps_focus() {
    let mut rt = runtime_at(WIDE);
    enter(&mut rt); // Alice's apps
    let cards = app_card_keys(&rt.state, ALICE);
    key(&mut rt, Key::Right);
    assert_eq!(focused(&rt).as_deref(), Some(cards[1].as_str()));
    let at_1080 = element(&rt, &cards[1]).rect;

    // 1080p -> 4K: the same canvas at 2x, focus and its ring untouched.
    rt.set_viewport(UHD, 1.0);
    settle(&mut rt);
    assert_eq!(rt.zoom(), 2.0);
    assert_eq!(rt.input_scale(), 2.0);
    assert_eq!(focused(&rt).as_deref(), Some(cards[1].as_str()));
    assert!(element(&rt, &cards[1]).focus_visible, "the ring stays");
    let at_4k = element(&rt, &cards[1]).rect;
    assert!(
        at_4k.iter().zip(at_1080).all(|(a, b)| (a - b).abs() < 0.25),
        "same design-point layout (to the device-pixel snap): {at_4k:?} vs {at_1080:?}"
    );
    key(&mut rt, Key::Right);
    assert_eq!(
        focused(&rt).as_deref(),
        Some(cards[2].as_str()),
        "arrows read the rescaled snapshot"
    );

    // 4K -> 720p: no zoom, the narrower `sm:` grid, focus still on the same card.
    rt.set_viewport(SIZE, 1.0);
    settle(&mut rt);
    assert_eq!(rt.zoom(), 1.0);
    assert_eq!(focused(&rt).as_deref(), Some(cards[2].as_str()));
    hover_device_px(&mut rt, &cards[0]);
    assert_eq!(focused(&rt).as_deref(), Some(cards[0].as_str()));
}

/// Hover is focus at every scale: on a 4K stream the compositor reports the pointer in device
/// pixels, the host divides by the zoomed input scale, and the card under the pointer focuses.
#[test]
fn hover_hits_the_card_under_the_pointer_at_scale_2() {
    let mut rt = runtime_at(UHD);
    assert_eq!((rt.zoom(), rt.input_scale()), (2.0, 2.0));
    for card in ["profiles/card/bob", "profiles/card/stress", "shell/session"] {
        hover_device_px(&mut rt, card);
        assert_eq!(focused(&rt).as_deref(), Some(card));
    }
    // The cards were laid out on the 1920×1080 canvas, not the 3840×2160 panel.
    let bob = element(&rt, "profiles/card/bob").rect;
    assert!(
        bob[0] + bob[2] < 1920.0 && bob[1] + bob[3] < 1080.0,
        "{bob:?}"
    );
}
