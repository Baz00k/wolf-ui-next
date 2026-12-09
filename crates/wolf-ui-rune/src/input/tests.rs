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
