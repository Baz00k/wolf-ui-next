//! The pure focus rules, on plain data.

use super::NavDirection;
use super::scroll::reveal_offset;
use super::search::{Area, nearest};
use super::state::Candidate;
use super::{Control, Navigation, Pointer, PointerFocus, Rect, Viewport};

fn el(key: &'static str, rect: Rect) -> Control<'static> {
    Control {
        key,
        rect,
        area: Area::Body,
        inert: false,
        confirm: None,
        scrolled: [0.0; 2],
        viewport: None,
    }
}

/// Focus on a single screen.
type Focus = super::Focus<()>;

fn store(controls: &[Control<'_>]) -> Focus {
    let mut focus = Focus::default();
    focus.store(controls.iter().copied(), None);
    focus
}

/// A grid of `r<row>c<col>` controls, one row per slice of rects: up to two rows of four.
fn grid(rows: &[&[Rect]]) -> Vec<Control<'static>> {
    const KEYS: [[&str; 4]; 2] = [
        ["r1c1", "r1c2", "r1c3", "r1c4"],
        ["r2c1", "r2c2", "r2c3", "r2c4"],
    ];
    let mut controls = Vec::new();
    for (keys, row) in KEYS.iter().zip(rows) {
        for (key, rect) in keys.iter().zip(row.iter().copied()) {
            controls.push(el(key, rect));
        }
    }
    controls
}

#[test]
fn reveal_offset_aligns_the_crossed_edge() {
    // 100-point viewport, 24-point scroll padding, offsets and positions on one axis.
    // Fully inside the padded band: no move.
    assert_eq!(reveal_offset(100.0, 130.0, 30.0, 100.0, 24.0), 100.0);
    // Crossing the bottom edge: align the bottom inside the padding.
    assert_eq!(reveal_offset(100.0, 300.0, 20.0, 200.0, 0.0), 120.0);
    assert_eq!(reveal_offset(100.0, 300.0, 20.0, 200.0, 24.0), 144.0);
    // Crossing the top edge: align the top inside the padding.
    assert_eq!(reveal_offset(100.0, 90.0, 20.0, 200.0, 24.0), 66.0);
    // Taller than the visible band and covering it: stay put.
    assert_eq!(reveal_offset(400.0, 300.0, 500.0, 200.0, 24.0), 400.0);
}

/// A small control above a column of full-width rows: Down lands on the first row and Up from any
/// row in its span reaches the control, though the rows' centres sit far to the side.
#[test]
fn wide_rows_under_a_small_control_are_straight_ahead() {
    let item = |key: &str, rect: [f32; 4]| {
        let area = if key == "back" {
            Area::Header
        } else {
            Area::Body
        };
        Candidate::new(key, rect, area)
    };
    let items = [
        item("back", [48.0, 40.0, 64.0, 64.0]),
        item("row-1", [56.0, 232.0, 1024.0, 88.0]),
        item("row-2", [56.0, 321.0, 1024.0, 88.0]),
        item("row-3", [56.0, 410.0, 1024.0, 88.0]),
    ];
    assert_eq!(
        nearest(&items, "back", NavDirection::Down, false),
        Some("row-1")
    );
    assert_eq!(
        nearest(&items, "row-1", NavDirection::Up, false),
        Some("back")
    );
    assert_eq!(
        nearest(&items, "row-2", NavDirection::Down, false),
        Some("row-3")
    );
    assert_eq!(
        nearest(&items, "row-3", NavDirection::Down, false),
        None,
        "no wrap at the edge"
    );
}

/// Zero-size and inert controls are skipped: focus starts on the first live control.
#[test]
fn focus_starts_on_the_first_focusable() {
    let elements = [
        el("zero", [10.0, 10.0, 0.0, 40.0]),
        Control {
            inert: true,
            ..el("inert", [10.0, 110.0, 80.0, 40.0])
        },
        el("first", [10.0, 160.0, 80.0, 40.0]),
        el("second", [10.0, 210.0, 80.0, 40.0]),
    ];
    assert_eq!(store(&elements).first(true).as_deref(), Some("first"));
}

/// Right and Left walk one row and stop at its ends; an end is an Edge, not a wrap.
#[test]
fn right_and_left_walk_a_row_and_stop_at_its_ends() {
    let focus = store(&grid(&[&[
        [56.0, 232.0, 216.0, 88.0],
        [288.0, 232.0, 216.0, 88.0],
        [520.0, 232.0, 216.0, 88.0],
    ]]));
    let go = |origin: &str, dir| focus.navigate(Some(origin), dir, false);
    assert_eq!(
        go("r1c1", NavDirection::Right),
        Navigation::Move("r1c2".into())
    );
    assert_eq!(
        go("r1c2", NavDirection::Right),
        Navigation::Move("r1c3".into())
    );
    assert_eq!(go("r1c3", NavDirection::Right), Navigation::Edge);
    assert_eq!(go("r1c1", NavDirection::Left), Navigation::Edge);
    assert_eq!(
        go("r1c3", NavDirection::Left),
        Navigation::Move("r1c2".into())
    );
    assert_eq!(
        go("r1c2", NavDirection::Left),
        Navigation::Move("r1c1".into())
    );
}

/// Down keeps the column: row 1 column 3 lands on row 2 column 3, not on the next index.
#[test]
fn down_from_a_row_keeps_the_column() {
    let row = [
        [56.0, 232.0, 216.0, 88.0],
        [288.0, 232.0, 216.0, 88.0],
        [520.0, 232.0, 216.0, 88.0],
        [752.0, 232.0, 216.0, 88.0],
    ];
    let below = [
        [56.0, 344.0, 216.0, 88.0],
        [288.0, 344.0, 216.0, 88.0],
        [520.0, 344.0, 216.0, 88.0],
        [752.0, 344.0, 216.0, 88.0],
    ];
    let focus = store(&grid(&[&row, &below]));
    assert_eq!(
        focus.navigate(Some("r1c3"), NavDirection::Down, false),
        Navigation::Move("r2c3".into())
    );
}

/// Header and body are ordered areas: arrows cross between them, and the header row wins over
/// the grid below.
#[test]
fn header_and_body_areas_cross_and_walk_in_order() {
    let header = |key, rect| Control {
        area: Area::Header,
        ..el(key, rect)
    };
    let mut elements = vec![
        header("back", [48.0, 40.0, 64.0, 64.0]),
        header("next", [360.0, 40.0, 120.0, 64.0]),
    ];
    elements.extend(grid(&[&[
        [60.0, 120.0, 160.0, 100.0],
        [700.0, 120.0, 200.0, 100.0],
    ]]));
    let focus = store(&elements);
    let go = |origin: &str, dir| focus.navigate(Some(origin), dir, false);

    assert_eq!(
        go("back", NavDirection::Down),
        Navigation::Move("r1c1".into())
    );
    assert_eq!(
        go("r1c1", NavDirection::Up),
        Navigation::Move("back".into())
    );
    assert_eq!(
        go("next", NavDirection::Right),
        Navigation::Move("r1c2".into())
    );
    // The card below is nearer than the next header button, but the header comes first.
    assert_eq!(
        go("back", NavDirection::Right),
        Navigation::Move("next".into())
    );
}

/// Down from the end of a long row reaches a shorter row below through the 85° fallback.
#[test]
fn down_from_the_end_of_a_long_row_reaches_a_short_row_below() {
    let focus = store(&grid(&[
        &[
            [56.0, 232.0, 216.0, 88.0],
            [288.0, 232.0, 216.0, 88.0],
            [520.0, 232.0, 216.0, 88.0],
            [752.0, 232.0, 216.0, 88.0],
        ],
        &[[56.0, 344.0, 216.0, 88.0]],
    ]));
    assert_eq!(
        focus.navigate(Some("r1c4"), NavDirection::Down, false),
        Navigation::Move("r2c1".into())
    );
}

/// An open modal traps focus in its dialog; inert controls behind it are never candidates.
#[test]
fn open_modal_traps_focus_in_the_dialog() {
    let elements = [
        Control {
            inert: true,
            ..el("behind", [340.0, 100.0, 360.0, 100.0])
        },
        el("dialog/quit", [340.0, 300.0, 180.0, 48.0]),
        el("dialog/keep", [532.0, 300.0, 180.0, 48.0]),
    ];
    let focus = store(&elements);
    assert_eq!(focus.first(true).as_deref(), Some("dialog/quit"));
    for origin in ["dialog/quit", "dialog/keep"] {
        for dir in [
            NavDirection::Up,
            NavDirection::Down,
            NavDirection::Left,
            NavDirection::Right,
        ] {
            let next = focus.navigate(Some(origin), dir, true);
            assert!(
                matches!(next, Navigation::Edge)
                    || matches!(&next, Navigation::Move(key) if key.starts_with("dialog/")),
                "{origin} {dir:?} escaped the dialog to {next:?}"
            );
        }
    }
}

/// Hover lands on an unfocused control and stays on the shown one; press lands for a mouse and
/// mirrors for touch, except a mouse press on the shown control mirrors too.
#[test]
fn pointer_hover_and_press_focus_rules() {
    let focus = Focus::default();
    let key = "grid/card-0";
    let elsewhere = "grid/card-1";

    assert_eq!(
        focus.pointer(Pointer::Hover, key, Some(elsewhere)),
        PointerFocus::Land
    );
    assert_eq!(
        focus.pointer(Pointer::Hover, key, Some(key)),
        PointerFocus::Stay
    );
    assert_eq!(
        focus.pointer(Pointer::Press { touch: false }, key, Some(elsewhere)),
        PointerFocus::Land
    );
    assert_eq!(
        focus.pointer(Pointer::Press { touch: false }, key, Some(key)),
        PointerFocus::Mirror
    );
    assert_eq!(
        focus.pointer(Pointer::Press { touch: true }, key, Some(elsewhere)),
        PointerFocus::Mirror
    );
    assert_eq!(
        focus.pointer(Pointer::Press { touch: true }, key, Some(key)),
        PointerFocus::Mirror
    );
    let mut asked = Focus::default();
    asked.ask(key.to_owned());
    assert_eq!(
        asked.pointer(Pointer::Hover, key, Some(elsewhere)),
        PointerFocus::Stay,
        "a pending ask counts as shown"
    );
}

/// A read showing the view layer's own focus moves the product focus there, but not while an
/// ask waits for its control to show: the focus a loading screen falls back to is not the user's.
#[test]
fn shown_focus_is_not_adopted_while_an_ask_waits_for_its_control() {
    let controls = [
        el("header", [10.0, 10.0, 80.0, 40.0]),
        el("card", [10.0, 100.0, 80.0, 40.0]),
    ];
    let mut focus = Focus::default();
    focus.ask_when_shown("card".to_owned());
    focus.building();
    focus.store(controls, Some("header"));
    assert_eq!(focus.current(), Some("card"), "the ask is still owed");

    let mut focus = Focus::default();
    focus.ask("card".to_owned());
    focus.building();
    focus.store(controls, Some("header"));
    assert_eq!(
        focus.current(),
        Some("header"),
        "an ask the frame resolved yields to the focus it shows"
    );
}

/// Reveal scrolls a control into the padded viewport; one already visible needs no scroll.
#[test]
fn reveal_brings_a_control_into_the_padded_viewport() {
    let viewport = [200.0, 100.0, 300.0, 400.0];
    let visible = [220.0, 140.0, 200.0, 100.0];
    let below = [220.0, 660.0, 200.0, 100.0];
    let scroll = Viewport {
        key: "list/scroll",
        rect: viewport,
        scrolled: [0.0; 2],
        axes: [false, true],
    };
    let elements = [
        Control {
            viewport: Some(scroll),
            ..el("card-0", visible)
        },
        Control {
            viewport: Some(scroll),
            ..el("card-1", below)
        },
    ];
    let margin = 24.0;
    let mut focus = Focus::default();
    focus.set_scroll_margin("list/scroll".into(), margin);
    focus.store(elements, None);

    assert_eq!(
        focus.navigate(Some("card-0"), NavDirection::Down, false),
        Navigation::Move("card-1".into())
    );
    let target = focus
        .reveal("card-1")
        .expect("control sits in a scroll viewport");
    assert_eq!(target.viewport, "list/scroll");
    let revealed_bottom = below[1] - target.offset[1] + below[3];
    assert_eq!(revealed_bottom, viewport[1] + viewport[3] - margin);

    let still = focus
        .reveal("card-0")
        .expect("control sits in a scroll viewport");
    assert_eq!(still.offset, [0.0, 0.0]);
}
