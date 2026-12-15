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
pub(crate) mod tests {
    use gilrs::Button;
    use rune::{App, AppSpec, Cx, El, Env, Runtime};
    use wolf_ui_core::input::gamepad::PadEvent;

    use super::*;
    use crate::input::{Action, GamepadFamily, input_mode};

    fn empty_view(_s: &State, _cx: &mut Cx<State>) -> El {
        rune::el()
    }

    fn runtime() -> (AppHandle<State>, Runtime<State>) {
        let app = App::new(AppSpec::new(
            "gamepad-input-test",
            (320.0, 240.0),
            State::default,
            empty_view,
        ));
        let handle = app.handle();
        let mut rt = app.headless_runtime((320.0, 240.0), Env::default());
        rt.frame(0.0);
        (handle, rt)
    }

    #[test]
    fn a_gamepad_action_switches_the_input_mode_and_dispatches() {
        let (handle, mut rt) = runtime();
        assert_eq!(input_mode(&rt.state), InputMode::Keyboard);

        apply(
            &handle,
            GamepadEvent::Action(Action::Down, GamepadFamily::PlayStation),
        );
        rt.frame(0.0);

        assert_eq!(rt.state.input.dispatched, 1);
        assert_eq!(rt.state.input.last_action, Some(Action::Down));
        assert_eq!(
            input_mode(&rt.state),
            InputMode::Gamepad(GamepadFamily::PlayStation),
            "the device that acted owns the footer glyphs"
        );
    }

    #[test]
    fn a_pad_connected_before_the_first_button_is_still_the_active_device() {
        // A pad that was already plugged in when the launcher started sends no `Connected`
        // event, so only its first action can switch the footer away from the keyboard glyphs.
        // Rune takes the family from the action itself, so the first press is enough.
        let (handle, mut rt) = runtime();

        apply(
            &handle,
            GamepadEvent::Action(Action::Right, GamepadFamily::Switch),
        );
        rt.frame(0.0);

        assert_eq!(
            input_mode(&rt.state),
            InputMode::Gamepad(GamepadFamily::Switch)
        );
    }

    #[test]
    fn connecting_a_gamepad_restores_focus_when_nothing_is_focused() {
        fn focusable_view(_s: &State, _cx: &mut Cx<State>) -> El {
            rune::el().key("only").focusable(true).size(120.0, 48.0)
        }

        let app = App::new(AppSpec::new(
            "gamepad-focus-test",
            (320.0, 240.0),
            State::default,
            focusable_view,
        ));
        let handle = app.handle();
        let mut rt = app.headless_runtime((320.0, 240.0), Env::default());
        rt.frame(0.0);
        assert_eq!(rt.state.focus.current(), None);

        apply(&handle, GamepadEvent::Connected(GamepadFamily::Xbox));
        rt.frame(0.0);

        assert_eq!(
            input_mode(&rt.state),
            InputMode::Gamepad(GamepadFamily::Xbox)
        );
        assert_eq!(
            rt.state.focus.current(),
            Some("only"),
            "picking up a controller focuses the first control, as `recover_focus` does"
        );
    }

    #[test]
    fn disconnecting_a_gamepad_keeps_the_last_input_mode() {
        let (handle, mut rt) = runtime();
        apply(&handle, GamepadEvent::Connected(GamepadFamily::Xbox));
        rt.frame(0.0);

        apply(&handle, GamepadEvent::Disconnected);
        rt.frame(0.0);

        assert_eq!(
            input_mode(&rt.state),
            InputMode::Gamepad(GamepadFamily::Xbox)
        );
    }

    /// One physical press and release of a digital button, exactly as gilrs emits it: `Pressed`,
    /// `Changed(1.0)`, `Released`, `Changed(0.0)`. A D-pad hat emits the same pairs.
    pub(crate) fn gilrs_press(button: Button) -> [PadEvent; 4] {
        [
            PadEvent::Pressed(button),
            PadEvent::Changed(button, 1.0),
            PadEvent::Released(button),
            PadEvent::Changed(button, 0.0),
        ]
    }
}
