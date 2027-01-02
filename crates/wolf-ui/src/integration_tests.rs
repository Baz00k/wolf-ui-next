//! End-to-end tests across the real shell, screens, dialogs and input.
//!
//! Every test drives the production view (`screens::view`) through the window-wide key capture
//! hooks `main.rs` installs, the gamepad reader's path, or real pointer and touch events, so a
//! failure here is a failure a player would hit.

use rune::{Key, PointerButton, Runtime, TouchPhase};

use crate::dev::fixtures;
use crate::dialogs::end_session::{CANCEL_KEY, CONFIRM_KEY};
use crate::dialogs::{AppStep, Dialog};
use crate::domain::Loadable;
use crate::input::{self, Action, Button, GamepadFamily};
use crate::state::{Screen, State};
use crate::test_support::{
    TV, app_runtime, assert_focus, element, fixture_state, focus_on, focused, key, navigate, pad,
    press, settle,
};

const HD: (f32, f32) = (1280.0, 720.0);
const ALICE: &str = fixtures::ALICE_PROFILE_ID;
const BOB: &str = fixtures::PIN_PROFILE_ID;
const ALICE_CARD: &str = "profiles/card/alice";
const BOB_CARD: &str = "profiles/card/bob";

fn runtime() -> Runtime<State> {
    app_runtime(HD, fixture_state)
}

fn apps_of(profile_id: &str) -> Screen {
    Screen::ProfileApps {
        profile_id: profile_id.to_owned(),
    }
}

/// Alice's apps, entered from her card.
fn alices_apps(size: (f32, f32)) -> (Runtime<State>, Vec<String>) {
    let mut rt = app_runtime(size, fixture_state);
    key(&mut rt, Key::Enter);
    assert_eq!(rt.state.screen, apps_of(ALICE));
    let cards = app_card_keys(&rt.state, ALICE);
    (rt, cards)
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

fn app_card_keys(s: &State, profile_id: &str) -> Vec<String> {
    let data = s
        .domain
        .apps_ready(profile_id)
        .expect("fixture apps are loaded");
    fixtures::app_cards(data, profile_id, s.apps.filter)
        .iter()
        .map(|card| format!("apps/card/{}", card.id))
        .collect()
}

fn center(rt: &Runtime<State>, key: &str) -> (f32, f32) {
    rt.find(key).unwrap_or_else(|| panic!("{key} is on screen"))
}

fn hover(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = center(rt, key);
    rt.pointer_move(x, y);
    settle(rt);
}

#[derive(Clone, Copy, Debug, PartialEq)]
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
        let app = crate::app(crate::spec(TV, fixture_state));
        let handle = app.handle();
        let mut rt = app.headless_runtime(TV, rune::Env::new(true, 1.0));
        settle(&mut rt);
        Self {
            device,
            handle,
            rt,
            pad: input::PadState::default(),
        }
    }

    fn has_arrows(&self) -> bool {
        matches!(self.device, Device::Keyboard | Device::Gamepad)
    }

    /// One physical press and release on the real reader path: gilrs' exact event sequence
    /// through the reader's `PadState`, each action posted as the reader thread does. Every post
    /// is settled before the next, so a second action would meet the UI the first one left.
    fn pad_button(&mut self, button: Button) {
        for event in input::PadEvent::press(button) {
            if let Some(action) = self.pad.apply(event) {
                let event = input::GamepadEvent::Action(action, GamepadFamily::Xbox);
                input::apply_gamepad(&self.handle, event);
                settle(&mut self.rt);
            }
        }
    }

    fn tap(&mut self, key: &str) {
        let (x, y) = center(&self.rt, key);
        self.rt.touch(1, TouchPhase::Started, x, y, 1.0);
        self.rt.touch(1, TouchPhase::Ended, x, y, 1.0);
        settle(&mut self.rt);
    }

    fn arrow(&mut self, arrow: Key, button: Button) {
        match self.device {
            Device::Keyboard => key(&mut self.rt, arrow),
            _ => self.pad_button(button),
        }
    }

    /// Confirm `target`: Enter or gamepad A on the control it must already focus, or a click/tap.
    fn activate(&mut self, target: &str) {
        match self.device {
            Device::Keyboard => {
                self.expect_focus(target);
                key(&mut self.rt, Key::Enter);
            }
            Device::Gamepad => {
                self.expect_focus(target);
                self.pad_button(Button::South);
            }
            Device::Mouse => {
                hover(&mut self.rt, target);
                self.rt.click(target);
                settle(&mut self.rt);
            }
            Device::Touch => self.tap(target),
        }
    }

    /// Back: Escape, gamepad B, the mouse's side button, or on touch the on-screen `touch_back`
    /// control (the footer hints take no input).
    fn back(&mut self, touch_back: &str) {
        match self.device {
            Device::Keyboard => key(&mut self.rt, Key::Escape),
            Device::Gamepad => self.pad_button(Button::East),
            Device::Mouse => {
                self.rt.button_down(640.0, 360.0, PointerButton::Back);
                self.rt.button_up(640.0, 360.0, PointerButton::Back);
                settle(&mut self.rt);
            }
            Device::Touch => self.tap(touch_back),
        }
    }

    #[track_caller]
    fn expect_focus(&self, key: &str) {
        assert_focus(&self.rt, key, &format!("{:?}", self.device));
    }

    #[track_caller]
    fn expect_screen(&self, screen: &Screen) {
        assert_eq!(self.rt.state.screen, *screen, "{:?}", self.device);
    }
}

