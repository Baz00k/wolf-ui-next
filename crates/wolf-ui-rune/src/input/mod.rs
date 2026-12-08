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
}

/// The last-used device family. Keyboard until something else is used.
pub fn input_mode(s: &State) -> InputMode {
    s.input.mode
}

pub(crate) fn set_input_mode(s: &mut State, mode: InputMode) -> bool {
    if s.input.mode == mode {
        return false;
    }

    tracing::debug!(target: "wolf-ui-input", "input mode {:?} -> {:?}", s.input.mode, mode);
    s.input.mode = mode;
    true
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

/// Wrap the root view so pointer and touch presses update the input mode, mouse hover moves focus
/// and the mouse's back side button goes back. Wired in main.rs.
pub fn track_root(root: rune::El) -> rune::El {
    root.on_any_press(|s: &mut State, button, point, tx| {
        // Mirror the press's focus into the shared state, like `document.activeElement` in the
        // browser app: screens can then resume navigation from the card the user clicked or
        // tapped without each wiring its own observer.
        crate::focus::refresh_on_press(s, button, point, tx);
        let mode = if point.touch() || tx.touch_tap() {
            InputMode::Touch
        } else {
            InputMode::Pointer
        };
        set_input_mode(s, mode);
    })
    // Hover focus (`pointermove` in `focus-navigation.js`): a mouse shares the one focus state
    // without scrolling, touch and held drags never do.
    .on_pointer_move_local(|s: &mut State, point, tx| crate::focus::hover_at(s, tx, &point))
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

/// Route an action: directions → focus::move_focus, Confirm → focus::activate_focused,
/// Back → screens::on_back. Plays the matching sound when the action did something.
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
        // Menu is screen-owned (the sort filter). Pages scroll the viewport nearest the focused
        // element, like `scrollPage` in the browser app; the apps screen owns its grid step.
        Action::Menu => {
            let handled = crate::screens::apps::focus_filter(s, tx);
            if handled {
                crate::audio::play(s, Sound::Navigate);
            }
            handled
        }
        Action::PageUp | Action::PageDown => {
            let pages = if action == Action::PageUp { -1 } else { 1 };
            // The apps screen owns its grid's page step (its viewport key); every other screen
            // pages the viewport nearest the focused element, like `scrollPage` in the browser.
            let handled = if matches!(s.screen, crate::state::Screen::ProfileApps { .. }) {
                crate::screens::apps::page(s, tx, pages)
            } else {
                crate::focus::page(s, tx, pages)
            };
            if handled {
                crate::audio::play(s, Sound::Navigate);
            }
            handled
        }
    }
}

#[cfg(test)]
mod tests {
    use rune::{App, AppSpec, Cx, El, Env, Key, KeyEvent, Mods, Runtime, col, el, row};

    use super::*;

    fn view(_s: &State, _cx: &mut Cx<State>) -> El {
        rune::el()
    }

    fn root_view(_s: &State, _cx: &mut Cx<State>) -> El {
        track_root(rune::el().size(320.0, 240.0))
    }

    fn runtime() -> Runtime<State> {
        let app = App::new(AppSpec::new(
            "input-test",
            (320.0, 240.0),
            State::default,
            view,
        ))
        .on_key_capture(on_key_capture)
        .on_key_up_capture(on_key_up_capture);
        let mut rt = app.headless_runtime((320.0, 240.0), Env::default());
        rt.frame(0.0);
        rt
    }

    fn root_runtime() -> Runtime<State> {
        let app = App::new(AppSpec::new(
            "input-test-root",
            (320.0, 240.0),
            State::default,
            root_view,
        ))
        .on_key_capture(on_key_capture);
        let mut rt = app.headless_runtime((320.0, 240.0), Env::default());
        rt.frame(0.0);
        rt
    }

    fn press(rt: &mut Runtime<State>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(0.0);
    }

