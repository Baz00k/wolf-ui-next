//! Input parity through the production wiring: the root view `main.rs` runs
//! ([`crate::root_view`]: `input::track_root` around the routed screens), the same key capture
//! hooks, the gamepad reader's [`input::PadState`] and `gamepad::apply` path, real mouse clicks and
//! side button, and real finger taps.
//!
//! One journey, four devices: Profiles → a profile's apps → the app's action dialog → back out of
//! the dialog → back to Profiles → Settings → back to Profiles. After every step the focused
//! control must be the one the Dioxus app puts focus on, both in Rune (what the user sees) and in
//! the product focus state (where the next arrow press starts).

use rune::{App, AppHandle, AppSpec, Env, Key, KeyEvent, Mods, Runtime, TouchPhase};

use crate::dialogs::Dialog;
use crate::fixtures;
use crate::input::{self, GamepadFamily, PadState};
use crate::state::{Screen, State};

const SIZE: (f32, f32) = (1920.0, 1080.0);
const ALICE: &str = fixtures::ALICE_PROFILE_ID;

fn state() -> State {
    let mut s = State::default();
    fixtures::fill(&mut s);
    s.images.fixtures = true;
    s.domain.pulls = Default::default();
    s.screen = Screen::Profiles;
    s
}

/// The app as `main.rs` builds it, minus the window and services.
fn production() -> (AppHandle<State>, Runtime<State>) {
    production_from(state)
}

/// [`production`] booting from `init` instead of the fixtures on Profiles.
fn production_from(init: fn() -> State) -> (AppHandle<State>, Runtime<State>) {
    let spec = AppSpec {
        poll: Some(crate::state::poll),
        ..AppSpec::new("parity", SIZE, init, crate::root_view)
    };
    let app = App::new(spec)
        .on_key_capture(input::on_key_capture)
        .on_key_up_capture(input::on_key_up_capture);
    let handle = app.handle();
    let mut rt = app.headless_runtime(SIZE, Env::new(true, 1.0));
    settle(&mut rt);
    (handle, rt)
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
}

#[derive(Clone, Copy, Debug)]
enum Device {
    Keyboard,
    Gamepad,
    Mouse,
    Touch,
}

/// One device driving the production app.
struct Driver {
    device: Device,
    handle: AppHandle<State>,
    rt: Runtime<State>,
    pad: PadState,
}

impl Driver {
    fn new(device: Device) -> Self {
        let (handle, rt) = production();
        Self {
            device,
            handle,
            rt,
            pad: PadState::default(),
        }
    }

    fn key(&mut self, key: Key) {
        let event = KeyEvent {
            key,
            mods: Mods::default(),
        };
        self.rt.key(event.clone());
        self.rt.key_up(event);
        settle(&mut self.rt);
    }

    /// One physical press and release, in gilrs' exact event order, through the reader's state.
    fn pad(&mut self, button: gilrs::Button) {
        for event in input::gilrs_press(button) {
            if let Some(action) = self.pad.apply(event) {
                input::apply_gamepad(
                    &self.handle,
                    input::GamepadEvent::Action(action, GamepadFamily::Xbox),
                );
                settle(&mut self.rt);
            }
        }
    }

    fn center(&self, key: &str) -> (f32, f32) {
        self.rt
            .find(key)
            .unwrap_or_else(|| panic!("{:?}: {key} is drawn", self.device))
    }

    fn click(&mut self, key: &str) {
        let (x, y) = self.center(key);
        self.rt.pointer_move(x, y);
        settle(&mut self.rt);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        settle(&mut self.rt);
    }

    fn tap(&mut self, key: &str) {
        let (x, y) = self.center(key);
        self.rt.touch(1, TouchPhase::Started, x, y, 1.0);
        self.rt.touch(1, TouchPhase::Ended, x, y, 1.0);
        settle(&mut self.rt);
    }

