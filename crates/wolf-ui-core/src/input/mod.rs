//! Input: the actions every device produces, the keymap, gamepad reading, held-direction repeat
//! and which device the user is on.

pub mod gamepad;
pub mod keyboard;
mod repeat;

use crate::focus::NavDirection;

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
    /// Menu button / `Y` / `F`: screen-owned (the apps sort menu).
    Menu,
    PageUp,
    PageDown,
}

impl Action {
    /// The focus direction this action moves in; `None` for the actions that do not move focus.
    #[must_use]
    pub const fn direction(self) -> Option<NavDirection> {
        match self {
            Self::Up => Some(NavDirection::Up),
            Self::Down => Some(NavDirection::Down),
            Self::Left => Some(NavDirection::Left),
            Self::Right => Some(NavDirection::Right),
            _ => None,
        }
    }

    /// Whether holding the key acts again on every OS auto-repeat. Paging and the menu do
    /// (holding PageDown keeps scrolling). Directions repeat on the product schedule instead, and
    /// one-shot actions must not fire again while held: Escape must never pop several screens,
    /// repeating Back is a trap, not a feature.
    const fn keeps_os_repeat(self) -> bool {
        matches!(self, Self::PageUp | Self::PageDown | Self::Menu)
    }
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

/// The device the user is on, and whether the mouse cursor shows.
#[derive(Debug, Default)]
pub struct InputModeState {
    mode: InputMode,
    /// The keyboard or a gamepad drives, so the mouse cursor is hidden until it really moves.
    cursor_hidden: bool,
    /// Where the last mouse move put the pointer (window points). A move to the same point is
    /// not the user moving the mouse.
    pointer_at: Option<(f32, f32)>,
}

impl InputModeState {
    /// The last-used device family. Keyboard until something else is used.
    #[must_use]
    pub const fn current(&self) -> InputMode {
        self.mode
    }

    /// Whether the mouse cursor is hidden because the keyboard or a gamepad drives.
    #[must_use]
    pub const fn cursor_hidden(&self) -> bool {
        self.cursor_hidden
    }

    /// Record the device the user just used. Every keyboard or gamepad action hides the mouse
    /// cursor (even when the mode did not change: a hover in between showed it again); the next
    /// real mouse move shows it ([`Self::pointer_moved`]). Returns whether anything visible
    /// changed.
    pub fn set(&mut self, mode: InputMode) -> bool {
        let hide = matches!(mode, InputMode::Keyboard | InputMode::Gamepad(_));
        let cursor_changed = hide && !self.cursor_hidden;
        if hide {
            self.cursor_hidden = true;
        }
        if self.mode == mode {
            return cursor_changed;
        }

        tracing::debug!(target: "wolf-ui-input", "input mode {:?} -> {:?}", self.mode, mode);
        self.mode = mode;
        true
    }

    /// A pointer moved to `at` (window points). Returns whether it hovers: a real mouse move
    /// shows the cursor again and focuses the control under it. Touch never hovers, and a move to
    /// the point the pointer already was is synthetic (the windowing layer re-reporting a still
    /// pointer), so it neither shows the cursor nor takes focus from the keyboard.
    pub fn pointer_moved(&mut self, at: (f32, f32), touch: bool) -> bool {
        if touch {
            return false;
        }
        if self.pointer_at.replace(at) == Some(at) {
            return false;
        }
        self.cursor_hidden = false;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_and_gamepad_hide_the_cursor_and_pointer_and_touch_leave_it() {
        let mut state = InputModeState::default();
        assert!(!state.cursor_hidden());

        assert!(
            state.set(InputMode::Keyboard),
            "the cursor hid even though the mode stayed"
        );
        assert!(state.cursor_hidden());
        assert!(!state.set(InputMode::Keyboard), "nothing visible changed");

        assert!(state.set(InputMode::Pointer));
        assert_eq!(state.current(), InputMode::Pointer);
        assert!(
            state.cursor_hidden(),
            "a press does not show the cursor, a real move does"
        );

        assert!(state.pointer_moved((10.0, 10.0), false));
        assert!(!state.cursor_hidden());
        assert!(state.set(InputMode::Gamepad(GamepadFamily::Xbox)));
        assert!(state.cursor_hidden());

        assert!(state.set(InputMode::Touch));
        assert_eq!(state.current(), InputMode::Touch);
    }

    #[test]
    fn only_a_real_mouse_move_hovers_and_shows_the_cursor() {
        let mut state = InputModeState::default();
        assert!(state.pointer_moved((10.0, 10.0), false));

        state.set(InputMode::Keyboard);
        assert!(
            !state.pointer_moved((10.0, 10.0), false),
            "a zero-distance move is not the mouse"
        );
        assert!(state.cursor_hidden());

        assert!(
            !state.pointer_moved((50.0, 10.0), true),
            "touch never hovers"
        );
        assert!(state.cursor_hidden());

        assert!(state.pointer_moved((14.0, 10.0), false));
        assert!(!state.cursor_hidden());
    }
}