    #[test]
    fn a_key_press_reaches_dispatch() {
        let mut rt = runtime();

        press(&mut rt, Key::Down);

        println!(
            "headless key press: dispatched={} last_action={:?} mode={:?}",
            rt.state.input.dispatched,
            rt.state.input.last_action,
            input_mode(&rt.state),
        );

        assert_eq!(rt.state.input.dispatched, 1);
        assert_eq!(rt.state.input.last_action, Some(Action::Down));
        assert_eq!(input_mode(&rt.state), InputMode::Keyboard);
    }

    #[test]
    fn every_mapped_key_reaches_dispatch() {
        let mut rt = runtime();

        for (key, action) in [
            (Key::Up, Action::Up),
            (Key::Down, Action::Down),
            (Key::Left, Action::Left),
            (Key::Right, Action::Right),
            (Key::Enter, Action::Confirm),
            (Key::Text(" ".into()), Action::Confirm),
            (Key::Escape, Action::Back),
            (Key::PageUp, Action::PageUp),
            (Key::PageDown, Action::PageDown),
        ] {
            let before = rt.state.input.dispatched;
            press(&mut rt, key);
            assert_eq!(rt.state.input.dispatched, before + 1);
            assert_eq!(rt.state.input.last_action, Some(action));
        }
    }

    #[test]
    fn unmapped_keys_are_left_to_rune() {
        let mut rt = runtime();

        press(&mut rt, Key::Tab);
        press(&mut rt, Key::Backspace);
        press(&mut rt, Key::Text("a".into()));

        assert_eq!(rt.state.input.dispatched, 0);
    }

    #[test]
    fn pointer_and_touch_presses_update_the_mode() {
        use rune::TouchPhase;

        let mut rt = root_runtime();
        assert_eq!(input_mode(&rt.state), InputMode::Keyboard);

        rt.pointer_move(40.0, 40.0);
        rt.pointer_down(40.0, 40.0);
        rt.pointer_up(40.0, 40.0);
        rt.frame(0.0);
        assert_eq!(input_mode(&rt.state), InputMode::Pointer);

        press(&mut rt, Key::Down);
        assert_eq!(input_mode(&rt.state), InputMode::Keyboard);

        rt.touch(1, TouchPhase::Started, 40.0, 40.0, 1.0);
        rt.touch(1, TouchPhase::Ended, 40.0, 40.0, 1.02);
        rt.frame(0.0);
        assert_eq!(input_mode(&rt.state), InputMode::Touch);
    }

    #[test]
    fn every_dioxus_key_is_mapped_and_nothing_else_is() {
        // The Dioxus capture map, key for key (`input/provider.rs::keyboard_action_for_key`).
        for (key, action) in [
            (Key::Enter, Some(Action::Confirm)),
            (Key::Text(" ".into()), Some(Action::Confirm)),
            (Key::Text("f".into()), Some(Action::Menu)),
            (Key::Text("F".into()), Some(Action::Menu)),
            (Key::Escape, Some(Action::Back)),
            (Key::Up, Some(Action::Up)),
            (Key::Down, Some(Action::Down)),
            (Key::Left, Some(Action::Left)),
            (Key::Right, Some(Action::Right)),
            (Key::PageUp, Some(Action::PageUp)),
            (Key::PageDown, Some(Action::PageDown)),
            // Everything the browser app left to the page or to the text field.
            (Key::Tab, None),
            (Key::Backspace, None),
            (Key::Delete, None),
            (Key::Home, None),
            (Key::End, None),
            (Key::Insert, None),
            (Key::Text("w".into()), None),
            (Key::Text("a".into()), None),
            (Key::Text("s".into()), None),
            (Key::Text("d".into()), None),
            (Key::Text("1".into()), None),
            (Key::Text("0".into()), None),
            (Key::Text("f ".into()), None),
        ] {
            assert_eq!(keyboard::map_key(&key), action, "{key:?}");
        }
    }

    #[test]
    fn a_repeated_key_does_not_reach_dispatch_twice() {
        let mut rt = runtime();

        rt.repeat_key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        rt.frame(0.0);

        assert_eq!(rt.state.input.dispatched, 0, "auto-repeat is swallowed");
    }