    /// Activate `key`: the focused control for keyboard and gamepad (which must already be
    /// `key`), a click or tap on it for the pointer devices.
    fn activate(&mut self, key: &str) {
        match self.device {
            Device::Keyboard => {
                self.expect_focus(key, "before Enter");
                self.key(Key::Enter);
            }
            Device::Gamepad => {
                self.expect_focus(key, "before A");
                self.pad(gilrs::Button::South);
            }
            Device::Mouse => self.click(key),
            Device::Touch => self.tap(key),
        }
    }

    /// Back: Escape, gamepad B, the mouse's back side button, or on touch the on-screen control
    /// that backs out (`touch_back`), since the footer hints take no input.
    fn back(&mut self, touch_back: &str) {
        match self.device {
            Device::Keyboard => self.key(Key::Escape),
            Device::Gamepad => self.pad(gilrs::Button::East),
            Device::Mouse => {
                let (x, y) = (SIZE.0 / 2.0, SIZE.1 / 2.0);
                self.rt.button_down(x, y, rune::PointerButton::Back);
                self.rt.button_up(x, y, rune::PointerButton::Back);
                settle(&mut self.rt);
            }
            Device::Touch => self.tap(touch_back),
        }
    }

    /// Move focus to the header's Settings cog: Up from the first card for keyboard and gamepad;
    /// a pointer goes straight to it.
    fn reach_settings(&mut self) {
        match self.device {
            Device::Keyboard => self.key(Key::Up),
            Device::Gamepad => self.pad(gilrs::Button::DPadUp),
            Device::Mouse | Device::Touch => {}
        }
    }

    /// Rune's focused element and the product's focus agree on `key`.
    fn expect_focus(&self, key: &str, step: &str) {
        let shown = self
            .rt
            .elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key);
        assert_eq!(
            shown.as_deref(),
            Some(key),
            "{:?}, {step}: Rune focuses {key}",
            self.device
        );
        assert_eq!(
            self.rt.state.focus.current(),
            Some(key),
            "{:?}, {step}: the next arrow starts from {key}",
            self.device
        );
    }

    fn expect_screen(&self, screen: &Screen, step: &str) {
        assert_eq!(&self.rt.state.screen, screen, "{:?}, {step}", self.device);
    }
}

fn app_card(s: &State, index: usize) -> String {
    let data = s.domain.apps_ready(ALICE).expect("fixture apps are loaded");
    let cards = crate::domain::apps::app_cards(data, ALICE, s.apps.filter);
    format!("apps/card/{}", cards[index].id)
}

fn first_app_card(s: &State) -> String {
    app_card(s, 0)
}

fn second_app_card(s: &State) -> String {
    app_card(s, 1)
}

