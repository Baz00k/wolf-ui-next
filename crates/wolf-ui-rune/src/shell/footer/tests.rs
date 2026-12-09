use rune::{App, AppSpec, Env, Runtime};

use super::*;
use crate::state::{Screen, State};

const SIZE: (f32, f32) = (1280.0, 720.0);

fn state(screen: Screen) -> State {
    let mut s = State::default();
    crate::dev::fixtures::fill(&mut s);
    s.images.fixtures = true;
    s.domain.pulls = Default::default();
    s.screen = screen;
    s
}

fn runtime(screen: Screen) -> Runtime<State> {
    let app = App::new(AppSpec::new(
        "footer-test",
        SIZE,
        State::default,
        crate::root_view,
    ));
    let mut rt = app.headless_runtime(SIZE, Env::new(true, 1.0));
    rt.update(move |s, tx| {
        *s = state(screen.clone());
        tx.instant();
    });
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

fn apps() -> Screen {
    Screen::ProfileApps {
        profile_id: crate::dev::fixtures::STRESS_PROFILE_ID.to_owned(),
    }
}

fn hints_now(rt: &Runtime<State>) -> Vec<(&'static str, String)> {
    hints(&rt.state)
        .into_iter()
        .map(|hint| (hint.key, hint.label))
        .collect()
}

fn labels(rt: &Runtime<State>) -> Vec<String> {
    hints(&rt.state)
        .into_iter()
        .map(|hint| hint.label)
        .collect()
}

fn first_card(rt: &Runtime<State>) -> String {
    let profile = crate::dev::fixtures::STRESS_PROFILE_ID;
    let data = rt.state.domain.apps_ready(profile).expect("fixture apps");
    let card = crate::dev::fixtures::app_cards(data, profile, rt.state.apps.filter)
        .first()
        .cloned()
        .expect("the stress profile has apps");
    format!("apps/card/{}", card.id)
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
    // The final layout: a filter focused, so Sort is gone and the Confirm hint reads A-Z.
    let mut target = runtime(apps());
    target.update(|s, tx| crate::focus::focus_key(s, tx, "apps/filter/alphabetical"));
    settle(&mut target);
    let final_rects = hint_rects(&target);

    // From an app card focused (Navigate / Back / Sort / Actions), move to the filter.
    let mut rt = runtime(apps());
    let card = first_card(&rt);
    rt.update(|s, tx| crate::focus::focus_key(s, tx, card));
    settle(&mut rt);
    let before = hint_rects(&rt);
    assert_ne!(
        before, final_rects,
        "the focus move really does change the bar's hints"
    );

    rt.update(|s, tx| crate::focus::focus_key(s, tx, "apps/filter/alphabetical"));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        hint_rects(&rt),
        final_rects,
        "hints (and their neighbours) must not slide on later frames"
    );
}

#[test]
fn app_card_focused_shows_the_four_dioxus_hints() {
    let mut rt = runtime(apps());
    let card = first_card(&rt);
    rt.update(|s, tx| crate::focus::focus_key(s, tx, card));
    settle(&mut rt);

    assert_eq!(
        hints_now(&rt),
        vec![
            ("shell/footer/navigate", "Navigate".to_owned()),
            ("shell/footer/back", "Back".to_owned()),
            ("shell/footer/sort", "Sort".to_owned()),
            ("shell/footer/select", "Actions".to_owned()),
        ],
        "apps with an app card focused: Arrows Navigate / Esc Back / F Sort / Enter Actions"
    );
}

#[test]
fn profiles_root_card_shows_navigate_and_select() {
    let rt = runtime(Screen::Profiles);
    assert_eq!(
        labels(&rt),
        vec!["Navigate", "Select"],
        "profiles is the root (no Back) and PersonaCard's action label is the default Select"
    );
}

#[test]
fn filter_focus_drops_the_sort_hint_and_uses_the_filter_label() {
    let mut rt = runtime(apps());
    rt.update(|s, tx| crate::focus::focus_key(s, tx, "apps/filter/alphabetical"));
    settle(&mut rt);

    assert_eq!(labels(&rt), vec!["Navigate", "Back", "A-Z"]);
}

#[test]
fn header_back_focus_matches_the_dioxus_element_actions() {
    let mut rt = runtime(apps());
    rt.update(|s, tx| crate::focus::focus_key(s, tx, "shell/back"));
    settle(&mut rt);

    assert_eq!(
        labels(&rt),
        vec!["Navigate", "Back", "Back"],
        "the focused Back button promises Accept \"Back\" on top of the global Esc Back"
    );
}

