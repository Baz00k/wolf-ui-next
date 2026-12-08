//! Headless scenes: `target/debug/wolf-ui-rune --snap out.png --scene <name>`.
//! Each scene fills `State` with fixture data (no network). Add one row per screen/state you build.

use crate::fixtures;
use crate::state::State;

pub const SCENES: &[(&str, fn(&mut State))] = &[
    ("empty", |_| {}),
    // Domain-owned rows: fixtures as plain text, and the screens they feed.
    ("fixtures-dump", fixtures::scene_fixtures_dump),
    ("fixtures-profiles", fixtures::scene_profiles),
    ("fixtures-apps", fixtures::scene_apps),
    ("images", crate::images::demo_scene),
];
