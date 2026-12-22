use rune::{Key, Runtime};

use super::*;
use crate::api::Update;
use crate::domain::{Outcome, PullKind};
use crate::state::{Screen, State};
use crate::test_support::{
    TV, app_runtime, fixture_state, focus_on, focused, key, navigate, settle,
};

fn stress_apps() -> Runtime<State> {
    app_runtime(TV, || {
        let mut s = fixture_state();
        s.screen = Screen::ProfileApps {
            profile_id: crate::dev::fixtures::STRESS_PROFILE_ID.to_owned(),
        };
        s
    })
}

fn labels(rt: &Runtime<State>) -> Vec<String> {
    hints(&rt.state)
        .into_iter()
        .map(|hint| hint.label)
        .collect()
}

/// Every hint's layout rect, in hint order, as the presented elements report them.
fn hint_rects(rt: &Runtime<State>) -> Vec<(&'static str, [f32; 4])> {
    let elements = rt.elements();
    hints(&rt.state)
        .into_iter()
        .filter_map(|hint| {
            let element = elements
                .iter()
                .find(|element| element.key.as_deref() == Some(hint.key))?;
            Some((hint.key, element.rect))
        })
        .collect()
}

#[test]
fn focus_changes_land_every_hint_in_place_on_the_first_frame() {
    // From an app card focused (Navigate / Back / Sort / Actions) to a filter (no Sort).
    let mut rt = stress_apps();
    let before = hint_rects(&rt);
    rt.update(|s, tx| crate::focus::focus_key(s, tx, "apps/filter/alphabetical"));
    rt.frame(1.0 / 60.0);
    let first_frame = hint_rects(&rt);
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("apps/filter/alphabetical"));
    assert_ne!(first_frame, before, "the hints really change");
    assert_eq!(first_frame, hint_rects(&rt), "and never slide");
    let fixed = |rects: &[(&'static str, [f32; 4])]| rects[rects.len() - 2..].to_vec();
    assert_eq!(
        fixed(&before),
        fixed(&first_frame),
        "Back and Navigate stay"
    );
}

/// The hints name what the controls do right now: Back only below the root, Sort only over the
/// library's grid, and the focused control's own verb last.
#[test]
fn the_hints_follow_the_screen_the_focus_and_the_dialog() {
    let rt = app_runtime(TV, fixture_state);
    assert_eq!(labels(&rt), ["Select", "Navigate"], "the root has no Back");

    let mut rt = stress_apps();
    assert_eq!(labels(&rt), ["Actions", "Sort", "Back", "Navigate"], "card");
    focus_on(&mut rt, "apps/filter/alphabetical");
    assert_eq!(labels(&rt), ["A-Z", "Back", "Navigate"], "filter");
    focus_on(&mut rt, "shell/back");
    assert_eq!(labels(&rt), ["Back", "Back", "Navigate"], "header Back");

    focus_on(&mut rt, "shell/session");
    key(&mut rt, Key::Enter);
    key(&mut rt, Key::Right);
    assert_eq!(labels(&rt), ["End session", "Cancel", "Navigate"], "dialog");
}

/// The focused control's verb changes under a press or a Wolf reply without anything moving: the
/// hint changes with it, not on the next arrow.
#[test]
fn the_confirm_hint_follows_a_verb_that_changes_in_place() {
    let commit = |rt: &mut Runtime<State>, change: fn(&mut State) -> Update| {
        rt.update(move |s, tx| {
            let update = change(s);
            crate::api::commit(s, tx, update);
        });
        settle(rt);
    };
    let mut rt = app_runtime(TV, fixture_state);
    focus_on(&mut rt, "shell/session");
    key(&mut rt, Key::Enter);
    key(&mut rt, Key::Right);
    commit(&mut rt, |_| {
        Update::Done(Outcome::SessionStopped(Err("Wolf said no.".to_owned())))
    });
    assert_eq!(labels(&rt), ["Retry", "Cancel", "Navigate"]);

    key(&mut rt, Key::Escape);
    navigate(&mut rt, Screen::Settings);
    focus_on(&mut rt, crate::screens::settings::SOUNDS_KEY);
    assert_eq!(labels(&rt), ["Turn off", "Back", "Navigate"]);
    key(&mut rt, Key::Enter);
    assert_eq!(labels(&rt), ["Turn on", "Back", "Navigate"]);

    focus_on(&mut rt, crate::screens::image_updates::UPDATE_KEY);
    commit(&mut rt, |s| {
        let image = crate::dev::fixtures::WOLF_UI_IMAGE;
        s.domain.pulls.start(image, PullKind::Update);
        Update::Changed
    });
    assert_eq!(labels(&rt), ["Back", "Navigate"], "nothing to confirm");
}

/// Hints name the buttons printed on the player's pad; unknown pads use Xbox names.
#[test]
fn gamepad_families_use_their_own_button_names() {
    for (family, names) in [
        (GamepadFamily::Xbox, ["A", "B", "Y"]),
        (GamepadFamily::Generic, ["A", "B", "Y"]),
        (GamepadFamily::PlayStation, ["Cross", "Circle", "Triangle"]),
        (GamepadFamily::Switch, ["A", "B", "X"]),
    ] {
        let mode = InputMode::Gamepad(family);
        assert_eq!(
            [Kind::Confirm, Kind::Cancel, Kind::Menu].map(|kind| glyph(mode, kind)),
            names,
            "{family:?}"
        );
    }
    for mode in [InputMode::Keyboard, InputMode::Pointer, InputMode::Touch] {
        assert_eq!(glyph(mode, Kind::Confirm), "Enter", "{mode:?}");
    }
}
