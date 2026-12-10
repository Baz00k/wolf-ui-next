//! Headless behaviour tests for the spatial focus system. They drive the `focus-grid` scene's
//! view (`dev::focus_grid`) through Rune's key routing (the same `on_key` path the app uses) and read Rune's focus.

use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};

use crate::state::{Screen, State};

use super::{NavDirection, activate_focused, focus_key, resolve_entry, screen_entered};

/// The demo inside the production root's input tracker, so pointer presses and hover reach focus
/// the way they do in the app.
fn view(s: &State, _cx: &mut rune::Cx<State>) -> rune::El {
    crate::input::track_root(crate::dev::focus_grid::view(s))
}

fn runtime() -> Runtime<State> {
    let mut rt = Runtime::new(State::default(), view, (1000.0, 620.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..30 {
        rt.frame(0.016);
    }
}

fn key(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
}

/// A key press with no frames afterwards, so a glide can be watched frame by frame.
fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
}

fn advance(rt: &mut Runtime<State>, frames: usize) {
    for _ in 0..frames {
        rt.frame(1.0 / 60.0);
    }
}

fn focused(rt: &Runtime<State>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

fn elem(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("element {key:?} missing"))
}

fn focus_on(rt: &mut Runtime<State>, key: &str) {
    let key = key.to_owned();
    rt.update(move |s, tx| focus_key(s, tx, key));
    settle(rt);
}

#[test]
fn starts_focused_on_the_first_focusable() {
    let rt = runtime();
    assert_eq!(focused(&rt).as_deref(), Some("header/profiles"));
}

#[test]
fn down_from_header_lands_on_nearest_card() {
    let mut rt = runtime();
    key(&mut rt, Key::Down);
    assert_eq!(focused(&rt).as_deref(), Some("grid/card-0"));
    assert_eq!(
        rt.state.focus.current(),
        Some("grid/card-0"),
        "views style the same key Rune focused"
    );
}

#[test]
fn right_and_left_walk_one_row_and_stop_at_its_ends() {
    let mut rt = runtime();
    focus_on(&mut rt, "grid/card-0");
    key(&mut rt, Key::Right);
    assert_eq!(focused(&rt).as_deref(), Some("grid/card-1"));
    key(&mut rt, Key::Right);
    assert_eq!(focused(&rt).as_deref(), Some("grid/card-2"));
    key(&mut rt, Key::Right);
    assert_eq!(focused(&rt).as_deref(), Some("grid/card-3"));
    // Edge of the row: no wrap.
    key(&mut rt, Key::Right);
    assert_eq!(focused(&rt).as_deref(), Some("grid/card-3"));
    key(&mut rt, Key::Left);
    assert_eq!(focused(&rt).as_deref(), Some("grid/card-2"));
}

#[test]
fn down_from_row_one_col_three_lands_on_row_two_col_three() {
    let mut rt = runtime();
    focus_on(&mut rt, "grid/card-2");
    let above = elem(&rt, "grid/card-2").rect;
    key(&mut rt, Key::Down);
    let landed = focused(&rt).unwrap();
    assert_eq!(
        landed, "grid/card-6",
        "Down keeps the column, it does not take the next index"
    );
    let below = elem(&rt, &landed).rect;
    assert!(below[1] > above[1], "the card below is lower on screen");
    assert!(
        (below[0] - above[0]).abs() < 1.0,
        "the cards share a column ({:?} vs {:?})",
        above,
        below
    );
}

#[test]
fn up_from_a_card_returns_to_the_header() {
    let mut rt = runtime();
    focus_on(&mut rt, "grid/card-1");
    key(&mut rt, Key::Up);
    assert_eq!(focused(&rt).as_deref(), Some("header/settings"));
}

#[test]
fn down_repeatedly_scrolls_the_focused_card_into_view() {
    let mut rt = runtime();
    focus_on(&mut rt, "grid/card-0");
    let before = rt.presented("grid/card-0").expect("card is drawn").0;
    for _ in 0..3 {
        key(&mut rt, Key::Down);
    }
    assert_eq!(focused(&rt).as_deref(), Some("grid/card-12"));
    settle(&mut rt);

    let viewport = elem(&rt, "demo/scroll").rect;
    let card = rt.presented("grid/card-12").expect("card is drawn").0;
    assert!(
        card[1] >= viewport[1] - 0.5 && card[1] + card[3] <= viewport[1] + viewport[3] + 0.5,
        "focused card {card:?} must sit inside the scroll viewport {viewport:?}"
    );
    let after = rt.presented("grid/card-0").expect("card is drawn").0;
    assert!(
        after[1] < before[1] - 1.0,
        "the content scrolled up (card-0 {before:?} -> {after:?})"
    );
}

#[test]
fn focus_cannot_escape_an_open_modal() {
    let mut rt = runtime();
    rt.update(|s, _| s.dev.focus_grid.dialog = true);
    settle(&mut rt);
    focus_on(&mut rt, "dialog/quit");

    // Everything outside the dialog is inert, so it is not a candidate.
    assert!(
        elem(&rt, "grid/card-0").inert,
        "cards behind the dialog are inert"
    );
    assert!(!elem(&rt, "dialog/keep").inert, "dialog controls stay live");

    for _ in 0..4 {
        key(&mut rt, Key::Down);
        key(&mut rt, Key::Left);
        key(&mut rt, Key::Up);
        let landed = focused(&rt).expect("focus stays somewhere");
        assert!(
            landed == "dialog/quit" || landed == "dialog/keep",
            "focus escaped the modal to {landed:?}"
        );
    }
    key(&mut rt, Key::Right);
    assert_eq!(focused(&rt).as_deref(), Some("dialog/keep"));
    key(&mut rt, Key::Left);
    assert_eq!(focused(&rt).as_deref(), Some("dialog/quit"));
}

#[test]
fn pointer_press_becomes_the_focus_origin() {
    let mut rt = runtime();
    rt.click("grid/card-5");
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("grid/card-5"));
    assert_eq!(
        rt.state.focus.current(),
        Some("grid/card-5"),
        "a click makes the element the styled focus origin too"
    );
    key(&mut rt, Key::Down);
    assert_eq!(
        focused(&rt).as_deref(),
        Some("grid/card-9"),
        "arrow navigation continues from where the pointer focused"
    );
}

