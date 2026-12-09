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
#[cfg(test)]
pub(crate) use gamepad::{GamepadEvent, PadState, apply as apply_gamepad, tests::gilrs_press};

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
    /// The keyboard or a gamepad drives, so the mouse cursor is hidden until it really moves.
    cursor_hidden: bool,
    /// Where the last mouse move put the pointer (window points). A move to the same point is
    /// not the user moving the mouse: compositors re-send pointer enter/motion after the cursor
    /// image changes, and layout changes under a still pointer are no movement either.
    pointer_at: Option<(f32, f32)>,
}

/// The last-used device family. Keyboard until something else is used.
pub fn input_mode(s: &State) -> InputMode {
    s.input.mode
}

/// Record the device the user just used. Every keyboard or gamepad action hides the mouse cursor
/// (even when the mode did not change: a hover in between showed it again); the next real mouse
/// move shows it ([`pointer_moved`]). Returns whether anything visible changed.
pub(crate) fn set_input_mode(s: &mut State, mode: InputMode) -> bool {
    let hide = matches!(mode, InputMode::Keyboard | InputMode::Gamepad(_));
    let cursor_changed = hide && !s.input.cursor_hidden;
    if hide {
        s.input.cursor_hidden = true;
    }
    if s.input.mode == mode {
        return cursor_changed;
    }

    tracing::debug!(target: "wolf-ui-input", "input mode {:?} -> {:?}", s.input.mode, mode);
    s.input.mode = mode;
    true
}

/// The mouse cursor for the root view `root`: the hand over controls (`not-allowed` over disabled
/// ones) while the mouse is in use, and [`rune::Cursor::Hidden`] everywhere while the keyboard or
/// a gamepad drives. Rune resolves the control cursors (`press_cursor`, `disabled_cursor`) before
/// an ancestor's explicit cursor, so they are left unset while hidden; every element then
/// inherits the root's.
pub fn pointer_cursor(s: &State, cx: &mut rune::Cx<State>, root: rune::El) -> rune::El {
    if s.input.cursor_hidden {
        return root.cursor(rune::Cursor::Hidden);
    }
    cx.press_cursor(rune::Cursor::Pointer);
    cx.disabled_cursor(rune::Cursor::NotAllowed);
    root
}

/// A mouse move over the window: show the cursor again and let hover focus the control under it.
///
/// Only real movement counts. Touch never hovers, and a move to the point the pointer already
/// was is synthetic: Wayland compositors re-send pointer enter/motion after a cursor image change
/// (hiding the cursor would otherwise un-hide it at once and steal focus from the keyboard), and
/// Rune re-reports a still pointer when layout moves under it (a keyboard scroll gliding a card
/// under the cursor must not take focus, like the synthetic moves WebKit sends after scrolling).
pub(crate) fn pointer_moved(s: &mut State, tx: &mut Tx, p: &rune::PointerEvent) {
    if p.touch() {
        return;
    }
    let at = (p.window_x, p.window_y);
    if s.input.pointer_at.replace(at) == Some(at) {
        return;
    }
    s.input.cursor_hidden = false;
    crate::focus::hover_at(s, tx, p);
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
    // one-shot actions must not fire again while held. Paging and the menu keep their OS repeat,
    // as the Dioxus capture did (holding PageDown keeps scrolling). Holding Escape never pops
    // several screens: the browser app repeated Cancel, which is a trap, not a feature.
    if tx.key_repeat() && !matches!(action, Action::PageUp | Action::PageDown | Action::Menu) {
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
        // Hover focus (`pointermove` in `focus-navigation.js`): a mouse shares the one focus state
        // without scrolling, touch and held drags never do.
        .on_pointer_move_local(|s: &mut State, point, tx| pointer_moved(s, tx, &point))
        // The mouse's back side button (`MouseButton::Fourth` in the Dioxus `onmouseup`): same as
        // Escape. Forward and the other extra buttons are left to Rune.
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
