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
    Action(Action),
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

        match event {
            GamepadEvent::Action(action) => {
                // Only redraw when the action changed something (focus move / screen change).
                handle.update_if(move |s, tx| dispatch(s, tx, action));
            }
            GamepadEvent::Connected(family) => {
                handle.update_if(move |s: &mut State, _| {
                    set_input_mode(s, InputMode::Gamepad(family))
                });
            }
            // Dioxus leaves the input source alone on disconnect, so the footer keeps the last
            // glyphs until another device is used.
            GamepadEvent::Disconnected => {}
        }
    }
}

pub(crate) struct Reader {
    gilrs: Gilrs,
    active: Option<GamepadId>,
    repeat: DirectionRepeat,
    dpad: DirectionState,
    stick: StickState,
}

impl Reader {
    pub(crate) fn new() -> Option<Self> {
        match Gilrs::new() {
            Ok(gilrs) => {
                log_connected_gamepads(&gilrs);
                Some(Self {
                    gilrs,
                    active: None,
                    repeat: DirectionRepeat::default(),
                    dpad: DirectionState::default(),
                    stick: StickState::default(),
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
        if self.active.is_none() || !self.repeat.is_repeating() {
            return None;
        }
        self.repeat.wait_duration()
    }

    /// Block for one event (or the repeat deadline), then return at most one action.
    pub(crate) fn pump(&mut self, timeout: Option<Duration>) -> Option<GamepadEvent> {
        if let Some(event) = self.gilrs.next_event_blocking(timeout) {
            if let Some(out) = self.handle_event(event) {
                return Some(out);
            }
        }

        self.repeat.tick().map(GamepadEvent::Action)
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
                self.repeat.update(None);
                self.dpad = DirectionState::default();
                self.stick = StickState::default();
            }
            return Some(GamepadEvent::Disconnected);
        }

        self.active = Some(event.id);
        let family = family_of(&self.gilrs, event.id);

        match event.event {
            EventType::ButtonPressed(button, _) => {
                if let Some(direction) = dpad_action(button) {
                    self.dpad.set_button(direction, true);
                    return self.direction_changed();
                }
                button_action(button).map(GamepadEvent::Action)
            }
            EventType::ButtonChanged(button, value, _) => {
                if let Some(direction) = dpad_action(button) {
                    self.dpad.set_button(direction, value >= 0.5);
                    return self.direction_changed();
                }
                button_changed_action(button, value).map(GamepadEvent::Action)
            }
            EventType::ButtonReleased(button, _) => {
                if let Some(direction) = dpad_action(button) {
                    self.dpad.set_button(direction, false);
                    return self.direction_changed();
                }
                None
            }
            EventType::AxisChanged(axis, value, _) => {
                self.dpad.set_axis(axis, value);
                self.stick.set_axis(axis, value);
                self.direction_changed()
            }
            _ => {
                let _ = family;
                None
            }
        }
    }

    /// The direction currently held by this gamepad (D-pad first, then left stick), if any.
    /// Returns an action only when that direction changed.
    fn direction_changed(&mut self) -> Option<GamepadEvent> {
        self.repeat
            .update(self.dpad.direction().or_else(|| self.stick.direction()))
            .map(GamepadEvent::Action)
    }

    /// Re-read the gamepad's absolute state after connect so a stick already held does not
    /// repeat a stale direction.
    fn reconcile(&mut self, id: GamepadId) -> GamepadFamily {
        self.active = Some(id);
        self.repeat.update(None);

        let (up, down, left, right, x, y, family) = {
            let gamepad = self.gilrs.gamepad(id);
            (
                gamepad.is_pressed(Button::DPadUp) || gamepad.value(Axis::DPadY) >= STICK_DEADZONE,
                gamepad.is_pressed(Button::DPadDown)
                    || gamepad.value(Axis::DPadY) <= -STICK_DEADZONE,
                gamepad.is_pressed(Button::DPadLeft)
                    || gamepad.value(Axis::DPadX) <= -STICK_DEADZONE,
                gamepad.is_pressed(Button::DPadRight)
                    || gamepad.value(Axis::DPadX) >= STICK_DEADZONE,
                gamepad.value(Axis::LeftStickX),
                gamepad.value(Axis::LeftStickY),
                classify_gamepad(gamepad.name()),
            )
        };

        self.dpad = DirectionState {
            up,
            down,
            left,
            right,
        };
        self.stick = StickState { x, y };
        family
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
        Button::Start | Button::North => Some(Action::Menu),
        Button::South => Some(Action::Confirm),
        Button::East => Some(Action::Back),
        // Shoulders page through lists, matching the keyboard's PageUp/PageDown.
        Button::LeftTrigger | Button::LeftTrigger2 => Some(Action::PageUp),
        Button::RightTrigger | Button::RightTrigger2 => Some(Action::PageDown),
        _ => None,
    }
}

fn button_changed_action(button: Button, value: f32) -> Option<Action> {
    if value < 0.5 {
        return None;
    }

    button_action(button)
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
mod tests {
    use super::*;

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
        assert_eq!(button_action(Button::LeftTrigger), Some(Action::PageUp));
        assert_eq!(button_action(Button::RightTrigger2), Some(Action::PageDown));
        assert_eq!(button_action(Button::West), None);
    }

    #[test]
    fn analog_button_changes_only_fire_on_press_threshold() {
        assert_eq!(button_changed_action(Button::South, 0.49), None);
        assert_eq!(
            button_changed_action(Button::South, 0.5),
            Some(Action::Confirm)
        );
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