    #[test]
    fn os_auto_repeat_pages_and_sorts_but_never_accepts_or_goes_back() {
        let mut rt = runtime();

        // Holding PageDown keeps scrolling, as the browser app's un-suppressed auto-repeat did.
        rt.repeat_key(KeyEvent {
            key: Key::PageDown,
            mods: Mods::default(),
        });
        rt.frame(0.0);
        assert_eq!(rt.state.input.dispatched, 1);
        assert_eq!(rt.state.input.last_action, Some(Action::PageDown));

        // Holding F keeps re-focusing the sort filter (idempotent, one navigate blip).
        rt.repeat_key(KeyEvent {
            key: Key::Text("f".into()),
            mods: Mods::default(),
        });
        rt.frame(0.0);
        assert_eq!(rt.state.input.dispatched, 2);
        assert_eq!(rt.state.input.last_action, Some(Action::Menu));

        // Holding Escape must not pop several screens, and holding Enter must not launch twice.
        for key in [Key::Escape, Key::Enter] {
            rt.repeat_key(KeyEvent {
                key,
                mods: Mods::default(),
            });
            rt.frame(0.0);
        }
        assert_eq!(
            rt.state.input.dispatched, 2,
            "accept and back are one press, never auto-repeat"
        );

        // Directions repeat on the product schedule owned by the repeat thread, not the OS.
        rt.repeat_key(KeyEvent {
            key: Key::Down,
            mods: Mods::default(),
        });
        rt.frame(0.0);
        assert_eq!(rt.state.input.dispatched, 2);
    }

    #[test]
    fn shift_tab_and_tab_stay_rune_focus_traversal() {
        let mut rt = runtime();

        press(&mut rt, Key::Tab);
        rt.key(KeyEvent {
            key: Key::Tab,
            mods: Mods {
                shift: true,
                ..Mods::default()
            },
        });
        rt.frame(0.0);

        assert_eq!(rt.state.input.dispatched, 0);
    }

    fn two_targets(_s: &State, _cx: &mut Cx<State>) -> El {
        track_root(
            row()
                .size(320.0, 240.0)
                .gap(10.0)
                .child(el().key("a").focusable(true).size(100.0, 100.0))
                .child(el().key("b").focusable(true).size(100.0, 100.0))
                .child(el().key("c").focusable(true).size(100.0, 100.0)),
        )
    }

    fn targets_runtime() -> Runtime<State> {
        let app = App::new(AppSpec::new(
            "input-targets-test",
            (320.0, 240.0),
            State::default,
            two_targets,
        ))
        .on_key_capture(on_key_capture)
        .on_key_up_capture(on_key_up_capture);
        let mut rt = app.headless_runtime((320.0, 240.0), Env::default());
        rt.frame(0.0);
        rt
    }

    #[test]
    fn hovering_focuses_the_element_under_the_pointer() {
        let mut rt = targets_runtime();
        assert_eq!(rt.state.focus.current(), None);

        // "a" spans x 0..100, "b" 110..210, "c" 220..320.
        rt.pointer_move(150.0, 50.0);
        rt.frame(0.0);
        assert_eq!(
            rt.state.focus.current(),
            Some("b"),
            "hover moves the one shared focus state"
        );

        rt.pointer_move(50.0, 50.0);
        rt.frame(0.0);
        assert_eq!(rt.state.focus.current(), Some("a"));

        // A gap between cards keeps the current focus, as `focus-navigation.js` does.
        rt.pointer_move(105.0, 50.0);
        rt.frame(0.0);
        assert_eq!(rt.state.focus.current(), Some("a"));
        assert_eq!(
            input_mode(&rt.state),
            InputMode::Keyboard,
            "hover is not a press"
        );
    }

