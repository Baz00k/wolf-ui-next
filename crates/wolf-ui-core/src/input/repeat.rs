//! Held-direction key repeat.
//!
//! The first press moves immediately; a held direction repeats after `INITIAL_REPEAT_DELAY`,
//! then every `REPEAT_DELAY`. The desktop timings are the product spec, not the OS auto-repeat.
//!
//! `*_at` variants take the clock so tests are deterministic; the plain ones use `Instant::now()`.

use std::time::{Duration, Instant};

use crate::input::Action;

pub(crate) const INITIAL_REPEAT_DELAY: Duration = Duration::from_millis(500);
pub(crate) const REPEAT_DELAY: Duration = Duration::from_millis(175);

/// The four directions a device is holding, and which one wins when several are held: horizontal
/// before vertical. Shared by the keyboard repeat worker and the gamepad D-pad, so both resolve a
/// held chord the same way.
#[derive(Default)]
pub(crate) struct HeldDirections {
    pub(crate) up: bool,
    pub(crate) down: bool,
    pub(crate) left: bool,
    pub(crate) right: bool,
}

impl HeldDirections {
    /// Record `action` (a direction) going down or up; other actions are ignored.
    pub(crate) fn set(&mut self, action: Action, pressed: bool) {
        match action {
            Action::Up => self.up = pressed,
            Action::Down => self.down = pressed,
            Action::Left => self.left = pressed,
            Action::Right => self.right = pressed,
            _ => {}
        }
    }

    /// The direction that acts while these are held.
    pub(crate) fn direction(&self) -> Option<Action> {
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
pub(crate) struct DirectionRepeat {
    direction: Option<Action>,
    next_repeat: Option<Instant>,
}

impl DirectionRepeat {
    /// Feed the currently held direction. Returns the action when it changed (the initial press
    /// or a new direction while another is still held), `None` when nothing changed.
    pub(crate) fn update(&mut self, direction: Option<Action>) -> Option<Action> {
        self.update_at(Instant::now(), direction)
    }

    pub(crate) fn update_at(&mut self, now: Instant, direction: Option<Action>) -> Option<Action> {
        if self.direction == direction {
            return None;
        }

        self.direction = direction;
        self.next_repeat = direction.map(|_| now + INITIAL_REPEAT_DELAY);
        direction
    }

    /// Returns the next repeat once its deadline has passed, then schedules the following one.
    pub(crate) fn tick(&mut self) -> Option<Action> {
        self.tick_at(Instant::now())
    }

    pub(crate) fn tick_at(&mut self, now: Instant) -> Option<Action> {
        let direction = self.direction?;
        let next_repeat = self.next_repeat?;

        if now < next_repeat {
            return None;
        }

        self.next_repeat = Some(now + REPEAT_DELAY);
        Some(direction)
    }

    /// How long a thread may sleep in `recv_timeout` before the next repeat is due. `None` while
    /// no direction is held, so an idle thread blocks forever instead of polling.
    pub(crate) fn wait_duration(&self) -> Option<Duration> {
        self.wait_duration_at(Instant::now())
    }

    pub(crate) fn wait_duration_at(&self, now: Instant) -> Option<Duration> {
        let next_repeat = self.next_repeat?;
        Some(next_repeat.saturating_duration_since(now))
    }

    pub(crate) fn is_repeating(&self) -> bool {
        self.direction.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_directions_prefer_left_then_right_then_up_then_down() {
        let mut directions = HeldDirections::default();
        for action in [Action::Down, Action::Up, Action::Right, Action::Left] {
            directions.set(action, true);
        }
        for (release, expected) in [
            (Action::Left, Some(Action::Right)),
            (Action::Right, Some(Action::Up)),
            (Action::Up, Some(Action::Down)),
            (Action::Down, None),
        ] {
            directions.set(release, false);
            assert_eq!(
                directions.direction(),
                expected,
                "after releasing {release:?}"
            );
        }
    }

    #[test]
    fn direction_change_fires_once_and_waits_before_repeating() {
        let t0 = Instant::now();
        let mut repeat = DirectionRepeat::default();

        assert_eq!(
            repeat.update_at(t0, Some(Action::Right)),
            Some(Action::Right)
        );
        assert_eq!(repeat.update_at(t0, Some(Action::Right)), None);
        assert_eq!(
            repeat.tick_at(t0),
            None,
            "no repeat inside the initial delay"
        );
        assert_eq!(
            repeat.tick_at(t0 + INITIAL_REPEAT_DELAY - Duration::from_millis(1)),
            None,
        );
        assert_eq!(
            repeat.tick_at(t0 + INITIAL_REPEAT_DELAY),
            Some(Action::Right),
        );
    }

    #[test]
    fn repeats_every_repeat_delay_after_the_initial_one() {
        let t0 = Instant::now();
        let mut repeat = DirectionRepeat::default();
        repeat.update_at(t0, Some(Action::Down));

        let first = t0 + INITIAL_REPEAT_DELAY;
        assert_eq!(repeat.tick_at(first), Some(Action::Down));
        assert_eq!(
            repeat.tick_at(first + REPEAT_DELAY - Duration::from_millis(1)),
            None
        );
        assert_eq!(repeat.tick_at(first + REPEAT_DELAY), Some(Action::Down));
    }

    #[test]
    fn clearing_direction_stops_repeats_until_new_direction() {
        let t0 = Instant::now();
        let mut repeat = DirectionRepeat::default();

        assert_eq!(repeat.update_at(t0, Some(Action::Down)), Some(Action::Down));
        assert_eq!(repeat.update_at(t0, None), None);
        assert!(!repeat.is_repeating());
        assert_eq!(
            repeat.wait_duration_at(t0),
            None,
            "idle wait must block, not poll"
        );
        assert_eq!(
            repeat.tick_at(t0 + INITIAL_REPEAT_DELAY * 10),
            None,
            "a released direction never repeats",
        );
        assert_eq!(
            repeat.update_at(t0 + Duration::from_secs(2), Some(Action::Up)),
            Some(Action::Up),
        );
    }

    #[test]
    fn wait_duration_points_at_the_next_repeat() {
        let t0 = Instant::now();
        let mut repeat = DirectionRepeat::default();
        repeat.update_at(t0, Some(Action::Left));

        assert_eq!(repeat.wait_duration_at(t0), Some(INITIAL_REPEAT_DELAY));
        assert_eq!(
            repeat.wait_duration_at(t0 + Duration::from_millis(100)),
            Some(INITIAL_REPEAT_DELAY - Duration::from_millis(100)),
        );
        assert_eq!(
            repeat.wait_duration_at(t0 + Duration::from_secs(5)),
            Some(Duration::ZERO),
            "an overdue repeat wakes immediately",
        );
    }
}
