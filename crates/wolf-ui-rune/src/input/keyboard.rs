//! Keyboard mapping and held-direction repeat, ported from `wolf-ui/src/input/provider.rs`.
//!
//! `map_key` is the single keymap shared by the window-wide capture hook and its release hook.
//! Directions are dispatched immediately on the first press; a dedicated thread (blocked on a
//! channel whenever nothing is held) owns the 500 ms / 175 ms repeat timing. OS auto-repeat
//! events are consumed and ignored so the product timings are the only ones the user sees.

use std::sync::mpsc;
use std::thread;

use rune::{AppHandle, Key};

use crate::input::repeat::DirectionRepeat;
use crate::input::{Action, dispatch};
use crate::state::State;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RepeatEvent {
    /// A direction went down. The capture hook already dispatched the initial move.
    Pressed(Action),
    /// A direction came up; may reveal another still-held direction.
    Released(Action),
}

/// The product keymap. Backspace is deliberately left to text editing (as in the Dioxus app);
/// Tab is left to Rune's focus traversal.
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

#[derive(Default)]
struct KeyboardDirections {
    up: bool,
    down: bool,
    left: bool,
    right: bool,
}

impl KeyboardDirections {
    fn set(&mut self, action: Action, pressed: bool) {
        match action {
            Action::Up => self.up = pressed,
            Action::Down => self.down = pressed,
            Action::Left => self.left = pressed,
            Action::Right => self.right = pressed,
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
    let mut directions = KeyboardDirections::default();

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
    directions: &mut KeyboardDirections,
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
        let mut directions = KeyboardDirections::default();
        directions.set(action, true);
        let held = directions.direction();
        directions.set(action, false);
        assert_eq!(directions.direction(), None);
        held
    }

    #[test]
    fn arrows_map_to_directions() {
        assert_eq!(map_key(&Key::Up), Some(Action::Up));
        assert_eq!(map_key(&Key::Down), Some(Action::Down));
        assert_eq!(map_key(&Key::Left), Some(Action::Left));
        assert_eq!(map_key(&Key::Right), Some(Action::Right));
    }

    #[test]
    fn confirm_and_back_map_like_the_dioxus_app() {
        assert_eq!(map_key(&Key::Enter), Some(Action::Confirm));
        assert_eq!(map_key(&Key::Text(" ".into())), Some(Action::Confirm));
        assert_eq!(map_key(&Key::Escape), Some(Action::Back));
        assert_eq!(map_key(&Key::Text("f".into())), Some(Action::Menu));
        assert_eq!(map_key(&Key::Text("F".into())), Some(Action::Menu));
    }

    #[test]
    fn page_keys_are_mapped() {
        assert_eq!(map_key(&Key::PageUp), Some(Action::PageUp));
        assert_eq!(map_key(&Key::PageDown), Some(Action::PageDown));
    }

    #[test]
    fn backspace_is_reserved_for_editing() {
        assert_eq!(map_key(&Key::Backspace), None);
        assert_eq!(map_key(&Key::Tab), None, "Tab stays Rune's focus traversal");
    }

    #[test]
    fn a_held_direction_wins_over_the_others_in_product_order() {
        assert_eq!(direction(Action::Right), Some(Action::Right));

        let mut directions = KeyboardDirections::default();
        directions.set(Action::Right, true);
        directions.set(Action::Up, true);
        assert_eq!(directions.direction(), Some(Action::Right));
        directions.set(Action::Right, false);
        assert_eq!(directions.direction(), Some(Action::Up));
    }

    fn process_cpu_nanos() -> Option<u128> {
        let schedstat = std::fs::read_to_string("/proc/self/schedstat").ok()?;
        schedstat.split_whitespace().next()?.parse().ok()
    }

    /// Proof: `cargo test keyboard_repeat_thread_is_idle_when_nothing_is_held -- --ignored --nocapture`.
    ///
    /// The repeat worker blocks in `recv` while no direction is held, so it costs no CPU and wakes
    /// no thread. The Dioxus thread polled every 16 ms whenever a direction was held; this one
    /// sleeps to the exact 500/175 ms deadline and, at rest, sleeps forever.
    #[test]
    #[ignore = "5 s idle-cost proof; run explicitly with --ignored --nocapture"]
    fn keyboard_repeat_thread_is_idle_when_nothing_is_held() {
        use std::time::{Duration, Instant};

        let app = rune::App::new(rune::AppSpec::new(
            "repeat-idle-proof",
            (320.0, 240.0),
            State::default,
            |_s: &State, _cx: &mut rune::Cx<State>| rune::el(),
        ));
        let handle = app.handle();
        let mut rt = app.headless_runtime((320.0, 240.0), rune::Env::default());
        rt.frame(0.0);

        let _tx = spawn_repeat(handle);
        std::thread::sleep(Duration::from_millis(50));

        let cpu_start = process_cpu_nanos();
        let started = Instant::now();
        std::thread::sleep(Duration::from_secs(5));
        let cpu = process_cpu_nanos()
            .zip(cpu_start)
            .map(|(end, start)| end.saturating_sub(start));

        println!(
            "keyboard repeat idle: elapsed={:?}, cpu={} ms",
            started.elapsed(),
            cpu.map_or(-1.0, |nanos| nanos as f64 / 1_000_000.0)
        );
        if let Some(cpu) = cpu {
            assert!(
                cpu < 50_000_000,
                "idle repeat thread used {cpu} ns of CPU in 5 s"
            );
        }
    }
}