    #[test]
    fn touch_never_hover_focuses() {
        use rune::TouchPhase;

        let mut rt = targets_runtime();
        rt.pointer_move(150.0, 50.0);
        rt.frame(0.0);
        assert_eq!(rt.state.focus.current(), Some("b"));

        // A touch drag across the row: tap + pan must never move focus like a hover would.
        rt.touch(1, TouchPhase::Started, 150.0, 50.0, 0.0);
        rt.touch(1, TouchPhase::Moved, 50.0, 50.0, 0.02);
        rt.touch(1, TouchPhase::Moved, 50.0, 200.0, 0.04);
        rt.touch(1, TouchPhase::Ended, 50.0, 200.0, 0.06);
        rt.frame(0.0);

        assert_eq!(
            rt.state.focus.current(),
            Some("b"),
            "a finger drag is not a hover"
        );
        assert_eq!(input_mode(&rt.state), InputMode::Touch);
    }

    #[test]
    fn the_mouse_back_button_goes_back_like_escape() {
        let mut rt = targets_runtime();

        rt.button_down(50.0, 50.0, rune::PointerButton::Back);
        rt.button_up(50.0, 50.0, rune::PointerButton::Back);
        rt.frame(0.0);

        assert_eq!(rt.state.input.last_action, Some(Action::Back));
        assert_eq!(rt.state.input.dispatched, 1);
        assert_eq!(input_mode(&rt.state), InputMode::Pointer);

        // Forward and the other extra buttons stay unbound.
        for button in [rune::PointerButton::Forward, rune::PointerButton::Middle] {
            rt.button_down(50.0, 50.0, button);
            rt.button_up(50.0, 50.0, button);
            rt.frame(0.0);
        }
        assert_eq!(rt.state.input.dispatched, 1);
        assert_eq!(rt.state.input.last_action, Some(Action::Back));
    }

    fn scrolling_view(_s: &State, _cx: &mut Cx<State>) -> El {
        track_root(
            col().size(320.0, 240.0).child(
                col()
                    .key("viewport")
                    .size(320.0, 100.0)
                    .scroll(rune::ScrollSpec::default())
                    .child(col().children((0..6).map(|i| {
                        el().key(format!("row-{i}"))
                            .focusable(true)
                            .size(320.0, 60.0)
                    }))),
            ),
        )
    }

    fn scrolling_runtime(name: &'static str) -> Runtime<State> {
        let app = App::new(AppSpec::new(
            name,
            (320.0, 240.0),
            State::default,
            scrolling_view,
        ))
        .on_key_capture(on_key_capture)
        .on_key_up_capture(on_key_up_capture);
        let mut rt = app.headless_runtime((320.0, 240.0), Env::default());
        rt.frame(0.0);
        rt
    }

    fn settle(rt: &mut Runtime<State>) {
        for _ in 0..40 {
            rt.frame(1.0 / 60.0);
        }
    }

    #[test]
    fn the_mouse_wheel_scrolls_without_taking_focus() {
        let mut rt = scrolling_runtime("input-wheel-test");

        // Hover focuses the row under the cursor, which is the shared focus state.
        rt.pointer_move(160.0, 50.0);
        rt.frame(0.0);
        let focused = rt.state.focus.current().map(str::to_owned);
        assert_eq!(focused.as_deref(), Some("row-0"));
        let before = rt.presented("row-0").expect("row drawn").0[1];

        // Wheel down (negative dy), then let Rune's momentum settle.
        rt.wheel_xy(160.0, 50.0, 0.0, -120.0);
        settle(&mut rt);

        let after = rt.presented("row-0").expect("row drawn").0[1];
        assert!(
            after < before - 1.0,
            "the wheel scrolls the viewport under the cursor ({before} -> {after})"
        );
        assert_eq!(
            rt.state.focus.current().map(str::to_owned),
            focused,
            "scrolling never moves focus, so a controller picks up where it left off"
        );
    }

    #[test]
    fn page_keys_scroll_the_focused_elements_viewport() {
        let mut rt = scrolling_runtime("input-page-test");
        rt.pointer_move(160.0, 50.0);
        rt.frame(0.0);
        let before = rt.presented("row-0").expect("row drawn").0[1];

        // PageDown is not the apps screen here, so the generic `scrollPage` path scrolls the
        // viewport nearest the focused row, exactly like the browser app.
        press(&mut rt, Key::PageDown);
        assert_eq!(rt.state.input.last_action, Some(Action::PageDown));
        settle(&mut rt);

        let after = rt.presented("row-0").expect("row drawn").0[1];
        assert!(
            after < before - 1.0,
            "PageDown pages the focused row's viewport ({before} -> {after})"
        );
        assert_eq!(
            rt.state.focus.current(),
            Some("row-0"),
            "paging keeps focus"
        );
    }