/// Profiles → apps → app dialog → back → back → Settings → back on every input device.
#[test]
fn every_input_device_walks_the_same_journey() {
    let apps = apps_of(ALICE);
    for device in [
        Device::Keyboard,
        Device::Gamepad,
        Device::Mouse,
        Device::Touch,
    ] {
        let mut w = Walk::new(device);
        w.expect_screen(&Screen::Profiles);
        w.expect_focus(ALICE_CARD);

        // The library mounts and focuses its first card, whatever device entered it. The press
        // that entered it does not also press that card.
        w.activate(ALICE_CARD);
        w.expect_screen(&apps);
        assert_eq!(w.rt.state.dialogs.open, None, "{device:?}");
        let cards = app_card_keys(&w.rt.state, ALICE);
        w.expect_focus(&cards[0]);

        // One card right (a pointer goes straight for it), so every restore below has to find the
        // card the user actually used instead of the screen's first one.
        if w.has_arrows() {
            w.arrow(Key::Right, Button::DPadRight);
        }
        let card = &cards[1];
        w.activate(card);
        assert!(
            matches!(w.rt.state.dialogs.open, Some(Dialog::AppActions { .. })),
            "{device:?}: the app's action dialog opens"
        );
        w.expect_focus("dialog/app/start");

        // Closing the dialog hands focus back to the card that opened it.
        w.back("dialog/app/cancel");
        assert_eq!(w.rt.state.dialogs.open, None, "{device:?}");
        w.expect_screen(&apps);
        w.expect_focus(card);

        // Back to Profiles restores the card the user came from.
        w.back("shell/back");
        w.expect_screen(&Screen::Profiles);
        w.expect_focus(ALICE_CARD);

        // Up reaches the header's Settings cog for the keyboard and gamepad; a pointer goes to it.
        if w.has_arrows() {
            w.arrow(Key::Up, Button::DPadUp);
        }
        w.activate("shell/settings");
        w.expect_screen(&Screen::Settings);
        w.expect_focus("settings/device/controller");

        // Back from Settings lands on the cog that opened it.
        w.back("shell/back");
        w.expect_screen(&Screen::Profiles);
        w.expect_focus("shell/settings");
    }
}

/// Bob's PIN gate: a wrong PIN closes the prompt with an error toast; the right one enters his
/// apps. Digits arrive as typed keys, not through the numpad.
#[test]
fn a_wrong_pin_is_reported_and_the_right_one_enters_the_profile() {
    let mut rt = runtime();
    key(&mut rt, Key::Right);
    let enter_pin = |rt: &mut Runtime<State>, digits: [&str; 4]| {
        assert_focus(rt, BOB_CARD, "the PIN gate opens from Bob's card");
        key(rt, Key::Enter);
        for digit in digits {
            key(rt, Key::Text(digit.to_owned()));
        }
        assert!(matches!(
            rt.state.dialogs.open,
            Some(Dialog::ProfilePin { .. })
        ));
        focus_on(rt, "dialog-pin-submit");
        key(rt, Key::Enter);
        assert_eq!(rt.state.dialogs.open, None);
    };

    enter_pin(&mut rt, ["9", "9", "9", "9"]);
    assert_eq!(rt.state.screen, Screen::Profiles);
    let toast = &rt.state.toasts.messages()[0];
    assert_eq!(toast.kind, crate::ui::toast::ToastKind::Error);
    assert_eq!(
        toast.title,
        crate::domain::app_actions::INCORRECT_PIN_MESSAGE
    );

    enter_pin(&mut rt, ["1", "2", "3", "4"]);
    assert_eq!(rt.state.screen, apps_of(BOB));
    assert_focus(
        &rt,
        &app_card_keys(&rt.state, BOB)[0],
        "Bob's first card takes focus",
    );
}

