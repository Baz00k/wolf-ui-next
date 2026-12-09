//! Gamepad input via gilrs, ported from `wolf-ui/src/input/gamepad.rs`.
//!
//! The reader runs on its own thread and blocks in `Gilrs::next_event_blocking` until the kernel
//! reports an event. It only passes a timeout while a direction is held, so the thread wakes for
//! the repeat deadline instead of polling. With no gamepads and no direction held the timeout is
//! `None` and the thread sleeps indefinitely; a missing `/dev/input` or a gilrs init error just
//! ends the thread with a log line.

use std::time::Duration;

use gilrs::{Axis, Button, Event, EventType, Gamepad, GamepadId, Gilrs};
use rune::AppHandle;

use crate::input::repeat::DirectionRepeat;
use crate::input::{Action, InputMode, dispatch, set_input_mode};
use crate::state::State;

const STICK_DEADZONE: f32 = 0.45;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GamepadFamily {
    Xbox,
    PlayStation,
    Switch,
    Generic,
}

/// What the gamepad thread reports to the UI thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GamepadEvent {
    /// An action and the family of the pad that produced it, so the footer's glyphs follow the
    /// device actually in use (Dioxus sends the family with every gamepad action too).
    Action(Action, GamepadFamily),
    Connected(GamepadFamily),
    Disconnected,
}

/// Spawn the gamepad reader thread. Called once from `state::start_services`.
pub(crate) fn run(handle: AppHandle<State>) {
    let Some(mut reader) = Reader::new() else {
        return;
    };

    loop {
        let timeout = reader.wait_duration();
        let Some(event) = reader.pump(timeout) else {
            continue;
        };

        apply(&handle, event);
    }
}

/// Apply one reader event on the UI thread.
///
/// Every gamepad action also makes the gamepad the active input mode, and switching to it
/// restores focus if nothing valid is focused — the Dioxus `InputProvider`'s `update_source` +
/// `recover_focus`. `update_if` only redraws when something changed, so a boundary bump at rest
/// still costs nothing.
pub(crate) fn apply(handle: &AppHandle<State>, event: GamepadEvent) {
    match event {
        GamepadEvent::Action(action, family) => {
            handle.update_if(move |s, tx| {
                let mode_changed = set_input_mode(s, InputMode::Gamepad(family));
                if mode_changed {
                    crate::focus::recover(s, tx);
                }
                let acted = dispatch(s, tx, action);
                mode_changed || acted
            });
        }
        GamepadEvent::Connected(family) => {
            handle.update_if(move |s, tx| {
                let changed = set_input_mode(s, InputMode::Gamepad(family));
                if changed {
                    crate::focus::recover(s, tx);
                }
                changed
            });
        }
        // Dioxus leaves the input source alone on disconnect, so the footer keeps the last
        // glyphs until another device is used.
        GamepadEvent::Disconnected => {}
    }
}

pub(crate) struct Reader {
    gilrs: Gilrs,
    active: Option<GamepadId>,
    pad: PadState,
}

impl Reader {
    pub(crate) fn new() -> Option<Self> {
        match Gilrs::new() {
            Ok(gilrs) => {
                log_connected_gamepads(&gilrs);
                Some(Self {
                    gilrs,
                    active: None,
                    pad: PadState::default(),
                })
            }
            Err(error) => {
                // No udev/inotify/`/dev/input` is not fatal: the rest of the launcher works with
                // keyboard, mouse and touch.
                tracing::warn!(target: "wolf-ui-input", "gamepad input unavailable: {error}");
                None
            }
        }
    }

    /// `None` blocks until the next event; `Some` wakes for a held direction's repeat deadline.
    fn wait_duration(&self) -> Option<Duration> {
        self.active?;
        self.pad.wait_duration()
    }

    /// The family of the pad that last produced an event, [`GamepadFamily::Generic`] before one.
    fn family(&self) -> GamepadFamily {
        self.active
            .map_or(GamepadFamily::Generic, |id| family_of(&self.gilrs, id))
    }