/// Profiles → apps → dialog → back → back → Settings → back, with the focus Dioxus gives each step.
fn journey(device: Device) {
    let mut d = Driver::new(device);
    let alice = format!("profiles/card/{ALICE}");
    let apps = Screen::ProfileApps {
        profile_id: ALICE.to_owned(),
    };

    // Dioxus autofocuses the first persona card.
    d.expect_screen(&Screen::Profiles, "launch");
    d.expect_focus(&alice, "launch");

    // The library route remounts and autofocuses its first card, whatever device entered it.
    d.activate(&alice);
    d.expect_screen(&apps, "enter Alice's apps");
    let card = first_app_card(&d.rt.state);
    d.expect_focus(&card, "enter Alice's apps");

    // Move one card right (a pointer just goes for it), so every restore below has to find the
    // control the user actually used rather than the screen's first one.
    let second = second_app_card(&d.rt.state);
    match device {
        Device::Keyboard => d.key(Key::Right),
        Device::Gamepad => d.pad(gilrs::Button::DPadRight),
        Device::Mouse | Device::Touch => {}
    }
    if matches!(device, Device::Keyboard | Device::Gamepad) {
        d.expect_focus(&second, "Right to the second card");
    }
    let card = second;

    // The action menu's trap focuses its first enabled action.
    d.activate(&card);
    assert!(
        matches!(d.rt.state.dialogs.open, Some(Dialog::AppActions { .. })),
        "{device:?}: the app's action dialog opens"
    );
    d.expect_focus("dialog/app/start", "open the app dialog");

    // Closing the dialog hands focus back to the card that opened it.
    d.back("dialog/app/cancel");
    assert!(
        d.rt.state.dialogs.open.is_none(),
        "{device:?}: Back closes the dialog"
    );
    d.expect_screen(&apps, "close the dialog");
    d.expect_focus(&card, "close the dialog");

    // Back to Profiles restores the persona card the user came from.
    d.back("shell/back");
    d.expect_screen(&Screen::Profiles, "back to Profiles");
    d.expect_focus(&alice, "back to Profiles");

    // Settings opens on its entry row (the first device setting while streaming).
    d.reach_settings();
    if matches!(device, Device::Keyboard | Device::Gamepad) {
        d.expect_focus("shell/settings", "Up to the Settings cog");
    }
    d.activate("shell/settings");
    d.expect_screen(&Screen::Settings, "enter Settings");
    d.expect_focus("settings/device/controller", "enter Settings");

    // Back from Settings lands on the cog that opened it.
    d.back("shell/back");
    d.expect_screen(&Screen::Profiles, "back from Settings");
    d.expect_focus("shell/settings", "back from Settings");
}

#[test]
fn keyboard_journey_focus_matches_dioxus() {
    journey(Device::Keyboard);
}

#[test]
fn gamepad_journey_focus_matches_dioxus() {
    journey(Device::Gamepad);
}

#[test]
fn mouse_journey_focus_matches_dioxus() {
    journey(Device::Mouse);
}

#[test]
fn touch_journey_focus_matches_dioxus() {
    journey(Device::Touch);
}

// --- Footer parity: the Confirm hint every focusable control shows, on every product scene. ---

/// What the footer's Confirm hint reads right now, from the drawn bar (`None` when the bar shows
/// no Confirm hint).
fn drawn_confirm_hint(rt: &Runtime<State>) -> Option<String> {
    let elements = rt.elements();
    let select = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("shell/footer/select"))?;
    let prefix = format!("{}/", select.path);
    elements
        .iter()
        .find(|e| e.key.as_deref() == Some("label") && e.path.starts_with(&prefix))
        .and_then(|e| e.text.clone())
}

/// `key<TAB>hint` for every focusable control of the product scene `name`, in tree order: each
/// one is focused in turn and the drawn footer is read.
fn confirm_hints(name: &str) -> Vec<String> {
    let setup = crate::scenes::SCENES
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("scene {name} exists"))
        .1;
    let (_, mut rt) = production();
    rt.update(move |s, tx| {
        *s = State::default();
        setup(s);
        tx.instant();
    });
    settle(&mut rt);
    let keys: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| e.focusable && !e.inert && !e.exiting && e.rect[2] > 0.5 && e.rect[3] > 0.5)
        .filter_map(|e| e.key)
        .collect();
    let mut rows = Vec::with_capacity(keys.len());
    for key in keys {
        let target = key.clone();
        rt.update(move |s, tx| crate::focus::focus_key(s, tx, target));
        settle(&mut rt);
        let hint = drawn_confirm_hint(&rt).unwrap_or_else(|| "-".to_owned());
        rows.push(format!("{key}\t{hint}"));
    }
    rows
}

/// The Confirm hint of every focusable control on every product scene, as the footer drew it
/// before hints were declared by the controls: `scene<TAB>key<TAB>hint` (`-` for no hint).
const FOOTER_HINTS: &str = include_str!("parity_footer_hints.tsv");

/// The row of a scene with no focusable control.
const NONE: &str = "(no focusable control)";

