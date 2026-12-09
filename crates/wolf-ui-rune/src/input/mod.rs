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
#[cfg(test)]
pub(crate) use gamepad::{GamepadEvent, PadState, apply as apply_gamepad, tests::gilrs_press};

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
    /// The keyboard or a gamepad drives, so the mouse cursor is hidden until it really moves.
    cursor_hidden: bool,
    /// Where the last mouse move put the pointer (window points). A move to the same point is
    /// not the user moving the mouse: compositors re-send pointer enter/motion after the cursor
    /// image changes, and layout changes under a still pointer are no movement either.
    pointer_at: Option<(f32, f32)>,
}

/// The last-used device family. Keyboard until something else is used.
pub fn input_mode(s: &State) -> InputMode {
    s.input.mode
}

/// Record the device the user just used. Every keyboard or gamepad action hides the mouse cursor
/// (even when the mode did not change: a hover in between showed it again); the next real mouse
/// move shows it ([`pointer_moved`]). Returns whether anything visible changed.
pub(crate) fn set_input_mode(s: &mut State, mode: InputMode) -> bool {
    let hide = matches!(mode, InputMode::Keyboard | InputMode::Gamepad(_));
    let cursor_changed = hide && !s.input.cursor_hidden;
    if hide {
        s.input.cursor_hidden = true;
    }
    if s.input.mode == mode {
        return cursor_changed;
    }

    tracing::debug!(target: "wolf-ui-input", "input mode {:?} -> {:?}", s.input.mode, mode);
    s.input.mode = mode;
    true
}

/// The mouse cursor for the root view `root`: the hand over controls (`not-allowed` over disabled
/// ones) while the mouse is in use, and [`rune::Cursor::Hidden`] everywhere while the keyboard or
/// a gamepad drives. Rune resolves the control cursors (`press_cursor`, `disabled_cursor`) before
/// an ancestor's explicit cursor, so they are left unset while hidden; every element then
/// inherits the root's.
pub fn pointer_cursor(s: &State, cx: &mut rune::Cx<State>, root: rune::El) -> rune::El {
    if s.input.cursor_hidden {
        return root.cursor(rune::Cursor::Hidden);
    }
    cx.press_cursor(rune::Cursor::Pointer);
    cx.disabled_cursor(rune::Cursor::NotAllowed);
    root
}

