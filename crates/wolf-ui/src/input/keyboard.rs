//! Rune's keys into the product keymap, and the keyboard repeat worker's thread.
//!
//! The window-wide capture hook and its release hook both convert through [`core_key`]. The
//! first press dispatches immediately; the worker thread runs
//! [`wolf_ui_core::input::keyboard::run_repeat`] and posts each repeat back to the UI thread.

use std::sync::mpsc;
use std::thread;

use rune::AppHandle;
use wolf_ui_core::input::keyboard::{Key, RepeatEvent, run_repeat};

use crate::input::{Action, dispatch};
use crate::state::State;

/// The product keymap's view of a Rune key.
pub(crate) fn core_key(key: &rune::Key) -> Key<'_> {
    match key {
        rune::Key::Enter => Key::Enter,
        rune::Key::Escape => Key::Escape,
        rune::Key::Up => Key::Up,
        rune::Key::Down => Key::Down,
        rune::Key::Left => Key::Left,
        rune::Key::Right => Key::Right,
        rune::Key::PageUp => Key::PageUp,
        rune::Key::PageDown => Key::PageDown,
        rune::Key::Text(value) => Key::Text(value),
        _ => Key::Other,
    }
}

/// Spawns the keyboard repeat worker.
pub(crate) fn spawn_repeat(handle: AppHandle<State>) -> mpsc::Sender<RepeatEvent> {
    let (sender, receiver) = mpsc::channel();

    if let Err(error) = thread::Builder::new()
        .name("wolf-key-repeat".to_owned())
        .spawn(move || run_repeat(receiver, |action| dispatch_later(&handle, action)))
    {
        tracing::warn!(target: "wolf-ui-input", "failed to spawn keyboard repeat thread: {error}");
    }

    sender
}

fn dispatch_later(handle: &AppHandle<State>, action: Action) {
    handle.update_if(move |s, tx| dispatch(s, tx, action));
}