fn assert_footer_hints(scene: &str) {
    let prefix = format!("{scene}\t");
    let expected: Vec<&str> = FOOTER_HINTS
        .lines()
        .filter_map(|line| line.strip_prefix(prefix.as_str()))
        .collect();
    assert!(!expected.is_empty(), "{scene} has expected hints");
    // A scene whose every control is disabled (a request in flight) has nothing to focus.
    let expected: Vec<&str> = expected.into_iter().filter(|row| *row != NONE).collect();
    assert_eq!(
        confirm_hints(scene),
        expected,
        "{scene}: every focused control shows its Confirm hint"
    );
}

/// One test per product scene (every screen, load state and dialog step a scene draws).
macro_rules! footer_hint_tests {
    ($($test:ident => $scene:literal,)*) => {
        mod footer_hints {
            $(
                #[test]
                fn $test() {
                    super::assert_footer_hints($scene);
                }
            )*

            /// Every scene drawn with the app frame (and so a footer) is covered above.
            #[test]
            fn every_product_scene_is_covered() {
                let covered = [$($scene),*];
                for (name, setup) in crate::scenes::SCENES {
                    let mut s = crate::state::State::default();
                    setup(&mut s);
                    if crate::shell::has_chrome(&s.screen) {
                        assert!(covered.contains(name), "{name} has a footer hint test");
                    }
                }
            }
        }
    };
}

footer_hint_tests! {
    empty => "empty",
    shell_profiles => "shell-profiles",
    shell_apps_keyboard => "shell-apps-keyboard",
    shell_touch => "shell-touch",
    footer_keyboard => "footer-keyboard",
    footer_xbox => "footer-xbox",
    footer_playstation => "footer-playstation",
    footer_nintendo => "footer-nintendo",
    shell_session_dialog => "shell-session-dialog",
    shell_session_failed => "shell-session-failed",
    interaction_session_pending => "interaction-session-pending",
    interaction_header => "interaction-header",
    fixtures_profiles => "fixtures-profiles",
    fixtures_apps => "fixtures-apps",
    profiles => "profiles",
    profiles_loading => "profiles-loading",
    profiles_error => "profiles-error",
    profiles_empty => "profiles-empty",
    profiles_lobby => "profiles-lobby",
    settings => "settings",
    settings_off => "settings-off",
    settings_pairing_only => "settings-pairing-only",
    settings_pairing_empty => "settings-pairing-empty",
    settings_pair_dialog => "settings-pair-dialog",
    settings_pair_dialog_busy => "settings-pair-dialog-busy",
    settings_loading => "settings-loading",
    settings_device_error => "settings-device-error",
    settings_not_streaming => "settings-not-streaming",
    settings_picker => "settings-picker",
    settings_changed => "settings-changed",
    settings_update => "settings-update",
    settings_update_current => "settings-update-current",
    settings_update_pull_failed => "settings-update-pull-failed",
    settings_update_pulling => "settings-update-pulling",
    settings_update_downloaded => "settings-update-downloaded",
    settings_update_failed => "settings-update-failed",
    apps => "apps",
    apps_loading => "apps-loading",
    apps_error => "apps-error",
    apps_empty => "apps-empty",
    apps_pulling => "apps-pulling",
    apps_scrolled => "apps-scrolled",
    apps_covers => "apps-covers",
    apps_sort_scroll => "apps-sort-scroll",
    apps_sort_action => "apps-sort-action",
    dialog_app => "dialog-app",
    dialog_app_playing => "dialog-app-playing",
    dialog_app_missing => "dialog-app-missing",
    dialog_app_busy => "dialog-app-busy",
    dialog_app_protect => "dialog-app-protect",
    dialog_app_coop_pin => "dialog-app-coop-pin",
    dialog_lobby => "dialog-lobby",
    dialog_lobby_busy => "dialog-lobby-busy",
    dialog_lobby_pin => "dialog-lobby-pin",
    dialog_profile_pin => "dialog-profile-pin",
    dialog_profile_pin_wrong => "dialog-profile-pin-wrong",
}

