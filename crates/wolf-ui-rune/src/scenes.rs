//! Headless scenes: `target/debug/wolf-ui-rune --snap out.png --scene <name>`.
//! Each scene fills `State` with fixture data (no network). Add one row per screen/state you build.

use crate::fixtures;
use crate::state::{Screen, State};

pub const SCENES: &[(&str, fn(&mut State))] = &[
    ("empty", |_| {}),
    // Domain-owned rows: fixtures as plain text, and the screens they feed.
    ("fixtures-dump", fixtures::scene_fixtures_dump),
    ("fixtures-profiles", fixtures::scene_profiles),
    ("fixtures-apps", fixtures::scene_apps),
    ("images", crate::images::demo_scene),
    // Profiles screen (agent: profiles): every load state plus the live lobby list.
    ("profiles", crate::screens::profiles::scene_profiles),
    (
        "profiles-loading",
        crate::screens::profiles::scene_profiles_loading,
    ),
    (
        "profiles-error",
        crate::screens::profiles::scene_profiles_error,
    ),
    (
        "profiles-empty",
        crate::screens::profiles::scene_profiles_empty,
    ),
    (
        "profiles-lobby",
        crate::screens::profiles::scene_profiles_lobby,
    ),
    // Spatial focus proof (focus agent): header buttons over a wrapped, scrolling card grid.
    // No seed: boot focuses the screen's first focusable, exactly like the app's first frame.
    ("focus-grid", |s| {
        s.screen = Screen::FocusGrid;
    }),
    // Same screen with the modal dialog open: focus must stay inside it.
    ("focus-grid-modal", |s| {
        s.screen = Screen::FocusGrid;
        s.focus.demo.dialog = true;
        s.focus.seed("dialog/quit");
    }),
    // The grid scrolled to its last row, as arriving there by D-pad would leave it.
    ("focus-grid-end", |s| {
        s.screen = Screen::FocusGrid;
        s.focus.seed("grid/card-12");
    }),
    ("primitives", crate::ui::scene::showcase),
    ("primitives-plain", crate::ui::scene::showcase_plain),
    ("primitives-button", crate::ui::scene::showcase_button),
];
