//! Input: gamepad (gilrs), keyboard mapping, key repeat, current input mode. OWNER: input agent.
//! Signatures below are a contract — keep them.

mod gamepad;
mod keyboard;
mod repeat;

use std::sync::mpsc;

use rune::{AppHandle, KeyEvent, Tx};

use crate::audio::Sound;
use crate::focus::NavDirection;
use crate::state::State;

pub use gamepad::GamepadFamily;

/// Abstract UI action, produced by every input device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Back,
    /// Menu button / `Y` / `F`: screen-owned (sort menu in the Dioxus app).
    Menu,
    PageUp,
    PageDown,
}

/// Which device the user last touched, so footers can show matching button glyphs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum InputMode {
    #[default]
    Keyboard,
    Pointer,
    Touch,
    Gamepad(GamepadFamily),
}

#[derive(Default)]
pub struct InputState {
    mode: InputMode,
    /// Diagnostics / headless proof: the last action that reached [`dispatch`].
    pub last_action: Option<Action>,
    /// Diagnostics / headless proof: how many actions reached [`dispatch`].
    pub dispatched: u64,
    /// Keyboard repeat worker; `None` headless or before `start_services`.
    repeat: Option<mpsc::Sender<keyboard::RepeatEvent>>,
}

/// The last-used device family. Keyboard until something else is used.
pub fn input_mode(s: &State) -> InputMode {
    s.input.mode
}

pub(crate) fn set_input_mode(s: &mut State, mode: InputMode) -> bool {
    if s.input.mode == mode {
        return false;
    }

    tracing::debug!(target: "wolf-ui-input", "input mode {:?} -> {:?}", s.input.mode, mode);
    s.input.mode = mode;
    true
}

/// Spawn the gamepad reader and the keyboard repeat worker (called once from
/// `state::start_services`).
pub fn start_gamepad(handle: AppHandle<State>) {
    let repeat = keyboard::spawn_repeat(handle.clone());
    handle.update(move |s, _tx| s.input.repeat = Some(repeat));

    if let Err(error) = std::thread::Builder::new()
        .name("wolf-gamepad".to_owned())
        .spawn({
            let handle = handle.clone();
            move || gamepad::run(handle)
        })
    {
        tracing::warn!(target: "wolf-ui-input", "failed to spawn gamepad thread: {error}");
    }
}

/// Window-wide key hook registered in main.rs. Return true when consumed.
pub fn on_key_capture(s: &mut State, key: &KeyEvent, tx: &mut Tx) -> bool {
    // Typing and editing keys belong to a focused text field. Escape still blurs the field
    // through Rune's own handling.
    if tx.text_focused() {
        return false;
    }

    let Some(action) = keyboard::map_key(&key.key) else {
        return false;
    };

    set_input_mode(s, InputMode::Keyboard);

    // OS auto-repeat is not the product repeat: directions repeat on the 500/175 ms schedule and
    // one-shot actions must not fire again while held. Consume, do nothing.
    if tx.key_repeat() {
        return true;
    }

    match action {
        Action::Up | Action::Down | Action::Left | Action::Right => {
            dispatch(s, tx, action);
            if let Some(repeat) = &s.input.repeat {
                // `Pressed` only arms the timer; the move above already happened.
                let _ = repeat.send(keyboard::RepeatEvent::Pressed(action));
            }
        }
        Action::Confirm if s.focus.activation_in_flight(tx.t()) => {
            // This is the Space that `focus::activate_focused` sent to press the focused
            // control, passing the window hook again. Let Rune deliver it to the control; the
            // press happens there (or a screen's own `on_key` swallows it via the same latch).
            return false;
        }
        // `activate_focused` presses the focused control with a synthesised Space/Return. It
        // returns false for that echo (and for a press that only moved focus onto the first
        // control), which must fall through to Rune's own press routing instead of being
        // swallowed here — otherwise Enter/Space/gamepad A never reach a control in the app.
        Action::Confirm => return dispatch(s, tx, action),
        _ => {
            dispatch(s, tx, action);
        }
    }

    true
}

/// Window-wide key-release hook (wired next to `on_key_capture` in main.rs).
pub fn on_key_up_capture(s: &mut State, key: &KeyEvent, _tx: &mut Tx) -> bool {
    let Some(action) = keyboard::map_key(&key.key) else {
        return false;
    };

    if !matches!(
        action,
        Action::Up | Action::Down | Action::Left | Action::Right
    ) {
        return false;
    }

    if let Some(repeat) = &s.input.repeat {
        let _ = repeat.send(keyboard::RepeatEvent::Released(action));
    }

    true
}

/// Wrap the root view so pointer and touch presses update the input mode. Wired in main.rs.
pub fn track_root(root: rune::El) -> rune::El {
    root.on_any_press(|s: &mut State, _button, point, tx| {
        let mode = if point.touch() || tx.touch_tap() {
            InputMode::Touch
        } else {
            InputMode::Pointer
        };
        set_input_mode(s, mode);
    })
}

