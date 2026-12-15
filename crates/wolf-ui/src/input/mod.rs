//! Input: Rune's keyboard, pointer and touch events and the gamepad reader's events, applied to
//! `State` through the decisions in [`wolf_ui_core::input`].

mod gamepad;
mod keyboard;

use std::sync::mpsc;

use rune::{AppHandle, KeyEvent, Tx};
use wolf_ui_core::input::InputModeState;
use wolf_ui_core::input::keyboard::{KeyPress, RepeatEvent};

use crate::audio::Sound;
use crate::state::State;

#[cfg(test)]
pub(crate) use gamepad::{apply as apply_gamepad, tests::gilrs_press};
#[cfg(test)]
pub(crate) use wolf_ui_core::input::gamepad::{GamepadEvent, PadState};
pub use wolf_ui_core::input::{Action, GamepadFamily, InputMode};

#[derive(Default)]
pub struct InputState {
    mode: InputModeState,
    /// The last action that reached [`dispatch`], for tests and diagnostics.
    pub last_action: Option<Action>,
    /// How many actions reached [`dispatch`], for tests and diagnostics.
    pub dispatched: u64,
    /// Keyboard repeat worker; `None` headless or before `start_services`.
    repeat: Option<mpsc::Sender<RepeatEvent>>,
}

/// The last-used device family. Keyboard until something else is used.
pub fn input_mode(s: &State) -> InputMode {
    s.input.mode.current()
}

/// Record the device the user just used ([`InputModeState::set`]): a keyboard or gamepad action
/// hides the mouse cursor until the next real mouse move ([`pointer_moved`]). Returns whether
/// anything visible changed.
pub(crate) fn set_input_mode(s: &mut State, mode: InputMode) -> bool {
    s.input.mode.set(mode)
}

/// The mouse cursor for the root view `root`: the hand over controls (`not-allowed` over disabled
/// ones) while the mouse is in use, and [`rune::Cursor::Hidden`] everywhere while the keyboard or
/// a gamepad drives. Rune resolves the control cursors (`press_cursor`, `disabled_cursor`) before
/// an ancestor's explicit cursor, so they are left unset while hidden; every element then
/// inherits the root's.
pub fn pointer_cursor(s: &State, cx: &mut rune::Cx<State>, root: rune::El) -> rune::El {
    if s.input.mode.cursor_hidden() {
        return root.cursor(rune::Cursor::Hidden);
    }
    cx.press_cursor(rune::Cursor::Pointer);
    cx.disabled_cursor(rune::Cursor::NotAllowed);
    root
}

/// A mouse move over the window: show the cursor again and let hover focus the control under it.
/// Touch never hovers, and a move to the point the pointer already was is synthetic: Wayland
/// compositors re-send pointer enter/motion after a cursor image change (un-hiding at once would
/// steal focus from the keyboard), and Rune re-reports a still pointer when layout moves under it
/// (a keyboard scroll must not take focus).
pub(crate) fn pointer_moved(s: &mut State, tx: &mut Tx, p: &rune::PointerEvent) {
    if s.input
        .mode
        .pointer_moved((p.window_x, p.window_y), p.touch())
    {
        crate::focus::hover_at(s, tx, p);
    }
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
    // The synthetic Space/Return `focus::activate_focused` just sent comes back through this
    // hook. Consume its latch and fall through so Rune routes it to the focused control (which
    // presses exactly once). This is an identity match on the key, not a frame-time window: it
    // is never OS auto-repeat (the synthetic key carries no key-up), and two real presses that
    // arrive before the next frame both count.
    if s.focus.take_activation_echo(&key.key) {
        return false;
    }

    // A focused text field keeps every key; Escape still blurs the field through Rune's own
    // handling.
    let press = wolf_ui_core::input::keyboard::key_pressed(
        keyboard::core_key(&key.key),
        tx.text_focused(),
        tx.key_repeat(),
    );
    if press == KeyPress::Ignored {
        return false;
    }

    set_input_mode(s, InputMode::Keyboard);

    // OS auto-repeat is not the product repeat: the swallowed repeats act on the 500/175 ms
    // schedule of the repeat worker (directions) or not at all (one-shot actions).
    let KeyPress::Act(action) = press else {
        return true;
    };

    match action {
        Action::Up | Action::Down | Action::Left | Action::Right => {
            dispatch(s, tx, action);
            if let Some(repeat) = &s.input.repeat {
                // `Pressed` only arms the timer; the move above already happened.
                let _ = repeat.send(RepeatEvent::Pressed(action));
            }
        }
        // `activate_focused` presses the focused control with a synthesised Space/Return. The
        // key we just sent already returned above, so this is always a real Confirm: dispatch it
        // (and let Rune's own press routing handle the echo). A press that only moved focus onto
        // the first control returns false and likewise falls through to Rune.
        Action::Confirm => return dispatch(s, tx, action),
        _ => {
            dispatch(s, tx, action);
        }
    }

    true
}