#[test]
fn screen_change_restores_the_remembered_card() {
    let mut rt = runtime();
    focus_on(&mut rt, "grid/card-6");

    rt.update(|s, tx| {
        s.screen = Screen::Settings;
        screen_entered(s, tx);
        resolve_entry(s, tx, |_| None);
    });
    settle(&mut rt);
    assert_eq!(
        focused(&rt).as_deref(),
        Some("header/profiles"),
        "a screen without remembered focus starts on its first focusable"
    );

    rt.update(|s, tx| {
        s.screen = Screen::Profiles;
        screen_entered(s, tx);
        resolve_entry(s, tx, |_| None);
    });
    settle(&mut rt);
    assert_eq!(
        focused(&rt).as_deref(),
        Some("grid/card-6"),
        "going back restores the last focused card"
    );
}

#[test]
fn activate_focused_presses_the_focused_card() {
    let mut rt = runtime();
    focus_on(&mut rt, "grid/card-3");
    rt.update(|s, tx| {
        assert!(activate_focused(s, tx));
    });
    settle(&mut rt);
    assert_eq!(
        rt.state.dev.focus_grid.pressed.as_deref(),
        Some("grid/card-3")
    );
}

#[test]
fn no_commit_or_frame_work_when_idle() {
    // Nothing may poll or redraw while the user is not touching the app: a settled runtime
    // reports no drawn frame and no queued work.
    let rt = runtime();
    assert!(
        rt.wake_deadline().is_none(),
        "a settled runtime must not schedule a wake"
    );
}

#[test]
fn reveal_offset_matches_the_js_nearest_rule() {
    // 100-point viewport, 24-point scroll padding, offsets and positions on one axis.
    // Fully inside the padded band: no move.
    assert_eq!(super::reveal_offset(100.0, 130.0, 30.0, 100.0, 24.0), 100.0);
    // Crossing the bottom edge: align the bottom inside the padding.
    assert_eq!(super::reveal_offset(100.0, 300.0, 20.0, 200.0, 0.0), 120.0);
    assert_eq!(super::reveal_offset(100.0, 300.0, 20.0, 200.0, 24.0), 144.0);
    // Crossing the top edge: align the top inside the padding.
    assert_eq!(super::reveal_offset(100.0, 90.0, 20.0, 200.0, 24.0), 66.0);
    // Taller than the visible band and covering it: stay put.
    assert_eq!(
        super::reveal_offset(400.0, 300.0, 500.0, 200.0, 24.0),
        400.0
    );
}

#[test]
fn focus_reveal_glides_for_220ms_instead_of_jumping() {
    let mut rt = runtime();
    focus_on(&mut rt, "grid/card-0");
    key(&mut rt, Key::Down); // row 2 is still visible: no scroll
    let before = rt.presented("grid/card-0").expect("card drawn").0[1];

    press(&mut rt, Key::Down); // row 3 is below the viewport: this starts the reveal
    advance(&mut rt, 1);
    let first = rt.presented("grid/card-0").expect("card drawn").0[1];
    assert!(
        before - first < 60.0,
        "the reveal must glide, not jump (one frame moved {} pt)",
        before - first
    );

    advance(&mut rt, 40);
    let after = rt.presented("grid/card-0").expect("card drawn").0[1];
    assert!(
        before - after > 150.0,
        "it does reach the target ({before} -> {after})"
    );
    let viewport = elem(&rt, "demo/scroll").rect;
    let card = rt.presented("grid/card-8").expect("card drawn").0;
    assert!(
        card[1] >= viewport[1] - 0.5 && card[1] + card[3] <= viewport[1] + viewport[3] + 0.5,
        "the focused card {card:?} lands in the viewport {viewport:?}"
    );
}