/// Print the table for every product scene: `cargo test print_confirm_hints -- --ignored --nocapture`.
#[test]
#[ignore = "prints the footer hint table to refresh FOOTER_HINTS"]
fn print_confirm_hints() {
    for (name, _) in crate::scenes::SCENES {
        let mut s = State::default();
        (crate::scenes::SCENES
            .iter()
            .find(|(n, _)| n == name)
            .unwrap()
            .1)(&mut s);
        if !crate::shell::has_chrome(&s.screen) {
            continue;
        }
        let rows = confirm_hints(name);
        if rows.is_empty() {
            println!("{name}\t{NONE}");
        }
        for row in rows {
            println!("{name}\t{row}");
        }
    }
}

// --- Focus state: asks settle on commits, entry focus is placed once. ---

/// Rune resolves a focus ask when the change that asked commits; after that its realized focus is
/// the truth. That used to be judged by the animation clock moving, so with a still clock (two
/// inputs handled before time steps, a paused clock) an ask that could not land (its control was
/// not built) stayed "pending" and the next arrow started from a control that does not exist.
#[test]
fn an_ask_that_cannot_land_does_not_strand_the_next_arrow() {
    let (_, mut rt) = production();
    let alice = format!("profiles/card/{ALICE}");
    assert_eq!(rt.state.focus.current(), Some(alice.as_str()));

    rt.update(|s, tx| crate::focus::request(s, tx, "dialog/never-built"));
    rt.frame(0.0);
    rt.update(|s, tx| {
        input::dispatch(s, tx, input::Action::Right);
    });
    rt.frame(0.0);
    settle(&mut rt);

    let shown = rt
        .elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key);
    assert_eq!(
        shown.as_deref(),
        Some("profiles/card/bob"),
        "Right moves on from the card Rune still focuses"
    );
}

/// A scene that starts with a control focused keeps it: the screen's first laid-out frame places
/// the seed instead of the screen's own entry control (the profiles-lobby scene showed Alice
/// focused instead of the lobby it seeds).
#[test]
fn a_seeded_scene_keeps_its_focus_after_the_first_layout() {
    fn lobby_scene() -> State {
        let mut s = State::default();
        crate::screens::profiles::scene_profiles_lobby(&mut s);
        s
    }
    let (_, rt) = production_from(lobby_scene);
    let shown = rt
        .elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key);
    assert_eq!(shown.as_deref(), Some("profiles/lobby/fixture-lobby-party"));
    assert_eq!(
        rt.state.focus.current(),
        Some("profiles/lobby/fixture-lobby-party")
    );
}

/// End session with no session to end (no `WOLF_SESSION_ID`): the confirmation stays open with
/// its inline failure and Retry, and one error toast says so.
#[test]
fn ending_a_session_that_cannot_be_ended_reports_it_in_place() {
    let mut d = Driver::new(Device::Keyboard);
    d.rt.update(|s, tx| {
        s.domain.session_id = Err("WOLF_SESSION_ID is not set.".to_owned());
        crate::focus::focus_key(s, tx, "shell/session");
    });
    settle(&mut d.rt);
    d.key(Key::Enter);
    assert_eq!(
        d.rt.state.dialogs.open,
        Some(Dialog::EndSession { failed: false })
    );
    d.expect_focus(crate::dialogs::end_session::CANCEL_KEY, "open End session");
    d.key(Key::Right);
    d.expect_focus(
        crate::dialogs::end_session::CONFIRM_KEY,
        "Right to End session",
    );
    d.key(Key::Enter);
    assert_eq!(
        d.rt.state.dialogs.open,
        Some(Dialog::EndSession { failed: true }),
        "the confirmation stays open and turns into Retry"
    );
    assert!(!d.rt.state.domain.stopping_session);
    assert_eq!(
        d.rt.state.toasts.messages().len(),
        1,
        "one error toast reports the failure"
    );
}
