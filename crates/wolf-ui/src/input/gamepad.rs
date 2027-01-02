//! Gamepad events into `State`. The reader itself ([`wolf_ui_core::input::gamepad::run`]) runs on
//! the `wolf-gamepad` thread and posts each event here.

use rune::AppHandle;
use wolf_ui_core::input::gamepad::GamepadEvent;

use crate::input::{InputMode, dispatch, set_input_mode};
use crate::state::State;

/// The gamepad reader thread's body, spawned once by [`super::start_gamepad`]: each event the
/// reader reports is applied on the UI thread.
pub(crate) fn run(handle: AppHandle<State>) {
    wolf_ui_core::input::gamepad::run(|event| apply(&handle, event));
}

/// Apply one reader event on the UI thread.
///
/// Every gamepad action also makes the gamepad the active input mode, and switching to it
/// restores focus if nothing valid is focused. `update_if` only redraws when something changed,
/// so a boundary bump at rest still costs nothing.
pub(crate) fn apply(handle: &AppHandle<State>, event: GamepadEvent) {
    match event {
        GamepadEvent::Action(action, family) => {
            handle.update_if(move |s, tx| {
                let mode_changed = set_input_mode(s, InputMode::Gamepad(family));
                if mode_changed {
                    crate::focus::recover(s, tx);
                }
                let acted = dispatch(s, tx, action);
                mode_changed || acted
            });
        }
        GamepadEvent::Connected(family) => {
            handle.update_if(move |s, tx| {
                let changed = set_input_mode(s, InputMode::Gamepad(family));
                if changed {
                    crate::focus::recover(s, tx);
                }
                changed
            });
        }
        // A disconnect leaves the input mode alone, so the footer keeps the last glyphs until
        // another device is used.
        GamepadEvent::Disconnected => {}
    }
}

#[cfg(test)]
mod tests {
    use rune::Env;

    use super::*;
    use crate::input::{Action, GamepadFamily, input_mode};
    use crate::test_support::{TV, assert_focus, fixture_state, focused, key, settle};

    /// Picking up a controller puts focus back when nothing has it (a click on the background
    /// blurred it), the pad that acts owns the footer glyphs, and unplugging it keeps the last
    /// ones.
    #[test]
    fn a_gamepad_takes_over_focus_and_the_input_mode() {
        let app = crate::app(crate::spec(TV, fixture_state));
        let handle = app.handle();
        let mut rt = app.headless_runtime(TV, Env::new(true, 1.0));
        settle(&mut rt);
        key(&mut rt, rune::Key::Right);
        rt.update(|_, tx| tx.blur());
        settle(&mut rt);
        assert_eq!(focused(&rt), None);
        assert_eq!(input_mode(&rt.state), InputMode::Keyboard);

        apply(&handle, GamepadEvent::Connected(GamepadFamily::Xbox));
        settle(&mut rt);
        let xbox = InputMode::Gamepad(GamepadFamily::Xbox);
        assert_eq!(input_mode(&rt.state), xbox);
        assert_focus(&rt, "profiles/card/bob", "the card that had it");

        let pressed = GamepadEvent::Action(Action::Left, GamepadFamily::PlayStation);
        apply(&handle, pressed);
        settle(&mut rt);
        let playstation = InputMode::Gamepad(GamepadFamily::PlayStation);
        assert_eq!(input_mode(&rt.state), playstation);
        assert_focus(&rt, "profiles/card/alice", "one step left");

        apply(&handle, GamepadEvent::Disconnected);
        settle(&mut rt);
        assert_eq!(input_mode(&rt.state), playstation);
    }
}