/// Enter, Space and gamepad A each press the focused control exactly once, on a screen and in a
/// dialog.
#[test]
fn confirm_presses_the_focused_control_once() {
    let confirms: [fn(&mut Runtime<State>); 3] = [
        |rt| key(rt, Key::Enter),
        |rt| key(rt, Key::Text(" ".to_owned())),
        |rt| pad(rt, Action::Confirm),
    ];
    for confirm in confirms {
        let mut rt = runtime();
        let confirm_once = |rt: &mut Runtime<State>| {
            let (dispatched, activations) = (rt.state.input.dispatched, rt.state.focus.activations);
            confirm(rt);
            assert_eq!(rt.state.input.dispatched, dispatched + 1);
            assert_eq!(rt.state.focus.activations, activations + 1);
        };
        // With no session to end, every press of End session reports one error toast.
        rt.update(|s, _| s.domain.session_id = Err("test".to_owned()));
        focus_on(&mut rt, "shell/session");
        confirm_once(&mut rt);
        assert_focus(&rt, CANCEL_KEY, "End session opens on Cancel");
        key(&mut rt, Key::Right);
        assert_focus(&rt, CONFIRM_KEY, "Right to End session");
        confirm_once(&mut rt);
        assert_eq!(rt.state.toasts.messages().len(), 1);
    }
}

/// Every dialog takes focus when it opens, keeps the arrows, and gives focus back to the control
/// that opened it, over the same screen.
#[test]
fn dialogs_trap_focus_and_return_it_to_their_opener() {
    for (opener, first, inside) in [
        ("shell/session", CANCEL_KEY, "shell/session/"),
        (
            "profiles/lobby/fixture-lobby-coop",
            "dialog/lobby/join",
            "dialog/lobby/",
        ),
        (BOB_CARD, "dialog-pin-1", "dialog-pin-"),
    ] {
        let mut rt = runtime();
        focus_on(&mut rt, opener);
        key(&mut rt, Key::Enter);
        assert_focus(&rt, first, "focus moves into the dialog");
        for arrow in [Key::Up, Key::Left, Key::Down, Key::Right] {
            for _ in 0..6 {
                key(&mut rt, arrow.clone());
                let now = focused(&rt).unwrap_or_default();
                assert!(now.starts_with(inside), "{arrow:?} left {opener}: {now}");
            }
        }
        key(&mut rt, Key::Escape);
        assert_eq!(rt.state.dialogs.open, None, "{opener}");
        assert_eq!(rt.state.screen, Screen::Profiles);
        assert_focus(&rt, opener, "focus returns to the opener");
    }
}

/// The card view models are built once per domain revision, not per focus move.
#[test]
fn focus_moves_do_not_rebuild_the_app_card_models() {
    let (mut rt, _) = alices_apps(HD);
    let cached = |rt: &Runtime<State>| {
        crate::screens::apps::cached_cards_ptr(&rt.state, ALICE).expect("cards are cached")
    };
    let before = cached(&rt);
    key(&mut rt, Key::Right);
    assert_eq!(cached(&rt), before);
}

/// The keypad must register every press the input thread delivers: presses can arrive with no
/// rendered frame between them, and each is still a press, not a repeat to swallow.
#[test]
fn the_pin_keypad_registers_every_press_between_frames() {
    let mut rt = runtime();
    focus_on(&mut rt, BOB_CARD);
    key(&mut rt, Key::Enter);
    for action in [
        Action::Confirm,
        Action::Confirm,
        Action::Right,
        Action::Confirm,
    ] {
        action_now(&mut rt, action);
    }
    assert_eq!(rt.state.dialogs.pin(), vec![1, 1, 2]);
}

