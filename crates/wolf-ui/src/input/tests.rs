use std::cell::RefCell;

use rune::{AppSpec, Cx, El, Key, KeyEvent, Mods, Runtime, TouchPhase, col, row};

use super::*;
use crate::test_support::{assert_focus, element, press, settle};
use crate::ui::Button;

const SIZE: (f32, f32) = (320.0, 240.0);

fn button(key: &'static str) -> Button {
    Button::new(key).key(key)
}

thread_local! {
    /// The buttons this test's app pressed, in order.
    static PRESSED: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

fn pressed() -> Vec<&'static str> {
    PRESSED.take()
}

/// Buttons side by side under the window-wide input wiring.
fn buttons(s: &State, cx: &mut Cx<State>) -> El {
    let record = |key| move |_: &mut State| PRESSED.with_borrow_mut(|pressed| pressed.push(key));
    track_root(pointer_cursor(
        s,
        cx,
        row()
            .size(320.0, 240.0)
            .gap(20.0)
            .child(button("one").on_press(record("one")))
            .child(button("two").on_press(record("two")))
            .child(button("off").disabled(true).on_press(record("off"))),
    ))
}

/// More rows than fit.
fn list(_s: &State, _cx: &mut Cx<State>) -> El {
    let rows = ["row-0", "row-1", "row-2", "row-3", "row-4", "row-5"];
    track_root(
        col().size(320.0, 240.0).child(
            col()
                .size(320.0, 100.0)
                .scroll(rune::ScrollSpec::default())
                .child(col().children(rows.map(|key| button(key).on_press(|_: &mut State| {})))),
        ),
    )
}

fn runtime(view: fn(&State, &mut Cx<State>) -> El) -> Runtime<State> {
    let app = crate::app(AppSpec::new("input-test", SIZE, State::default, view));
    let mut rt = app.headless_runtime(SIZE, rune::Env::default());
    settle(&mut rt);
    rt
}

fn center(rt: &Runtime<State>, key: &str) -> (f32, f32) {
    rt.find(key).unwrap_or_else(|| panic!("{key} is on screen"))
}

fn hover(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = center(rt, key);
    rt.pointer_move(x, y);
    settle(rt);
}

#[test]
fn every_mapped_key_reaches_dispatch_and_the_rest_are_left_to_rune() {
    let mut rt = runtime(buttons);
    for (key, action) in [
        (Key::Up, Action::Up),
        (Key::Down, Action::Down),
        (Key::Left, Action::Left),
        (Key::Right, Action::Right),
        (Key::Enter, Action::Confirm),
        (Key::Text(" ".into()), Action::Confirm),
        (Key::Escape, Action::Back),
        (Key::Text("f".into()), Action::Menu),
        (Key::Text("F".into()), Action::Menu),
        (Key::PageUp, Action::PageUp),
        (Key::PageDown, Action::PageDown),
    ] {
        let before = rt.state.input.dispatched;
        press(&mut rt, key);
        settle(&mut rt);
        assert_eq!(rt.state.input.dispatched, before + 1, "{action:?} once");
        assert_eq!(rt.state.input.last_action, Some(action));
    }

    let before = rt.state.input.dispatched;
    for key in [
        Key::Tab,
        Key::Backspace,
        Key::Text("a".into()),
        Key::Text("1".into()),
    ] {
        press(&mut rt, key);
    }
    assert_eq!(rt.state.input.dispatched, before);
}

/// Holding PageDown keeps scrolling and holding F re-focuses the sort filter. Holding Escape must
/// not pop several screens, holding Enter must not launch twice, and directions repeat on the
/// repeat worker's schedule, not the OS's.
#[test]
fn os_auto_repeat_pages_and_sorts_but_never_accepts_moves_or_goes_back() {
    let mut rt = runtime(buttons);
    for (key, acts) in [
        (Key::PageDown, true),
        (Key::Text("f".into()), true),
        (Key::Escape, false),
        (Key::Enter, false),
        (Key::Down, false),
    ] {
        let before = rt.state.input.dispatched;
        rt.repeat_key(KeyEvent {
            key: key.clone(),
            mods: Mods::default(),
        });
        rt.frame(0.0);
        assert_eq!(rt.state.input.dispatched - before, acts as u64, "{key:?}");
    }
}

/// The keyboard hides the mouse cursor everywhere, including over a control whose cursor is the
/// hand; a synthetic move to the same point (a compositor re-sending pointer enter after the
/// cursor changed) neither shows it nor takes focus; a real move does both.
#[test]
fn the_keyboard_hides_the_cursor_until_the_mouse_really_moves() {
    let mut rt = runtime(buttons);
    let (x, y) = center(&rt, "one");
    hover(&mut rt, "one");
    assert_eq!(rt.cursor(), rune::Cursor::Pointer, "the hand");
    assert_focus(&rt, "one", "hovered");

    press(&mut rt, Key::Right);
    settle(&mut rt);
    assert_focus(&rt, "two", "the keyboard moved focus");
    assert_eq!(rt.cursor(), rune::Cursor::Hidden);

    rt.pointer_move(x, y);
    settle(&mut rt);
    assert_eq!(rt.cursor(), rune::Cursor::Hidden);
    assert_focus(&rt, "two", "a zero-distance move is not the mouse");

    rt.pointer_move(x + 4.0, y);
    settle(&mut rt);
    assert_eq!(rt.cursor(), rune::Cursor::Pointer);
    assert_focus(&rt, "one", "a real move hovers");

    // A gamepad hides it the same way.
    rt.update(|s, tx| {
        set_input_mode(s, InputMode::Gamepad(GamepadFamily::Xbox));
        dispatch(s, tx, Action::Right);
    });
    settle(&mut rt);
    assert_eq!(rt.cursor(), rune::Cursor::Hidden);
}