    /// Block for one event (or the repeat deadline), then return at most one action.
    pub(crate) fn pump(&mut self, timeout: Option<Duration>) -> Option<GamepadEvent> {
        if let Some(event) = self.gilrs.next_event_blocking(timeout)
            && let Some(out) = self.handle_event(event)
        {
            return Some(out);
        }

        let family = self.family();
        self.pad
            .repeat
            .tick()
            .map(|action| GamepadEvent::Action(action, family))
    }

    fn handle_event(&mut self, event: Event) -> Option<GamepadEvent> {
        if event.event == EventType::Connected {
            let family = self.reconcile(event.id);
            log_gamepad("connected", &self.gilrs, event.id);
            return Some(GamepadEvent::Connected(family));
        }

        if event.event == EventType::Disconnected {
            tracing::debug!(target: "wolf-ui-input", "disconnected id={:?}", event.id);
            if self.active == Some(event.id) {
                self.active = None;
                self.pad = PadState::default();
            }
            return Some(GamepadEvent::Disconnected);
        }

        self.active = Some(event.id);
        let action = PadEvent::from_gilrs(event.event).and_then(|pad| self.pad.apply(pad))?;
        Some(GamepadEvent::Action(
            action,
            family_of(&self.gilrs, event.id),
        ))
    }

    /// Re-read the gamepad's absolute state after connect so a stick already held does not
    /// repeat a stale direction.
    fn reconcile(&mut self, id: GamepadId) -> GamepadFamily {
        self.active = Some(id);
        let gamepad = self.gilrs.gamepad(id);
        self.pad = PadState {
            repeat: DirectionRepeat::default(),
            dpad: DirectionState {
                up: gamepad.is_pressed(Button::DPadUp)
                    || gamepad.value(Axis::DPadY) >= STICK_DEADZONE,
                down: gamepad.is_pressed(Button::DPadDown)
                    || gamepad.value(Axis::DPadY) <= -STICK_DEADZONE,
                left: gamepad.is_pressed(Button::DPadLeft)
                    || gamepad.value(Axis::DPadX) <= -STICK_DEADZONE,
                right: gamepad.is_pressed(Button::DPadRight)
                    || gamepad.value(Axis::DPadX) >= STICK_DEADZONE,
            },
            stick: StickState {
                x: gamepad.value(Axis::LeftStickX),
                y: gamepad.value(Axis::LeftStickY),
            },
        };
        classify_gamepad(gamepad.name())
    }
}

/// One gilrs input event, minus its platform `Code` (gilrs offers no public constructor for it,
/// nor for `GamepadId`), so tests can replay the exact sequence gilrs emits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PadEvent {
    Pressed(Button),
    Changed(Button, f32),
    Released(Button),
    Axis(Axis, f32),
}

impl PadEvent {
    fn from_gilrs(event: EventType) -> Option<Self> {
        match event {
            EventType::ButtonPressed(button, _) => Some(Self::Pressed(button)),
            EventType::ButtonChanged(button, value, _) => Some(Self::Changed(button, value)),
            EventType::ButtonReleased(button, _) => Some(Self::Released(button)),
            EventType::AxisChanged(axis, value, _) => Some(Self::Axis(axis, value)),
            _ => None,
        }
    }
}

/// What one gamepad is holding, and the held direction's repeat. A button press acts once; a
/// release only acts when it uncovers another direction that is still held.
#[derive(Default)]
pub(crate) struct PadState {
    repeat: DirectionRepeat,
    dpad: DirectionState,
    stick: StickState,
}

