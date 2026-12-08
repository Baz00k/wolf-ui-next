//! Headless scenes: `target/debug/wolf-ui-rune --snap out.png --scene <name>`.
//! Each scene fills `State` with fixture data (no network). Add one row per screen/state you build.

use crate::state::State;

pub const SCENES: &[(&str, fn(&mut State))] = &[
    ("empty", |_| {}),
    ("images", crate::images::demo_scene),
];