/// B, Left and A arrive as queued gamepad events: A must follow the focus Left moved to, not the
/// dialog control B unmounted.
#[test]
fn a_burst_out_of_a_dialog_presses_the_card_it_moved_to() {
    let mut rt = runtime();
    action_now(&mut rt, Action::Right);
    action_now(&mut rt, Action::Confirm);
    assert!(rt.state.dialogs.open.is_some());
    action_now(&mut rt, Action::Back);
    assert_eq!(rt.state.dialogs.open, None);
    action_now(&mut rt, Action::Left);
    assert_eq!(focused(&rt).as_deref(), Some(ALICE_CARD));
    action_now(&mut rt, Action::Confirm);
    assert_eq!(rt.state.screen, apps_of(ALICE));
}

/// Start Co-op replaces the action list with "Protect lobby?". The very next Confirm must press
/// the focused "No PIN" button; a step that changes focus cannot eat a press.
#[test]
fn the_first_press_after_the_protect_lobby_step_is_not_dropped() {
    let (mut rt, _) = alices_apps(HD);
    key(&mut rt, Key::Enter);
    focus_on(&mut rt, "dialog/app/coop");
    action_now(&mut rt, Action::Confirm);
    assert_eq!(rt.state.dialogs.app_step(), Some(&AppStep::ProtectCoop));
    action_now(&mut rt, Action::Confirm);
    assert_eq!(rt.state.dialogs.app_step(), Some(&AppStep::Actions));
}

/// An ask for a control that never builds must not strand the next arrow on it.
#[test]
fn an_ask_that_cannot_land_does_not_strand_the_next_arrow() {
    let mut rt = runtime();
    rt.update(|s, tx| crate::focus::request(s, tx, "dialog/never-built"));
    rt.frame(0.0);
    pad(&mut rt, Action::Right);
    assert_focus(&rt, BOB_CARD, "Right moves on from the card Rune focuses");
}

/// Back restores the card the player came from, not the screen's first, and draws its ring from
/// the first frame.
#[test]
fn the_restored_card_draws_the_focus_ring_in_the_first_frame_after_back() {
    let mut rt = app_runtime(TV, fixture_state);
    let card = "profiles/card/stress";
    focus_on(&mut rt, card);
    key(&mut rt, Key::Enter);
    assert_eq!(rt.state.screen, apps_of(fixtures::STRESS_PROFILE_ID));

    press(&mut rt, Key::Escape);
    rt.frame(0.0);
    for frame in 0..3 {
        assert_focus(&rt, card, &format!("frame {frame}"));
        assert!(element(&rt, card).focus_visible, "frame {frame}: the ring");
        rt.frame(1.0 / 60.0);
    }
}

/// Whether `key` paints any focus look: Rune's ring (`focus_visible`) or its focus fill/border,
/// which `ElementInfo::hover` reports as 1 while they show.
fn paints_focus(rt: &Runtime<State>, key: &str) -> bool {
    let e = element(rt, key);
    e.focus_visible || e.hover > 0.0
}

/// Placeholders and cards share one rect, so no layout report tells focus about the new cards.
#[test]
fn hovering_a_card_works_right_after_the_library_replaces_its_skeleton() {
    let mut rt = app_runtime(TV, fixture_state);
    let profile = fixtures::STRESS_PROFILE_ID;
    rt.update(|s, _| {
        s.domain
            .profile_apps
            .insert(profile.to_owned(), Loadable::Loading.into());
    });
    navigate(&mut rt, apps_of(profile));

    let mut data = fixtures::apps_data(profile);
    data.apps.truncate(8);
    rt.update(|s, tx| {
        if crate::domain::apps::store_apps_result(s, profile, Ok(data)) {
            crate::screens::apps::focus_after_load(s, tx, profile);
        }
    });
    settle(&mut rt);
    let cards = app_card_keys(&rt.state, profile);
    assert_focus(&rt, &cards[0], "the first card");

    hover(&mut rt, &cards[5]);
    assert_focus(&rt, &cards[5], "the card under the mouse");
    assert!(paints_focus(&rt, &cards[5]));
}