/// Dioxus's End session confirm declares `action_label: confirm_label`, so after a failed stop
/// Enter promises "Retry". The footer used to map every control labelled "Retry" to "Select"
/// (meant for the error states' Retry buttons, which keep Dioxus's default).
#[test]
fn a_failed_end_session_promises_retry_and_error_retries_promise_select() {
    let mut rt = runtime(apps());
    rt.update(|s, tx| {
        crate::dialogs::open(s, tx, crate::dialogs::Dialog::EndSession { failed: true });
    });
    settle(&mut rt);
    rt.update(|s, tx| crate::focus::focus_key(s, tx, "shell/session/confirm"));
    settle(&mut rt);
    assert_eq!(labels(&rt), vec!["Navigate", "Cancel", "Retry"]);

    let mut rt = runtime(apps());
    rt.update(|s, _tx| {
        s.domain.profile_apps.insert(
            crate::dev::fixtures::STRESS_PROFILE_ID.to_owned(),
            crate::domain::Loadable::Failed("Apps unavailable".to_owned()),
        );
    });
    settle(&mut rt);
    rt.update(|s, tx| crate::focus::focus_key(s, tx, "apps/retry"));
    settle(&mut rt);
    assert_eq!(labels(&rt), vec!["Navigate", "Back", "Sort", "Select"]);
}

#[test]
fn dialog_swaps_the_back_hint_for_cancel_and_names_the_focused_action() {
    let mut rt = runtime(apps());
    let card = first_card(&rt);
    let app_id = card.trim_start_matches("apps/card/").to_owned();
    rt.update(move |s, tx| {
        crate::dialogs::open(
            s,
            tx,
            crate::dialogs::Dialog::app_actions(crate::dev::fixtures::STRESS_PROFILE_ID, app_id),
        )
    });
    settle(&mut rt);

    let labels = labels(&rt);
    assert_eq!(
        labels.first().map(String::as_str),
        Some("Navigate"),
        "the root scope still promises Navigate"
    );
    assert_eq!(
        labels.get(1).map(String::as_str),
        Some("Cancel"),
        "the dialog scope replaces the Back slot with Cancel"
    );
    assert_eq!(
        labels.get(2).map(String::as_str),
        Some("Start"),
        "the focused dialog action names the Confirm hint"
    );
    assert!(
        hints(&rt.state)
            .iter()
            .all(|hint| hint.key != "shell/footer/sort"),
        "the grid's Sort hint is out of scope while the dialog is open"
    );
}

#[test]
fn pointer_and_touch_keep_the_keyboard_chips_like_dioxus() {
    for mode in [InputMode::Keyboard, InputMode::Pointer, InputMode::Touch] {
        assert_eq!(glyph(mode, Kind::Navigate), "Arrows");
        assert_eq!(glyph(mode, Kind::Confirm), "Enter");
        assert_eq!(glyph(mode, Kind::Cancel), "Esc");
        assert_eq!(glyph(mode, Kind::Menu), "F");
    }
}

#[test]
fn gamepad_families_use_their_own_button_names() {
    let xbox = InputMode::Gamepad(GamepadFamily::Xbox);
    assert_eq!(
        [
            glyph(xbox, Kind::Confirm),
            glyph(xbox, Kind::Cancel),
            glyph(xbox, Kind::Menu)
        ],
        ["A", "B", "Y"]
    );
    let generic = InputMode::Gamepad(GamepadFamily::Generic);
    assert_eq!(
        glyph(generic, Kind::Confirm),
        "A",
        "generic pads use Xbox names"
    );

    let playstation = InputMode::Gamepad(GamepadFamily::PlayStation);
    assert_eq!(
        [
            glyph(playstation, Kind::Confirm),
            glyph(playstation, Kind::Cancel),
            glyph(playstation, Kind::Menu),
        ],
        ["Cross", "Circle", "Triangle"]
    );

    let switch = InputMode::Gamepad(GamepadFamily::Switch);
    assert_eq!(
        [
            glyph(switch, Kind::Confirm),
            glyph(switch, Kind::Cancel),
            glyph(switch, Kind::Menu)
        ],
        ["A", "B", "X"]
    );
}

#[test]
fn bar_and_keycaps_keep_the_dioxus_pixel_geometry() {
    let rt = runtime(apps());
    let elements = rt.elements();

    let bar = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("shell/footer"))
        .expect("footer bar");
    assert_eq!(
        bar.rect[3], HEIGHT,
        "Dioxus h-14: 56 pt, not scaled by the theme"
    );

    let caps: Vec<_> = elements
        .iter()
        .filter(|e| e.key.as_deref() == Some("keycap"))
        .collect();
    assert!(!caps.is_empty(), "the footer draws keycaps");
    for cap in caps {
        assert_eq!(cap.rect[3], KEY_HEIGHT, "Dioxus min-h-8: 32 pt tall");
        assert!(
            cap.rect[2] >= KEY_HEIGHT,
            "Dioxus min-w-8: never narrower than a square"
        );
    }
}