/// A mouse move over the window: show the cursor again and let hover focus the control under it.
///
/// Only real movement counts. Touch never hovers, and a move to the point the pointer already
/// was is synthetic: Wayland compositors re-send pointer enter/motion after a cursor image change
/// (hiding the cursor would otherwise un-hide it at once and steal focus from the keyboard), and
/// Rune re-reports a still pointer when layout moves under it (a keyboard scroll gliding a card
/// under the cursor must not take focus, like the synthetic moves WebKit sends after scrolling).
pub(crate) fn pointer_moved(s: &mut State, tx: &mut Tx, p: &rune::PointerEvent) {
    if p.touch() {
        return;
    }
    let at = (p.window_x, p.window_y);
    if s.input.pointer_at.replace(at) == Some(at) {
        return;
    }
    s.input.cursor_hidden = false;
    crate::focus::hover_at(s, tx, p);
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

/// A pointer or touch press anywhere: mirror it into the shared focus and the input mode.
fn pointer_pressed(
    s: &mut State,
    button: rune::PointerButton,
    point: rune::PointerEvent,
    tx: &mut Tx,
) {
    // Mirror the press's focus into the shared state, like `document.activeElement` in the
    // browser app: screens can then resume navigation from the card the user clicked or tapped
    // without each wiring its own observer.
    crate::focus::refresh_on_press(s, button, point, tx);
    crate::focus::press_at(s, tx, &point);
    let mode = if point.touch() || tx.touch_tap() {
        InputMode::Touch
    } else {
        InputMode::Pointer
    };
    set_input_mode(s, mode);
}

/// Wrap the root view so pointer and touch presses update the input mode, mouse hover moves focus
/// and the mouse's back side button goes back. Wired in main.rs.
pub fn track_root(root: rune::El) -> rune::El {
    root.on_any_press(pointer_pressed)
        // Hover focus (`pointermove` in `focus-navigation.js`): a mouse shares the one focus state
        // without scrolling, touch and held drags never do.
        .on_pointer_move_local(|s: &mut State, point, tx| pointer_moved(s, tx, &point))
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

/// Dialog panels forward pointer moves and presses here: a modal layer owns the pointer inside
/// it, so the root's handlers in [`track_root`] do not hear them.
impl crate::ui::dialog::PointerHost for State {
    fn pointer_moved(&mut self, p: rune::PointerEvent, tx: &mut Tx) {
        pointer_moved(self, tx, &p);
    }

    fn pointer_pressed(&mut self, button: rune::PointerButton, p: rune::PointerEvent, tx: &mut Tx) {
        pointer_pressed(self, button, p, tx);
    }

    fn play_sound(&mut self, sound: Sound) {
        crate::audio::play(self, sound);
    }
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

    /// Two shared buttons under the window-wide input wiring, as the app draws them.
    fn buttons_view(s: &State, cx: &mut Cx<State>) -> El {
        track_root(pointer_cursor(
            s,
            cx,
            row()
                .size(320.0, 240.0)
                .gap(10.0)
                .child(
                    crate::ui::Button::new("One")
                        .key("one")
                        .on_press(|s: &mut State| s.input.dispatched += 100),
                )
                .child(
                    crate::ui::Button::new("Two")
                        .key("two")
                        .on_press(|s: &mut State| s.input.dispatched += 100),
                ),
        ))
    }

    fn buttons_runtime() -> Runtime<State> {
        let app = App::new(AppSpec::new(
            "input-buttons-test",
            (320.0, 240.0),
            State::default,
            buttons_view,
        ))
        .on_key_capture(on_key_capture)
        .on_key_up_capture(on_key_up_capture);
        let mut rt = app.headless_runtime((320.0, 240.0), Env::default());
        rt.frame(0.0);
        rt
    }

    fn shows_focus(rt: &Runtime<State>, key: &str) -> bool {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .is_some_and(|e| e.focused && e.focus_visible)
    }

    /// The hovered look of a shared Button is its keyboard focus look, pixel for pixel. The
    /// wrapper's padding keeps the ring (drawn outside the button) inside the capture.
    #[test]
    fn a_hovered_button_looks_exactly_like_a_focused_one() {
        fn view(_s: &State, _cx: &mut Cx<State>) -> El {
            track_root(
                row().size(320.0, 240.0).child(
                    el().key("wrap").padding(12.0).child(
                        crate::ui::Button::new("Back")
                            .key("button")
                            .variant(crate::ui::ButtonVariant::Outline)
                            .size(crate::ui::ButtonSize::IconLg)
                            .content(el().size(24.0, 24.0).fill(rune::Color::WHITE))
                            .on_press(|_: &mut State| {}),
                    ),
                ),
            )
        }
        let capture = |hovered: bool| {
            let app = App::new(AppSpec::new("look", (320.0, 240.0), State::default, view));
            let mut rt = app.headless_runtime((320.0, 240.0), Env::default());
            rt.frame(0.0);
            if hovered {
                let (x, y) = rt.find("button").expect("button");
                rt.pointer_move(x, y);
            } else {
                rt.pointer_move(300.0, 220.0);
                rt.update(|_, tx| tx.focus("button", true));
            }
            for _ in 0..30 {
                rt.frame(1.0 / 60.0);
            }
            assert!(shows_focus(&rt, "button"));
            rt.capture_subtree_pixels("wrap")
                .expect("rasterizes")
                .rgba()
        };
        assert!(
            capture(false) == capture(true),
            "hovered and keyboard-focused buttons must paint the same pixels"
        );
    }

    /// Item 5: the keyboard hides the mouse cursor everywhere, including over a control whose
    /// cursor is the hand; a synthetic move to the same point (a compositor re-sending pointer
    /// enter after the cursor changed) neither shows it nor takes focus; a real move does both.
    #[test]
    fn the_keyboard_hides_the_cursor_until_the_mouse_really_moves() {
        let mut rt = buttons_runtime();
        let (x, y) = rt.find("one").expect("button");
        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.cursor(),
            rune::Cursor::Pointer,
            "the hand over a control"
        );
        assert!(shows_focus(&rt, "one"));

        press(&mut rt, Key::Right);
        rt.frame(1.0 / 60.0);
        assert!(shows_focus(&rt, "two"), "the keyboard moved focus");
        assert!(rt.state.input.cursor_hidden);
        assert_eq!(
            rt.cursor(),
            rune::Cursor::Hidden,
            "hidden over the hovered button"
        );

        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.cursor(),
            rune::Cursor::Hidden,
            "a zero-distance move is not the mouse"
        );
        assert!(shows_focus(&rt, "two"), "and it does not steal focus back");

        rt.pointer_move(x + 4.0, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.cursor(),
            rune::Cursor::Pointer,
            "a real move shows it again"
        );
        assert!(shows_focus(&rt, "one"), "and hovers the control under it");

        // A gamepad hides it the same way.
        rt.update(|s, tx| {
            set_input_mode(s, InputMode::Gamepad(GamepadFamily::Xbox));
            dispatch(s, tx, Action::Right);
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.cursor(), rune::Cursor::Hidden);
    }

    #[test]
    fn a_mouse_click_keeps_the_hovered_focus_look() {
        let mut rt = buttons_runtime();
        let (x, y) = rt.find("one").expect("button");
        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        assert!(shows_focus(&rt, "one"), "hover shows the focus ring");

        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.input.dispatched, 100, "the click pressed once");
        assert!(
            shows_focus(&rt, "one"),
            "a click on the hovered control keeps the look hover gave it"
        );
    }

    /// Moving the mouse focuses (and repaints) a control but is not an activation: the launcher
    /// must stay silent until the user actually presses something.
    #[test]
    fn hovering_requests_no_ui_sound() {
        let mut rt = buttons_runtime();
        let (x, y) = rt.find("one").expect("button");
        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        assert!(shows_focus(&rt, "one"), "hover moved the focus");
        assert_eq!(
            rt.state.audio.take_requested(),
            Vec::<Sound>::new(),
            "hover is silent"
        );
    }

    /// A pointer press is a Select, exactly like Confirm on a gamepad.
    #[test]
    fn a_mouse_click_requests_one_select() {
        let mut rt = buttons_runtime();
        let (x, y) = rt.find("one").expect("button");
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);

        assert_eq!(rt.state.audio.take_requested(), vec![Sound::Select]);
    }

    /// A disabled control is inert: clicking it must not sound like it did something.
    #[test]
    fn clicking_a_disabled_button_requests_no_sound() {
        fn view(_s: &State, _cx: &mut Cx<State>) -> El {
            track_root(
                row().size(320.0, 240.0).child(
                    crate::ui::Button::new("Off")
                        .key("off")
                        .disabled(true)
                        .build(),
                ),
            )
        }
        let app = App::new(AppSpec::new(
            "disabled-sound-test",
            (320.0, 240.0),
            State::default,
            view,
        ));
        let mut rt = app.headless_runtime((320.0, 240.0), Env::default());
        rt.frame(0.0);
        let (x, y) = rt.find("off").expect("button");
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);

        assert_eq!(rt.state.audio.take_requested(), Vec::<Sound>::new());
    }

    /// Keyboard Confirm still sounds through `dispatch` only; the press handler must not add a
    /// second blip on top of it.
    #[test]
    fn keyboard_confirm_requests_exactly_one_select() {
        let mut rt = buttons_runtime();
        rt.update(|_, tx| tx.focus("one", true));
        rt.frame(1.0 / 60.0);

        press(&mut rt, Key::Enter);
        // `dispatch` sends the control a synthetic Space; let it land.
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);

        assert_eq!(rt.state.audio.take_requested(), vec![Sound::Select]);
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
