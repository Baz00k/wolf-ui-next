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
pub fn map_key(key: Key<'_>) -> Option<Action> {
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

/// The keyboard repeat worker's loop: run it on its own thread. It sleeps in
/// `recv`/`recv_timeout` and wakes only for a key event or the next repeat deadline, never on a
/// fixed tick. `act` receives each repeated (or uncovered) direction; the loop ends when every
/// sender is dropped.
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

    fn direction(action: Action) -> Option<Action> {
        let mut directions = HeldDirections::default();
        directions.set(action, true);
        let held = directions.direction();
        directions.set(action, false);
        assert_eq!(directions.direction(), None);
        held
    }

    #[test]
    fn a_held_direction_wins_over_the_others_in_product_order() {
        assert_eq!(direction(Action::Right), Some(Action::Right));

        let mut directions = HeldDirections::default();
        directions.set(Action::Right, true);
        directions.set(Action::Up, true);
        assert_eq!(directions.direction(), Some(Action::Right));
        directions.set(Action::Right, false);
        assert_eq!(directions.direction(), Some(Action::Up));
    }

    #[test]
    fn every_navigation_key_is_mapped_and_nothing_else_is() {
        // The capture map, key for key.
        for (key, action) in [
            (Key::Enter, Some(Action::Confirm)),
            (Key::Text(" "), Some(Action::Confirm)),
            (Key::Text("f"), Some(Action::Menu)),
            (Key::Text("F"), Some(Action::Menu)),
            (Key::Escape, Some(Action::Back)),
            (Key::Up, Some(Action::Up)),
            (Key::Down, Some(Action::Down)),
            (Key::Left, Some(Action::Left)),
            (Key::Right, Some(Action::Right)),
            (Key::PageUp, Some(Action::PageUp)),
            (Key::PageDown, Some(Action::PageDown)),
            // Everything left to the framework or to the text field.
            (Key::Other, None),
            (Key::Text("w"), None),
            (Key::Text("a"), None),
            (Key::Text("s"), None),
            (Key::Text("d"), None),
            (Key::Text("1"), None),
            (Key::Text("0"), None),
            (Key::Text("f "), None),
        ] {
            assert_eq!(map_key(key), action, "{key:?}");
        }
    }

    #[test]
    fn only_paging_and_the_menu_keep_os_repeat() {
        // Holding PageDown keeps scrolling; holding F keeps re-focusing the sort filter.
        assert_eq!(
            key_pressed(Key::PageDown, false, true),
            KeyPress::Act(Action::PageDown)
        );
        assert_eq!(
            key_pressed(Key::PageUp, false, true),
            KeyPress::Act(Action::PageUp)
        );
        assert_eq!(
            key_pressed(Key::Text("f"), false, true),
            KeyPress::Act(Action::Menu)
        );

        // Holding Escape must not pop several screens, and holding Enter must not launch twice.
        // Directions repeat on the product schedule owned by the repeat thread, not the OS.
        for key in [Key::Escape, Key::Enter, Key::Text(" "), Key::Down] {
            assert_eq!(
                key_pressed(key, false, true),
                KeyPress::Swallowed,
                "{key:?}"
            );
        }
        assert_eq!(
            key_pressed(Key::Down, false, false),
            KeyPress::Act(Action::Down)
        );

        assert_eq!(
            key_pressed(Key::Other, false, true),
            KeyPress::Ignored,
            "an unmapped repeat stays with the framework"
        );
    }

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