/// Moving the mouse focuses a control silently and is no press; a gap between controls, a
/// disabled control and a move with a button held keep the focus where it is.
#[test]
fn hovering_focuses_the_control_under_the_mouse_without_a_sound() {
    let mut rt = runtime(buttons);
    hover(&mut rt, "one");
    assert_focus(&rt, "one", "hovered");
    assert!(element(&rt, "one").focus_visible);

    let one = element(&rt, "one").rect;
    rt.pointer_move(one[0] + one[2] + 10.0, one[1] + 10.0);
    settle(&mut rt);
    assert_focus(&rt, "one", "a gap");
    hover(&mut rt, "off");
    assert_focus(&rt, "one", "a disabled control");

    assert_eq!(rt.state.audio.take_requested(), Vec::<Sound>::new());
    assert_eq!(input_mode(&rt.state), InputMode::Keyboard);

    let (x, y) = center(&rt, "one");
    rt.pointer_down(x, y);
    hover(&mut rt, "two");
    assert_eq!(rt.state.focus.current(), Some("one"), "a button is held");
}

/// A click and a tap press the control under them once with one Select, make it the shared focus
/// and switch the input mode. A click keeps the ring hovering gave the control; a tap draws none.
#[test]
fn clicks_and_taps_press_once_and_take_the_shared_focus() {
    for (touch, mode) in [(false, InputMode::Pointer), (true, InputMode::Touch)] {
        let mut rt = runtime(buttons);
        let (x, y) = center(&rt, "two");
        if touch {
            rt.touch(1, TouchPhase::Started, x, y, 0.0);
            rt.touch(1, TouchPhase::Ended, x, y, 0.08);
        } else {
            hover(&mut rt, "two");
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
        }
        settle(&mut rt);
        assert_eq!(pressed(), ["two"], "{mode:?}");
        assert_eq!(rt.state.audio.take_requested(), vec![Sound::Select]);
        assert_focus(&rt, "two", "the pressed control");
        assert_eq!(element(&rt, "two").focus_visible, !touch, "{mode:?}");
        assert_eq!(input_mode(&rt.state), mode);
    }
}

#[test]
fn clicking_a_disabled_button_does_nothing_silently() {
    let mut rt = runtime(buttons);
    rt.click("off");
    settle(&mut rt);
    assert!(pressed().is_empty());
    assert_eq!(rt.state.audio.take_requested(), Vec::<Sound>::new());
}

/// Keyboard Confirm sounds through `dispatch` only; the press handler must not add a second blip.
#[test]
fn keyboard_confirm_requests_exactly_one_select() {
    let mut rt = runtime(buttons);
    rt.update(|_, tx| tx.focus("one", true));
    settle(&mut rt);
    press(&mut rt, Key::Enter);
    settle(&mut rt);
    assert_eq!(pressed(), ["one"]);
    assert_eq!(rt.state.audio.take_requested(), vec![Sound::Select]);
}

/// Dragging a finger scrolls: nothing is pressed, and the rows it passes over are not hovered.
#[test]
fn a_finger_drag_scrolls_without_pressing_or_hovering() {
    let mut rt = runtime(list);
    let before = rt.presented("row-0").expect("row drawn").0[1];
    let (_, y) = center(&rt, "row-1");
    for (phase, y, at) in [
        (TouchPhase::Started, y, 0.0),
        (TouchPhase::Moved, y - 30.0, 0.02),
        (TouchPhase::Moved, y - 70.0, 0.04),
        (TouchPhase::Ended, y - 70.0, 0.06),
    ] {
        rt.touch(1, phase, 40.0, y, at);
    }
    settle(&mut rt);
    assert!(rt.presented("row-0").expect("row drawn").0[1] < before - 1.0);
    assert_eq!(rt.state.focus.current(), Some("row-1"), "the touched row");
    assert_eq!(rt.state.audio.take_requested(), Vec::<Sound>::new());
    assert_eq!(input_mode(&rt.state), InputMode::Touch);
}

/// The wheel and PageDown move content under a still mouse, which must not steal focus: a
/// controller picks up where it left off.
#[test]
fn scrolling_keeps_the_focus() {
    type Way = fn(&mut Runtime<State>, (f32, f32));
    let ways: [Way; 2] = [
        |rt, (x, y)| rt.wheel_xy(x, y, 0.0, -120.0),
        |rt, _| press(rt, Key::PageDown),
    ];
    for scroll in ways {
        let mut rt = runtime(list);
        hover(&mut rt, "row-0");
        let at = center(&rt, "row-0");
        let before = rt.presented("row-0").expect("row drawn").0[1];
        scroll(&mut rt, at);
        settle(&mut rt);
        assert!(rt.presented("row-0").expect("row drawn").0[1] < before - 1.0);
        assert_eq!(rt.state.focus.current(), Some("row-0"));
    }
}