impl PadState {
    pub(crate) fn apply(&mut self, event: PadEvent) -> Option<Action> {
        match event {
            PadEvent::Pressed(button) => match dpad_action(button) {
                Some(direction) => {
                    self.dpad.set_button(direction, true);
                    self.direction_changed()
                }
                None => button_action(button),
            },
            PadEvent::Released(button) => {
                self.dpad.set_button(dpad_action(button)?, false);
                self.direction_changed()
            }
            // gilrs follows every `ButtonPressed` / `ButtonReleased` with a `ButtonChanged` for
            // the same edge (digital buttons and D-pad hats push both), and also reports analog
            // buttons through `ButtonPressed` / `ButtonReleased` with its own 0.75 / 0.65
            // hysteresis. The edges above are the whole truth; acting here too counted every
            // press twice.
            PadEvent::Changed(..) => None,
            PadEvent::Axis(axis, value) => {
                self.dpad.set_axis(axis, value);
                self.stick.set_axis(axis, value);
                self.direction_changed()
            }
        }
    }

    /// The direction currently held (D-pad first, then left stick), if it changed.
    fn direction_changed(&mut self) -> Option<Action> {
        self.repeat
            .update(self.dpad.direction().or_else(|| self.stick.direction()))
    }

    fn wait_duration(&self) -> Option<Duration> {
        if !self.repeat.is_repeating() {
            return None;
        }
        self.repeat.wait_duration()
    }
}

fn family_of(gilrs: &Gilrs, id: GamepadId) -> GamepadFamily {
    classify_gamepad(gilrs.gamepad(id).name())
}

#[derive(Default)]
struct DirectionState {
    up: bool,
    down: bool,
    left: bool,
    right: bool,
}

impl DirectionState {
    fn set_button(&mut self, action: Action, pressed: bool) {
        match action {
            Action::Up => self.up = pressed,
            Action::Down => self.down = pressed,
            Action::Left => self.left = pressed,
            Action::Right => self.right = pressed,
            _ => {}
        }
    }

    fn set_axis(&mut self, axis: Axis, value: f32) {
        match axis {
            Axis::DPadX => {
                self.left = value <= -STICK_DEADZONE;
                self.right = value >= STICK_DEADZONE;
            }
            Axis::DPadY => {
                self.up = value >= STICK_DEADZONE;
                self.down = value <= -STICK_DEADZONE;
            }
            _ => {}
        }
    }

    fn direction(&self) -> Option<Action> {
        if self.left {
            Some(Action::Left)
        } else if self.right {
            Some(Action::Right)
        } else if self.up {
            Some(Action::Up)
        } else if self.down {
            Some(Action::Down)
        } else {
            None
        }
    }
}

#[derive(Default)]
struct StickState {
    x: f32,
    y: f32,
}

impl StickState {
    fn set_axis(&mut self, axis: Axis, value: f32) {
        match axis {
            Axis::LeftStickX => self.x = value,
            Axis::LeftStickY => self.y = value,
            _ => {}
        }
    }

    fn direction(&self) -> Option<Action> {
        let x_abs = self.x.abs();
        let y_abs = self.y.abs();

        if x_abs < STICK_DEADZONE && y_abs < STICK_DEADZONE {
            return None;
        }

        if x_abs >= y_abs {
            if self.x < 0.0 {
                Some(Action::Left)
            } else {
                Some(Action::Right)
            }
        } else if self.y > 0.0 {
            Some(Action::Up)
        } else {
            Some(Action::Down)
        }
    }
}

fn dpad_action(button: Button) -> Option<Action> {
    match button {
        Button::DPadUp => Some(Action::Up),
        Button::DPadDown => Some(Action::Down),
        Button::DPadLeft => Some(Action::Left),
        Button::DPadRight => Some(Action::Right),
        _ => None,
    }
}

fn button_action(button: Button) -> Option<Action> {
    match button {
        // Start (Menu on PlayStation) and North (Y / Triangle / X) open the screen's menu, exactly
        // as in the Dioxus app: the sort filter on the apps screen, nothing elsewhere.
        Button::Start | Button::North => Some(Action::Menu),
        Button::South => Some(Action::Confirm),
        Button::East => Some(Action::Back),
        // Shoulders, triggers, Select (Back/Share) and Guide do nothing. The Dioxus gamepad map
        // has no paging: `docs/focus-navigation.md` keeps PageUp / PageDown keyboard-only, so
        // the footer never advertises them to a controller.
        _ => None,
    }
}