#[test]
fn held_direction_retargets_the_reveal_without_jitter() {
    let mut rt = runtime();
    focus_on(&mut rt, "grid/card-0");
    // Three D-pad repeats, one frame apart (60 Hz, faster than a held stick repeat), each
    // asking for the next row. The viewport must keep moving in one direction with small steps,
    // not jump a row per press.
    let mut ys = vec![rt.presented("grid/card-0").expect("card drawn").0[1]];
    for _ in 0..3 {
        press(&mut rt, Key::Down);
        advance(&mut rt, 1);
        ys.push(rt.presented("grid/card-0").expect("card drawn").0[1]);
    }
    for pair in ys.windows(2) {
        let step = pair[0] - pair[1];
        assert!(
            step > -1.0 && step < 80.0,
            "no single repeat may jump the content ({ys:?})"
        );
    }
    assert!(
        ys.last().unwrap() < ys.first().unwrap(),
        "the content moves up ({ys:?})"
    );
}

#[test]
fn a_settled_reveal_costs_no_frames() {
    let mut rt = runtime();
    focus_on(&mut rt, "grid/card-0");
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Down);
    advance(&mut rt, 60);
    assert!(
        rt.wake_deadline().is_none(),
        "the scroll spring must settle without a wake"
    );
    for i in 0..60 {
        assert!(
            !rt.frame(1.0 / 60.0),
            "idle frame {i} after a reveal draws nothing"
        );
    }
}

#[test]
fn direction_geometry_matches_the_js_engine() {
    // Pure geometry: a card directly below wins over a nearer-on-the-diagonal one.
    let origin = [100.0, 100.0, 200.0, 100.0];
    let below = [100.0, 220.0, 200.0, 100.0];
    let diagonal = [320.0, 212.0, 200.0, 100.0];
    let direct = super::direction_score(
        NavDirection::Down,
        origin,
        below,
        super::MAX_NAVIGATION_ANGLE,
    );
    let side = super::direction_score(
        NavDirection::Down,
        origin,
        diagonal,
        super::MAX_NAVIGATION_ANGLE,
    );
    assert!(direct.is_some(), "straight below is a candidate");
    assert!(
        direct < side || side.is_none(),
        "the aligned card scores better than the sideways one ({direct:?} vs {side:?})"
    );
    assert!(
        super::direction_score(NavDirection::Up, origin, below, super::MAX_NAVIGATION_ANGLE)
            .is_none(),
        "a card below is not an Up candidate"
    );
}

#[test]
fn enter_key_presses_the_focused_card() {
    let mut rt = runtime();
    focus_on(&mut rt, "grid/card-3");
    key(&mut rt, Key::Enter);
    assert_eq!(
        rt.state.dev.focus_grid.pressed.as_deref(),
        Some("grid/card-3")
    );
}

#[test]
fn styled_current_key_follows_focus_and_not_the_stale_snapshot() {
    let mut rt = runtime();
    rt.update(|s, _| s.dev.focus_grid.dialog = true);
    settle(&mut rt);
    focus_on(&mut rt, "dialog/quit");
    key(&mut rt, Key::Right);
    assert_eq!(focused(&rt).as_deref(), Some("dialog/keep"));
    assert_eq!(
        rt.state.focus.current(),
        Some("dialog/keep"),
        "the view styles the same key Rune focused, not the previous frame's"
    );
}

/// A small control above a column of full-width rows: Down lands on the first row and Up from
/// any row in its span reaches the control, even though the rows' centres are far to the side.
/// Centre-only geometry would send Down from the settings header Back button to the second row.
#[test]
fn wide_rows_under_a_small_control_are_straight_ahead() {
    let item = |key: &str, rect: [f32; 4]| super::FocusItem {
        key: key.to_owned(),
        rect,
        area: if key == "back" {
            super::Area::Header
        } else {
            super::Area::Body
        },
        inert: false,
        scroll: None,
        confirm: None,
    };
    let items = [
        item("back", [48.0, 40.0, 64.0, 64.0]),
        item("row-1", [56.0, 232.0, 1024.0, 88.0]),
        item("row-2", [56.0, 321.0, 1024.0, 88.0]),
        item("row-3", [56.0, 410.0, 1024.0, 88.0]),
    ];
    assert_eq!(
        super::nearest(&items, "back", NavDirection::Down, false),
        Some("row-1")
    );
    assert_eq!(
        super::nearest(&items, "row-1", NavDirection::Up, false),
        Some("back")
    );
    assert_eq!(
        super::nearest(&items, "row-2", NavDirection::Down, false),
        Some("row-3")
    );
    assert_eq!(
        super::nearest(&items, "row-3", NavDirection::Down, false),
        None,
        "no wrap at the edge"
    );
}
