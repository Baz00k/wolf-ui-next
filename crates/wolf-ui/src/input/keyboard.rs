//! Keyboard mapping and held-direction repeat.
//!
//! `map_key` is shared by the window-wide capture hook and its release hook. The first press
//! dispatches immediately; a dedicated thread (blocked on a channel while nothing is held) owns
//! the 500 ms / 175 ms repeat. OS auto-repeat is consumed so the product timings are the only
//! ones the user sees.

use std::sync::mpsc;
use std::thread;

use rune::{AppHandle, Key};

use crate::input::repeat::{DirectionRepeat, HeldDirections};
use crate::input::{Action, dispatch};
use crate::state::State;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RepeatEvent {
    /// A direction went down. The capture hook already dispatched the initial move.
    Pressed(Action),
    /// A direction came up; may reveal another still-held direction.
    Released(Action),
}

/// The product keymap. Backspace is deliberately left to text editing; Tab is left to Rune's
/// focus traversal.
pub(crate) fn map_key(key: &Key) -> Option<Action> {
    match key {
        Key::Enter => Some(Action::Confirm),
        Key::Text(value) if value.as_str() == " " => Some(Action::Confirm),
        Key::Text(value) if value.eq_ignore_ascii_case("f") => Some(Action::Menu),
        Key::Escape => Some(Action::Back),
        Key::Up => Some(Action::Up),
        Key::Down => Some(Action::Down),
        Key::Left => Some(Action::Left),
        Key::Right => Some(Action::Right),
        Key::PageUp => Some(Action::PageUp),
        Key::PageDown => Some(Action::PageDown),
        _ => None,
    }
}

/// Spawns the keyboard repeat worker. It sleeps in `recv`/`recv_timeout` and wakes only for a
/// key event or the next repeat deadline, never on a fixed tick.
pub(crate) fn spawn_repeat(handle: AppHandle<State>) -> mpsc::Sender<RepeatEvent> {
    let (sender, receiver) = mpsc::channel();

    if let Err(error) = thread::Builder::new()
        .name("wolf-key-repeat".to_owned())
        .spawn(move || run(handle, receiver))
    {
        tracing::warn!(target: "wolf-ui-input", "failed to spawn keyboard repeat thread: {error}");
    }

    sender
}

fn run(handle: AppHandle<State>, receiver: mpsc::Receiver<RepeatEvent>) {
    let mut repeat = DirectionRepeat::default();
    let mut directions = HeldDirections::default();

    loop {
        match repeat.wait_duration() {
            Some(timeout) => match receiver.recv_timeout(timeout) {
                Ok(event) => handle_repeat_event(event, &mut directions, &mut repeat, &handle),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            },
            None => match receiver.recv() {
                Ok(event) => handle_repeat_event(event, &mut directions, &mut repeat, &handle),
                Err(_) => return,
            },
        }

        while let Ok(event) = receiver.try_recv() {
            handle_repeat_event(event, &mut directions, &mut repeat, &handle);
        }

        if let Some(action) = repeat.tick() {
            dispatch_later(&handle, action);
        }
    }
}

fn handle_repeat_event(
    event: RepeatEvent,
    directions: &mut HeldDirections,
    repeat: &mut DirectionRepeat,
    handle: &AppHandle<State>,
) {
    match event {
        // The capture hook already dispatched the press; only arm the repeat.
        RepeatEvent::Pressed(action) => {
            directions.set(action, true);
            repeat.update(directions.direction());
        }
        RepeatEvent::Released(action) => {
            directions.set(action, false);
            if let Some(action) = repeat.update(directions.direction()) {
                dispatch_later(handle, action);
            }
        }
    }
}

fn dispatch_later(handle: &AppHandle<State>, action: Action) {
    handle.update_if(move |s, tx| dispatch(s, tx, action));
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
}