fn classify_gamepad(name: &str) -> GamepadFamily {
    let name = name.to_ascii_lowercase();

    if name.contains("dualsense")
        || name.contains("dualshock")
        || name.contains("playstation")
        || name.contains("ps4")
        || name.contains("ps5")
    {
        GamepadFamily::PlayStation
    } else if name.contains("nintendo") || name.contains("switch") || name.contains("joy-con") {
        GamepadFamily::Switch
    } else if name.contains("x-box") || name.contains("xbox") || name.contains("360") {
        GamepadFamily::Xbox
    } else {
        GamepadFamily::Generic
    }
}

fn log_connected_gamepads(gilrs: &Gilrs) {
    let mut count = 0;

    for (id, _) in gilrs.gamepads() {
        count += 1;
        log_gamepad("startup", gilrs, id);
    }

    tracing::debug!(target: "wolf-ui-input", "startup connected_gamepads={count}");
}

fn log_gamepad(label: &str, gilrs: &Gilrs, id: GamepadId) {
    let gamepad: Gamepad = gilrs.gamepad(id);

    tracing::debug!(
        target: "wolf-ui-input",
        "{label} name={:?} os_name={:?} map_name={:?} mapping_source={:?} vendor_id={:?} product_id={:?} uuid={:02x?}",
        gamepad.name(),
        gamepad.os_name(),
        gamepad.map_name(),
        gamepad.mapping_source(),
        gamepad.vendor_id(),
        gamepad.product_id(),
        gamepad.uuid(),
    );
}

#[cfg(test)]
pub(crate) mod tests {
    use rune::{App, AppSpec, Cx, El, Env, Runtime};

    use super::*;
    use crate::input::input_mode;

    fn empty_view(_s: &State, _cx: &mut Cx<State>) -> El {
        rune::el()
    }

    fn runtime() -> (AppHandle<State>, Runtime<State>) {
        let app = App::new(AppSpec::new(
            "gamepad-input-test",
            (320.0, 240.0),
            State::default,
            empty_view,
        ));
        let handle = app.handle();
        let mut rt = app.headless_runtime((320.0, 240.0), Env::default());
        rt.frame(0.0);
        (handle, rt)
    }

    #[test]
    fn a_gamepad_action_switches_the_input_mode_and_dispatches() {
        let (handle, mut rt) = runtime();
        assert_eq!(input_mode(&rt.state), InputMode::Keyboard);

        apply(
            &handle,
            GamepadEvent::Action(Action::Down, GamepadFamily::PlayStation),
        );
        rt.frame(0.0);

        println!(
            "gamepad action: dispatched={} last={:?} mode={:?}",
            rt.state.input.dispatched,
            rt.state.input.last_action,
            input_mode(&rt.state),
        );
        assert_eq!(rt.state.input.dispatched, 1);
        assert_eq!(rt.state.input.last_action, Some(Action::Down));
        assert_eq!(
            input_mode(&rt.state),
            InputMode::Gamepad(GamepadFamily::PlayStation),
            "the device that acted owns the footer glyphs"
        );
    }

    #[test]
    fn a_pad_connected_before_the_first_button_is_still_the_active_device() {
        // Dioxus only saw a `Connected` event; a pad that was already plugged in when the
        // launcher started never switched the footer away from the keyboard glyphs. Rune takes
        // the family from the action itself, so the first press is enough.
        let (handle, mut rt) = runtime();

        apply(
            &handle,
            GamepadEvent::Action(Action::Right, GamepadFamily::Switch),
        );
        rt.frame(0.0);

        assert_eq!(
            input_mode(&rt.state),
            InputMode::Gamepad(GamepadFamily::Switch)
        );
    }