/// Window-wide key-release hook (wired next to `on_key_capture` in main.rs).
pub fn on_key_up_capture(s: &mut State, key: &KeyEvent, _tx: &mut Tx) -> bool {
    let Some(action) = wolf_ui_core::input::keyboard::key_released(keyboard::core_key(&key.key))
    else {
        return false;
    };

    if let Some(repeat) = &s.input.repeat {
        let _ = repeat.send(RepeatEvent::Released(action));
    }

    true
}

/// A pointer or touch press anywhere: mirror it into the shared focus and the input mode.
fn pointer_pressed(
    s: &mut State,
    _button: rune::PointerButton,
    point: rune::PointerEvent,
    tx: &mut Tx,
) {
    crate::focus::pointer_pressed(s, tx, &point);
    let mode = if point.touch() || tx.touch_tap() {
        InputMode::Touch
    } else {
        InputMode::Pointer
    };
    set_input_mode(s, mode);
}

/// Wrap the root view so pointer and touch presses update the input mode, mouse hover moves focus
/// and the mouse's back side button goes back. Wired in main.rs.
pub fn track_root(root: rune::El) -> rune::El {
    root.on_any_press(pointer_pressed)
        // Hover focus: a mouse shares the one focus state without scrolling; touch and held
        // drags never do.
        .on_pointer_move_local(|s: &mut State, point, tx| pointer_moved(s, tx, &point))
        // The mouse's back side button: same as Escape. Forward and the other extra buttons are
        // left to Rune.
        .on_button(|s: &mut State, button, tx| {
            if button != rune::PointerButton::Back {
                return false;
            }
            set_input_mode(s, InputMode::Pointer);
            dispatch(s, tx, Action::Back)
        })
}

/// Dialog panels forward pointer moves and presses here: a modal layer owns the pointer inside
/// it, so the root's handlers in [`track_root`] do not hear them.
impl crate::ui::dialog::PointerHost for State {
    fn pointer_moved(&mut self, p: rune::PointerEvent, tx: &mut Tx) {
        pointer_moved(self, tx, &p);
    }

    fn pointer_pressed(&mut self, button: rune::PointerButton, p: rune::PointerEvent, tx: &mut Tx) {
        pointer_pressed(self, button, p, tx);
    }

    fn play_sound(&mut self, sound: Sound) {
        crate::audio::play(self, sound);
    }
}

/// Route an action: directions → focus::move_focus, Confirm → focus::activate_focused,
/// Back / Menu / pages → `screens`. Plays the matching sound when the action did something.
pub fn dispatch(s: &mut State, tx: &mut Tx, action: Action) -> bool {
    s.input.last_action = Some(action);
    s.input.dispatched = s.input.dispatched.wrapping_add(1);

    match action {
        Action::Up | Action::Down | Action::Left | Action::Right => {
            let moved = action
                .direction()
                .is_some_and(|direction| crate::focus::move_focus(s, tx, direction));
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
        // Menu and paging are screen-owned (the apps sort filter and grid viewport).
        Action::Menu => {
            let handled = crate::screens::on_menu(s, tx);
            if handled {
                crate::audio::play(s, Sound::Navigate);
            }
            handled
        }
        Action::PageUp | Action::PageDown => {
            let pages = if action == Action::PageUp { -1 } else { 1 };
            let handled = crate::screens::on_page(s, tx, pages);
            if handled {
                crate::audio::play(s, Sound::Navigate);
            }
            handled
        }
    }
}

#[cfg(test)]
mod tests;