    #[test]
    fn a_touch_tap_activates_the_control_under_the_finger() {
        fn view(_s: &State, _cx: &mut Cx<State>) -> El {
            track_root(
                row()
                    .size(320.0, 240.0)
                    .gap(10.0)
                    .child(
                        el().key("a")
                            .focusable(true)
                            .size(100.0, 240.0)
                            .on_press(|s: &mut State| s.input.dispatched += 1),
                    )
                    .child(
                        el().key("b")
                            .focusable(true)
                            .size(100.0, 240.0)
                            .on_press(|s: &mut State| s.input.dispatched += 10),
                    ),
            )
        }

        let app = App::new(AppSpec::new(
            "input-touch-test",
            (320.0, 240.0),
            State::default,
            view,
        ))
        .on_key_capture(on_key_capture);
        let mut rt = app.headless_runtime((320.0, 240.0), Env::default());
        rt.frame(0.0);

        rt.touch(1, rune::TouchPhase::Started, 150.0, 120.0, 0.0);
        rt.touch(1, rune::TouchPhase::Ended, 150.0, 120.0, 0.08);
        rt.frame(0.0);

        assert_eq!(rt.state.input.dispatched, 10, "a tap presses what it hits");
        assert_eq!(input_mode(&rt.state), InputMode::Touch);
        assert_eq!(
            rt.state.focus.current(),
            Some("b"),
            "the tapped control is the shared focus too"
        );
    }

    #[test]
    fn a_finger_drag_scrolls_the_viewport_instead_of_pressing() {
        let mut rt = scrolling_runtime("input-touch-scroll-test");
        let before = rt.presented("row-0").expect("row drawn").0[1];

        // Drag a finger up the list: the content follows it.
        rt.touch(1, rune::TouchPhase::Started, 160.0, 90.0, 0.0);
        rt.touch(1, rune::TouchPhase::Moved, 160.0, 60.0, 0.02);
        rt.touch(1, rune::TouchPhase::Moved, 160.0, 20.0, 0.04);
        rt.touch(1, rune::TouchPhase::Ended, 160.0, 20.0, 0.06);
        settle(&mut rt);

        let after = rt.presented("row-0").expect("row drawn").0[1];
        assert!(
            after < before - 1.0,
            "a finger pan scrolls the viewport ({before} -> {after})"
        );
        assert_eq!(input_mode(&rt.state), InputMode::Touch);
    }

    #[test]
    fn a_click_activates_the_target_and_keeps_the_shared_focus() {
        fn view(_s: &State, _cx: &mut Cx<State>) -> El {
            track_root(
                row()
                    .size(320.0, 240.0)
                    .gap(10.0)
                    .child(
                        el().key("a")
                            .focusable(true)
                            .size(100.0, 100.0)
                            .on_press(|s: &mut State| s.input.dispatched += 1),
                    )
                    .child(
                        el().key("b")
                            .focusable(true)
                            .size(100.0, 100.0)
                            .on_press(|s: &mut State| s.input.dispatched += 10),
                    ),
            )
        }

        let app = App::new(AppSpec::new(
            "input-click-test",
            (320.0, 240.0),
            State::default,
            view,
        ))
        .on_key_capture(on_key_capture);
        let mut rt = app.headless_runtime((320.0, 240.0), Env::default());
        rt.frame(0.0);

        rt.pointer_down(150.0, 50.0);
        rt.pointer_up(150.0, 50.0);
        rt.frame(0.0);

        assert_eq!(rt.state.input.dispatched, 10, "\"b\" was pressed");
        assert_eq!(rt.state.focus.current(), Some("b"));
        assert_eq!(input_mode(&rt.state), InputMode::Pointer);
    }
}