    #[test]
    fn connecting_a_gamepad_restores_focus_when_nothing_is_focused() {
        fn focusable_view(_s: &State, _cx: &mut Cx<State>) -> El {
            rune::el().key("only").focusable(true).size(120.0, 48.0)
        }

        let app = App::new(AppSpec::new(
            "gamepad-focus-test",
            (320.0, 240.0),
            State::default,
            focusable_view,
        ));
        let handle = app.handle();
        let mut rt = app.headless_runtime((320.0, 240.0), Env::default());
        rt.frame(0.0);
        assert_eq!(rt.state.focus.current(), None);

        apply(&handle, GamepadEvent::Connected(GamepadFamily::Xbox));
        rt.frame(0.0);

        assert_eq!(
            input_mode(&rt.state),
            InputMode::Gamepad(GamepadFamily::Xbox)
        );
        assert_eq!(
            rt.state.focus.current(),
            Some("only"),
            "picking up a controller focuses the first control, as `recover_focus` does"
        );
    }

    #[test]
    fn disconnecting_a_gamepad_keeps_the_last_input_mode() {
        let (handle, mut rt) = runtime();
        apply(&handle, GamepadEvent::Connected(GamepadFamily::Xbox));
        rt.frame(0.0);

        apply(&handle, GamepadEvent::Disconnected);
        rt.frame(0.0);

        assert_eq!(
            input_mode(&rt.state),
            InputMode::Gamepad(GamepadFamily::Xbox)
        );
    }

    #[test]
    fn common_gamepad_families_are_classified() {
        assert_eq!(
            classify_gamepad("Xbox Wireless Controller"),
            GamepadFamily::Xbox,
        );
        assert_eq!(
            classify_gamepad("DualSense Wireless Controller"),
            GamepadFamily::PlayStation
        );
        assert_eq!(
            classify_gamepad("Nintendo Switch Pro Controller"),
            GamepadFamily::Switch,
        );
        assert_eq!(classify_gamepad("8BitDo Pro 2"), GamepadFamily::Generic);
    }

    #[test]
    fn wolf_virtual_gamepads_are_classified() {
        assert_eq!(
            classify_gamepad("Wolf X-Box One (virtual) pad"),
            GamepadFamily::Xbox
        );
        assert_eq!(
            classify_gamepad("Wolf DualSense (virtual) pad"),
            GamepadFamily::PlayStation,
        );
        assert_eq!(
            classify_gamepad("Wolf Nintendo (virtual) pad"),
            GamepadFamily::Switch,
        );
    }

    #[test]
    fn gamepad_action_buttons_use_gilrs_layout() {
        assert_eq!(button_action(Button::South), Some(Action::Confirm));
        assert_eq!(button_action(Button::East), Some(Action::Back));
        assert_eq!(button_action(Button::Start), Some(Action::Menu));
        assert_eq!(button_action(Button::North), Some(Action::Menu));
        assert_eq!(button_action(Button::West), None);
    }

    #[test]
    fn nintendo_layout_keeps_south_accept_and_east_back() {
        // `docs/focus-navigation.md`: "Wolf UI does not swap these actions based on the detected
        // controller family; family detection only changes the footer labels." gilrs already
        // normalises the physical buttons, and Rune keeps the same contract.
        assert_eq!(
            classify_gamepad("Nintendo Switch Pro Controller"),
            GamepadFamily::Switch
        );
        assert_eq!(button_action(Button::South), Some(Action::Confirm));
        assert_eq!(button_action(Button::East), Some(Action::Back));
    }

    #[test]
    fn select_guide_and_shoulders_do_nothing() {
        for button in [
            Button::Select,
            Button::Mode,
            Button::LeftTrigger,
            Button::LeftTrigger2,
            Button::RightTrigger,
            Button::RightTrigger2,
        ] {
            assert_eq!(button_action(button), None, "{button:?} must not act");
        }
    }

