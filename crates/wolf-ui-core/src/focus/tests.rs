//! The pure focus rules, on plain data.

use super::NavDirection;
use super::scroll::reveal_offset;
use super::search::{Area, nearest};
use super::state::Candidate;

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