/// Hovering the remembered control after a background click focuses it again.
#[test]
fn hovering_back_again_after_a_background_click_focuses_it() {
    let (mut rt, _) = alices_apps(HD);
    hover(&mut rt, "shell/back");

    // A click on the empty header between the title and the filter.
    rt.pointer_move(700.0, 70.0);
    rt.pointer_down(700.0, 70.0);
    rt.pointer_up(700.0, 70.0);
    settle(&mut rt);
    assert_eq!(focused(&rt), None, "a background press blurs");

    hover(&mut rt, "shell/back");
    assert_focus(&rt, "shell/back", "hovered again");
    assert!(paints_focus(&rt, "shell/back"));
}

/// Hovering a dialog control focuses it even though the modal layer owns the pointer.
#[test]
fn hovering_a_dialog_row_focuses_it() {
    let (mut rt, _) = alices_apps(HD);
    key(&mut rt, Key::Enter);
    hover(&mut rt, "dialog/app/coop");
    assert_focus(&rt, "dialog/app/coop", "the row under the mouse");
}

/// Pressing End session disables both buttons while the request runs. Rune moves focus off the
/// disabled control onto the modal panel, which is focus-visible, so a descendant that inherits
/// the panel's focus style would paint both buttons as focused.
#[test]
fn a_pending_end_session_paints_no_focus_on_its_disabled_buttons() {
    let mut rt = runtime();
    focus_on(&mut rt, "shell/session");
    key(&mut rt, Key::Enter);
    for hovered in [false, true] {
        if hovered {
            hover(&mut rt, CONFIRM_KEY);
        } else {
            key(&mut rt, Key::Right);
        }
        assert!(paints_focus(&rt, CONFIRM_KEY));
        // What `stop_current_session` does while the request is in flight.
        rt.update(|s, _| s.domain.stopping_session = true);
        settle(&mut rt);
        element(&rt, "spinner");
        for key in [CANCEL_KEY, CONFIRM_KEY] {
            assert!(!element(&rt, key).focusable, "{key} is disabled");
            assert!(!paints_focus(&rt, key), "{key} must not look focused");
        }
        hover(&mut rt, CANCEL_KEY);
        assert!(!paints_focus(&rt, CANCEL_KEY), "nor under the mouse");
        rt.update(|s, _| s.domain.stopping_session = false);
        settle(&mut rt);
    }
}

/// Focus is the only highlight: a hovered control paints what a keyboard-focused one does.
#[test]
fn the_hovered_header_button_looks_exactly_like_the_focused_one() {
    let pixels = |focus: fn(&mut Runtime<State>, &str)| {
        let (mut rt, _) = alices_apps(HD);
        focus(&mut rt, "shell/back");
        assert_focus(&rt, "shell/back", "the control under test");
        rt.capture_subtree_pixels("shell/back")
            .expect("the header button rasterizes")
            .rgba()
    };
    assert!(pixels(hover) == pixels(|rt, key| focus_on(rt, key)));
}

/// A mid-session resolution change rescales the screen and keeps focus, ring, arrows and hover.
#[test]
fn resizing_mid_session_rescales_and_keeps_focus() {
    let (mut rt, cards) = alices_apps(TV);
    key(&mut rt, Key::Right);
    let at_1080 = element(&rt, &cards[1]).rect;

    // 1080p -> 4K: the same canvas at 2x, focus and its ring untouched.
    rt.set_viewport((3840.0, 2160.0), 1.0);
    settle(&mut rt);
    assert_eq!((rt.zoom(), rt.input_scale()), (2.0, 2.0));
    assert_focus(&rt, &cards[1], "at 4K");
    assert!(element(&rt, &cards[1]).focus_visible, "the ring stays");
    let at_4k = element(&rt, &cards[1]).rect;
    assert!(
        at_4k.iter().zip(at_1080).all(|(a, b)| (a - b).abs() < 0.25),
        "same design-point layout (to the device-pixel snap): {at_4k:?} vs {at_1080:?}"
    );
    key(&mut rt, Key::Right);
    assert_focus(&rt, &cards[2], "arrows read the rescaled snapshot");
    hover(&mut rt, &cards[0]);
    assert_focus(&rt, &cards[0], "hover hits the rescaled card");

    // 4K -> 720p: no zoom, the narrower `sm:` grid, focus still on the same card.
    rt.set_viewport(HD, 1.0);
    settle(&mut rt);
    assert_eq!(rt.zoom(), 1.0);
    assert_focus(&rt, &cards[0], "at 720p");
}