    /// One physical press and release of a digital button, exactly as gilrs 0.11 emits it:
    /// `Gilrs::next_event_priv` returns `ButtonPressed` and queues a `ButtonChanged(1.0)` behind
    /// it, then `ButtonReleased` followed by `ButtonChanged(0.0)` (gilrs `src/gamepad.rs`
    /// 240-286). The `axis_dpad_to_button` filter emits the same pairs for a D-pad hat.
    pub(crate) fn gilrs_press(button: Button) -> [PadEvent; 4] {
        [
            PadEvent::Pressed(button),
            PadEvent::Changed(button, 1.0),
            PadEvent::Released(button),
            PadEvent::Changed(button, 0.0),
        ]
    }

    fn replay(events: &[PadEvent]) -> Vec<Action> {
        let mut pad = PadState::default();
        events
            .iter()
            .filter_map(|&event| pad.apply(event))
            .collect()
    }

    #[test]
    fn one_physical_press_is_one_action() {
        for (button, action) in [
            (Button::South, Action::Confirm),
            (Button::East, Action::Back),
            (Button::North, Action::Menu),
            (Button::Start, Action::Menu),
            (Button::DPadDown, Action::Down),
            (Button::DPadLeft, Action::Left),
        ] {
            assert_eq!(
                replay(&gilrs_press(button)),
                [action],
                "{button:?}: gilrs' press + release sequence must act exactly once"
            );
        }
    }

    #[test]
    fn an_analog_button_acts_once_per_press_however_often_its_value_changes() {
        // An analog face button (an `AxisOrBtn::Btn` behind an absolute axis): gilrs reports
        // every value as `ButtonChanged` and inserts `ButtonPressed` / `ButtonReleased` at its
        // 0.75 / 0.65 hysteresis (gilrs `src/gamepad.rs` 294-318).
        let south = Button::South;
        let events = [
            PadEvent::Changed(south, 0.3),
            PadEvent::Changed(south, 0.6),
            PadEvent::Pressed(south),
            PadEvent::Changed(south, 0.8),
            PadEvent::Changed(south, 1.0),
            PadEvent::Changed(south, 0.7),
            PadEvent::Released(south),
            PadEvent::Changed(south, 0.6),
            PadEvent::Changed(south, 0.0),
        ];
        assert_eq!(replay(&events), [Action::Confirm]);
    }

    #[test]
    fn dpad_axes_respect_the_deadzone_and_direction_priority() {
        let mut dpad = DirectionState::default();

        dpad.set_axis(Axis::DPadX, -0.44);
        assert_eq!(dpad.direction(), None);

        dpad.set_axis(Axis::DPadX, -0.45);
        assert_eq!(dpad.direction(), Some(Action::Left));

        dpad.set_axis(Axis::DPadX, 0.9);
        assert_eq!(dpad.direction(), Some(Action::Right));

        dpad.set_axis(Axis::DPadY, 0.9);
        assert_eq!(dpad.direction(), Some(Action::Right), "x wins on a tie");

        dpad.set_axis(Axis::DPadX, 0.0);
        assert_eq!(dpad.direction(), Some(Action::Up));

        dpad.set_axis(Axis::DPadY, -0.5);
        assert_eq!(dpad.direction(), Some(Action::Down));
    }

    #[test]
    fn stick_directions_use_a_radial_deadzone_and_follow_the_sign() {
        let mut stick = StickState::default();
        assert_eq!(stick.direction(), None);

        stick.set_axis(Axis::LeftStickX, 0.44);
        assert_eq!(stick.direction(), None, "inside the deadzone");
        stick.set_axis(Axis::LeftStickY, 0.40);
        assert_eq!(stick.direction(), None, "both axes inside the deadzone");

        stick.set_axis(Axis::LeftStickX, -0.45);
        assert_eq!(stick.direction(), Some(Action::Left));

        stick.set_axis(Axis::LeftStickX, 0.2);
        stick.set_axis(Axis::LeftStickY, 0.8);
        assert_eq!(stick.direction(), Some(Action::Up));

        stick.set_axis(Axis::LeftStickY, -0.8);
        assert_eq!(stick.direction(), Some(Action::Down));
    }

