//! Keyboard mapping and held-direction repeat.
//!
//! The first press dispatches immediately; a dedicated thread (blocked on a channel while nothing
//! is held) owns the 500 ms / 175 ms repeat. OS auto-repeat is consumed so the product timings
//! are the only ones the user sees.

use std::sync::mpsc;

use super::Action;
use super::repeat::{DirectionRepeat, HeldDirections};

/// A key, as far as the product keymap cares. The adapter converts the framework's key into
/// this; every key the keymap does not name is [`Key::Other`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key<'a> {
    Enter,
    Escape,
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    /// The text a key types.
    Text(&'a str),
    Other,
}

/// What a key press does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyPress {
    /// Not ours: the key stays with the focused text field or the framework's own handling.
    Ignored,
    /// An OS auto-repeat of a key that does not repeat: consumed, and nothing acts. The keyboard
    /// is still the device in use.
    Swallowed,
    /// The key acts. A direction also arms the product repeat ([`RepeatEvent::Pressed`]).
    Act(Action),
}

/// Decide what a key press does. `text_focused`: a text field has focus, so typing and editing
/// keys belong to it. `os_repeat`: the press is the OS auto-repeating a held key.
#[must_use]
pub fn key_pressed(key: Key<'_>, text_focused: bool, os_repeat: bool) -> KeyPress {
    if text_focused {
        return KeyPress::Ignored;
    }
    let Some(action) = map_key(key) else {
        return KeyPress::Ignored;
    };
    if os_repeat && !action.keeps_os_repeat() {
        return KeyPress::Swallowed;
    }
    KeyPress::Act(action)
}

/// The held direction a key release lets go of, if any; only directions repeat.
#[must_use]
pub fn key_released(key: Key<'_>) -> Option<Action> {
    map_key(key).filter(|action| action.direction().is_some())
}

/// The product keymap. Backspace is deliberately left to text editing; Tab is left to the
/// framework's focus traversal.
#[must_use]
fn map_key(key: Key<'_>) -> Option<Action> {
    match key {
        Key::Enter => Some(Action::Confirm),
        Key::Text(" ") => Some(Action::Confirm),
        Key::Text(value) if value.eq_ignore_ascii_case("f") => Some(Action::Menu),
        Key::Escape => Some(Action::Back),
        Key::Up => Some(Action::Up),
        Key::Down => Some(Action::Down),
        Key::Left => Some(Action::Left),
        Key::Right => Some(Action::Right),
        Key::PageUp => Some(Action::PageUp),
        Key::PageDown => Some(Action::PageDown),
        Key::Text(_) | Key::Other => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepeatEvent {
    /// A direction went down. The press handler already dispatched the initial move.
    Pressed(Action),
    /// A direction came up; may reveal another still-held direction.
    Released(Action),
}

/// Runs the keyboard repeat worker loop on its own thread. It sleeps in `recv`/`recv_timeout`
/// and wakes only for a key event or the next repeat deadline, never on a fixed tick. `act`
/// receives each repeated (or uncovered) direction; the loop ends when every sender is dropped.
pub fn run_repeat(receiver: mpsc::Receiver<RepeatEvent>, mut act: impl FnMut(Action)) {
    let mut repeat = DirectionRepeat::default();
    let mut directions = HeldDirections::default();

    loop {
        match repeat.wait_duration() {
            Some(timeout) => match receiver.recv_timeout(timeout) {
                Ok(event) => handle_repeat_event(event, &mut directions, &mut repeat, &mut act),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            },
            None => match receiver.recv() {
                Ok(event) => handle_repeat_event(event, &mut directions, &mut repeat, &mut act),
                Err(_) => return,
            },
        }

        while let Ok(event) = receiver.try_recv() {
            handle_repeat_event(event, &mut directions, &mut repeat, &mut act);
        }

        if let Some(action) = repeat.tick() {
            act(action);
        }
    }
}

fn handle_repeat_event(
    event: RepeatEvent,
    directions: &mut HeldDirections,
    repeat: &mut DirectionRepeat,
    act: &mut impl FnMut(Action),
) {
    match event {
        // The press handler already dispatched the press; only arm the repeat.
        RepeatEvent::Pressed(action) => {
            directions.set(action, true);
            repeat.update(directions.direction());
        }
        RepeatEvent::Released(action) => {
            directions.set(action, false);
            if let Some(action) = repeat.update(directions.direction()) {
                act(action);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_focused_text_field_keeps_every_key() {
        for key in [
            Key::Enter,
            Key::Escape,
            Key::Down,
            Key::PageDown,
            Key::Text("f"),
        ] {
            assert_eq!(key_pressed(key, true, false), KeyPress::Ignored, "{key:?}");
        }
    }

    #[test]
    fn only_a_released_direction_stops_a_repeat() {
        assert_eq!(key_released(Key::Left), Some(Action::Left));
        assert_eq!(key_released(Key::Down), Some(Action::Down));
        for key in [
            Key::Enter,
            Key::Escape,
            Key::PageDown,
            Key::Text("f"),
            Key::Other,
        ] {
            assert_eq!(key_released(key), None, "{key:?}");
        }
    }
}