/// Route an action: directions → focus::move_focus, Confirm → focus::activate_focused,
/// Back → screens::on_back. Plays the matching sound when the action did something.
pub fn dispatch(s: &mut State, tx: &mut Tx, action: Action) -> bool {
    s.input.last_action = Some(action);
    s.input.dispatched = s.input.dispatched.wrapping_add(1);

    match action {
        Action::Up | Action::Down | Action::Left | Action::Right => {
            let direction = match action {
                Action::Up => NavDirection::Up,
                Action::Down => NavDirection::Down,
                Action::Left => NavDirection::Left,
                _ => NavDirection::Right,
            };
            let moved = crate::focus::move_focus(s, tx, direction);
            if moved {
                crate::audio::play(s, Sound::Navigate);
            }
            moved
        }
        Action::Confirm => {
            let activated = crate::focus::activate_focused(s, tx);
            if activated {
                crate::audio::play(s, Sound::Select);
            }
            activated
        }
        Action::Back => {
            let handled = crate::screens::on_back(s, tx);
            if handled {
                crate::audio::play(s, Sound::Back);
            }
            handled
        }
        // Menu and paging are screen-owned; only the apps screen has them (no-ops elsewhere).
        Action::Menu | Action::PageUp | Action::PageDown => {
            let handled = match action {
                Action::Menu => crate::screens::apps::focus_filter(s, tx),
                Action::PageUp => crate::screens::apps::page(s, tx, -1),
                _ => crate::screens::apps::page(s, tx, 1),
            };
            if handled {
                crate::audio::play(s, Sound::Navigate);
            }
            handled
        }
    }
}

#[cfg(test)]
mod tests {
    use rune::{App, AppSpec, Cx, El, Env, Key, KeyEvent, Mods, Runtime};

    use super::*;

    fn view(_s: &State, _cx: &mut Cx<State>) -> El {
        rune::el()
    }

    fn root_view(_s: &State, _cx: &mut Cx<State>) -> El {
        track_root(rune::el().size(320.0, 240.0))
    }

    fn runtime() -> Runtime<State> {
        let app = App::new(AppSpec::new(
            "input-test",
            (320.0, 240.0),
            State::default,
            view,
        ))
        .on_key_capture(on_key_capture)
        .on_key_up_capture(on_key_up_capture);
        let mut rt = app.headless_runtime((320.0, 240.0), Env::default());
        rt.frame(0.0);
        rt
    }

    fn root_runtime() -> Runtime<State> {
        let app = App::new(AppSpec::new(
            "input-test-root",
            (320.0, 240.0),
            State::default,
            root_view,
        ))
        .on_key_capture(on_key_capture);
        let mut rt = app.headless_runtime((320.0, 240.0), Env::default());
        rt.frame(0.0);
        rt
    }

    fn press(rt: &mut Runtime<State>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(0.0);
    }

    #[test]
    fn a_key_press_reaches_dispatch() {
        let mut rt = runtime();

        press(&mut rt, Key::Down);

        println!(
            "headless key press: dispatched={} last_action={:?} mode={:?}",
            rt.state.input.dispatched,
            rt.state.input.last_action,
            input_mode(&rt.state),
        );

        assert_eq!(rt.state.input.dispatched, 1);
        assert_eq!(rt.state.input.last_action, Some(Action::Down));
        assert_eq!(input_mode(&rt.state), InputMode::Keyboard);
    }

    #[test]
    fn every_mapped_key_reaches_dispatch() {
        let mut rt = runtime();

        for (key, action) in [
            (Key::Up, Action::Up),
            (Key::Down, Action::Down),
            (Key::Left, Action::Left),
            (Key::Right, Action::Right),
            (Key::Enter, Action::Confirm),
            (Key::Text(" ".into()), Action::Confirm),
            (Key::Escape, Action::Back),
            (Key::PageUp, Action::PageUp),
            (Key::PageDown, Action::PageDown),
        ] {
            let before = rt.state.input.dispatched;
            press(&mut rt, key);
            assert_eq!(rt.state.input.dispatched, before + 1);
            assert_eq!(rt.state.input.last_action, Some(action));
        }
    }

    #[test]
    fn unmapped_keys_are_left_to_rune() {
        let mut rt = runtime();

        press(&mut rt, Key::Tab);
        press(&mut rt, Key::Backspace);
        press(&mut rt, Key::Text("a".into()));

        assert_eq!(rt.state.input.dispatched, 0);
    }

    #[test]
    fn pointer_and_touch_presses_update_the_mode() {
        use rune::TouchPhase;

        let mut rt = root_runtime();
        assert_eq!(input_mode(&rt.state), InputMode::Keyboard);

        rt.pointer_move(40.0, 40.0);
        rt.pointer_down(40.0, 40.0);
        rt.pointer_up(40.0, 40.0);
        rt.frame(0.0);
        assert_eq!(input_mode(&rt.state), InputMode::Pointer);

        press(&mut rt, Key::Down);
        assert_eq!(input_mode(&rt.state), InputMode::Keyboard);

        rt.touch(1, TouchPhase::Started, 40.0, 40.0, 1.0);
        rt.touch(1, TouchPhase::Ended, 40.0, 40.0, 1.02);
        rt.frame(0.0);
        assert_eq!(input_mode(&rt.state), InputMode::Touch);
    }

    #[test]
    fn a_repeated_key_does_not_reach_dispatch_twice() {
        let mut rt = runtime();

        rt.repeat_key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        rt.frame(0.0);

        assert_eq!(rt.state.input.dispatched, 0, "auto-repeat is swallowed");
    }
}