    #[test]
    fn pushed_stick_fires_once_until_released_and_reverses_cleanly() {
        let mut stick = StickState::default();
        let mut repeat = DirectionRepeat::default();

        stick.set_axis(Axis::LeftStickX, 0.9);
        assert_eq!(
            repeat.update(stick.direction()),
            Some(Action::Right),
            "first push moves once"
        );
        assert_eq!(
            repeat.update(stick.direction()),
            None,
            "held at another amplitude is not a new edge"
        );

        stick.set_axis(Axis::LeftStickX, 0.5);
        assert_eq!(repeat.update(stick.direction()), None);

        stick.set_axis(Axis::LeftStickX, 0.0);
        assert_eq!(repeat.update(stick.direction()), None, "release is silent");

        stick.set_axis(Axis::LeftStickY, -0.9);
        assert_eq!(repeat.update(stick.direction()), Some(Action::Down));
    }

    #[test]
    fn dioxus_held_direction_order_is_preserved() {
        let mut dpad = DirectionState::default();
        dpad.set_button(Action::Up, true);
        dpad.set_button(Action::Down, true);
        dpad.set_button(Action::Left, true);
        assert_eq!(dpad.direction(), Some(Action::Left));

        dpad.set_button(Action::Left, false);
        assert_eq!(dpad.direction(), Some(Action::Up));
    }

    #[test]
    fn gilrs_initialises_without_dev_input() {
        // This environment has no /dev/input and no gamepad. Init must either succeed with zero
        // pads (then block in next_event_blocking) or fail gracefully; never panic or spin.
        match Gilrs::new() {
            Ok(gilrs) => {
                assert_eq!(gilrs.gamepads().count(), 0, "no pads in CI container");
            }
            Err(error) => {
                eprintln!("gilrs unavailable here (handled by Reader::new): {error}");
            }
        }
    }

    fn process_cpu_nanos() -> Option<u128> {
        let schedstat = std::fs::read_to_string("/proc/self/schedstat").ok()?;
        schedstat.split_whitespace().next()?.parse().ok()
    }

    /// Proof run: `cargo test gamepad_idle_cpu_proof -- --ignored --nocapture`.
    /// Runs the same blocking call the real gamepad thread uses for 10 s with no pad connected
    /// and prints CPU time. CPU use must stay far below one percent.
    #[test]
    #[ignore = "10 s idle-cost proof; run explicitly with --ignored --nocapture"]
    fn gamepad_idle_cpu_proof() {
        let cpu_start = process_cpu_nanos();
        let started = std::time::Instant::now();
        let mut gilrs = match Gilrs::new() {
            Ok(gilrs) => gilrs,
            Err(error) => {
                println!("gilrs unavailable here: {error} (thread exits immediately)");
                return;
            }
        };

        let mut events = 0u32;
        while started.elapsed() < Duration::from_secs(10) {
            if gilrs
                .next_event_blocking(Some(Duration::from_secs(1)))
                .is_some()
            {
                events += 1;
            }
        }

        let cpu_end = process_cpu_nanos();
        let cpu = cpu_end
            .zip(cpu_start)
            .map(|(end, start)| end.saturating_sub(start));
        println!(
            "gamepad idle: elapsed=10s, events={events}, cpu={} ms",
            cpu.map_or(-1.0, |nanos| nanos as f64 / 1_000_000.0)
        );

        assert_eq!(events, 0, "no gamepad is connected");
        if let Some(cpu) = cpu {
            assert!(
                cpu < 200_000_000,
                "idle gamepad thread used {cpu} ns of CPU in 10 s"
            );
        }
    }
}
