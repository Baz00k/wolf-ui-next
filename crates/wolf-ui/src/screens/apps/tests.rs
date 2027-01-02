use rune::{Env, Key, Runtime};

use super::*;
use crate::dev::{fixtures, scenes};
use crate::input::Action;
use crate::test_support::{
    TV, app_runtime, element, find, focus_on, focused, key, navigate, pad, percent_shown, press,
    settle, shows_text,
};

const HD: (f32, f32) = (1280.0, 720.0);
const STRESS: &str = fixtures::STRESS_PROFILE_ID;

fn scene_state(scene: fn(&mut State)) -> State {
    let mut s = State::default();
    s.images.fixtures = true;
    scene(&mut s);
    s
}

fn runtime(scene: fn(&mut State)) -> Runtime<State> {
    let mut rt = Runtime::new(
        scene_state(scene),
        crate::root_view,
        TV,
        Env::new(true, 1.0),
    );
    settle(&mut rt);
    rt
}

/// The stress library at 720p, where it scrolls.
fn stress_runtime() -> Runtime<State> {
    app_runtime(HD, || scene_state(scenes::apps::stress))
}

fn stress_screen() -> Screen {
    Screen::ProfileApps {
        profile_id: STRESS.to_owned(),
    }
}

/// The stress library's card keys, in the order the grid draws them.
fn cards(s: &State) -> Vec<String> {
    let data = s.domain.apps_ready(STRESS).expect("apps ready");
    cards_for(s, STRESS, data).iter().map(card_key).collect()
}

fn columns(rt: &Runtime<State>, cards: &[String]) -> usize {
    let top = |key: &String| element(rt, key).target[1];
    let first = top(&cards[0]);
    // The focused card is lifted a few points off its row.
    cards
        .iter()
        .filter(|key| (top(key) - first).abs() < 8.0)
        .count()
}

fn drawn(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.presented(key)
        .unwrap_or_else(|| panic!("{key} is drawn"))
        .0
}

#[track_caller]
fn assert_in_viewport(rt: &Runtime<State>, key: &str) {
    let viewport = element(rt, SCROLL_KEY).rect;
    let card = drawn(rt, key);
    // The focused card lifts and grows a few points past its layout box.
    let lift = 8.0;
    assert!(
        card[1] >= viewport[1] - lift && card[1] + card[3] <= viewport[1] + viewport[3] + lift,
        "{key} {card:?} must sit inside the viewport {viewport:?}"
    );
}

#[test]
fn a_reveal_glides_to_the_card_and_then_costs_no_frames() {
    let mut rt = stress_runtime();
    let cards = cards(&rt.state);
    let below = &cards[columns(&rt, &cards)];
    let mut tops = vec![drawn(&rt, &cards[0])[1]];
    press(&mut rt, Key::Down);
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
        tops.push(drawn(&rt, &cards[0])[1]);
    }

    assert_eq!(focused(&rt).as_ref(), Some(below));
    assert_in_viewport(&rt, below);
    let travel = tops[0] - tops[60];
    assert!(travel > 150.0, "the next row is off screen: {tops:?}");
    for pair in tops.windows(2) {
        let step = pair[0] - pair[1];
        assert!(
            step > -1.0 && step < travel / 3.0,
            "the content glides, it never jumps: {tops:?}"
        );
    }
    for i in 0..60 {
        assert!(!rt.frame(1.0 / 60.0), "settled frame {i} draws nothing");
    }
}

/// D-pad repeats, one frame apart, each asking for the next row: the glide keeps going one way in
/// small steps, and ends with the last row in view.
#[test]
fn a_held_direction_retargets_the_reveal_without_jitter() {
    let mut rt = stress_runtime();
    let cards = cards(&rt.state);
    let columns = columns(&rt, &cards);
    let row = element(&rt, &cards[columns]).target[1] - element(&rt, &cards[0]).target[1];
    let last_row = (cards.len() - 1) / columns;
    let mut tops = vec![drawn(&rt, &cards[0])[1]];
    for frame in 0..80 {
        if frame < last_row {
            press(&mut rt, Key::Down);
        }
        rt.frame(1.0 / 60.0);
        tops.push(drawn(&rt, &cards[0])[1]);
    }

    let last = &cards[last_row * columns];
    assert_eq!(focused(&rt).as_ref(), Some(last), "Down keeps the column");
    assert_in_viewport(&rt, last);
    for pair in tops.windows(2) {
        let step = pair[0] - pair[1];
        assert!(
            step > -1.0 && step < row * 0.6,
            "no repeat may jump the content: {tops:?}"
        );
    }
}

#[test]
fn page_down_scrolls_the_grid() {
    let mut rt = stress_runtime();
    let first = cards(&rt.state)[0].clone();
    let before = drawn(&rt, &first)[1];
    key(&mut rt, Key::PageDown);
    assert!(drawn(&rt, &first)[1] < before - 1.0);
}

#[test]
fn only_the_focused_card_shows_its_caption() {
    let rt = runtime(scenes::apps::stress);
    let caption = |title: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.text.as_deref() == Some(title))
            .map(|e| e.opacity)
    };
    let data = rt.state.domain.apps_ready(STRESS).unwrap();
    let cards = cards_for(&rt.state, STRESS, data);
    assert_eq!(caption(&cards[0].title), Some(1.0));
    assert_eq!(
        caption(&cards[1].title),
        Some(0.0),
        "the others keep their row but show nothing"
    );
}

#[test]
fn a_missing_image_card_shows_the_not_installed_pill() {
    assert!(shows_text(&runtime(scenes::apps::stress), "Not installed"));
}

#[test]
fn a_pulling_card_shows_its_progress_on_the_poster() {
    let rt = runtime(scenes::apps::pulling);
    let bar = element(&rt, "apps/progress").target;
    assert!(
        rt.elements().iter().any(|e| {
            let poster = e.target;
            e.key.as_deref() == Some("apps/poster")
                && bar[0] > poster[0]
                && bar[0] + bar[2] < poster[0] + poster[2]
                && bar[1] > poster[1]
                && bar[1] + bar[3] < poster[1] + poster[3]
        }),
        "the bar {bar:?} sits inside a poster"
    );
    assert!(shows_text(&rt, "Downloading"));
    assert_eq!(percent_shown(&rt), "42%");
}

#[test]
fn an_empty_library_says_so_and_a_failed_one_focuses_retry() {
    assert!(shows_text(&runtime(scenes::apps::empty), "No apps found"));

    let rt = runtime(scenes::apps::error);
    assert!(shows_text(&rt, crate::domain::apps::APPS_LOAD_ERROR));
    assert_eq!(focused(&rt).as_deref(), Some(RETRY_KEY));
}

/// Nothing moves when the library replaces its skeleton.
#[test]
fn the_skeleton_cells_keep_the_loaded_grid_geometry() {
    let loading = runtime(scenes::apps::loading);
    let loaded = runtime(scenes::apps::stress);
    for index in 0..LOADING_CARD_COUNT {
        let cell = format!("apps/cell/{index}");
        assert_eq!(
            element(&loading, &cell).target,
            element(&loaded, &cell).target,
            "cell {index}"
        );
    }
}

#[test]
fn the_loading_pulse_stops_when_the_library_arrives() {
    let mut rt = runtime(scenes::apps::loading);
    assert!(rt.animating, "the skeleton pulses while loading");
    assert!(find(&rt, "apps/skeleton/0").is_some());

    rt.update(|s, _tx| {
        s.domain.pulls = Default::default();
        fixtures::fill_apps(s, STRESS);
    });
    // Rune winds a removed loop down over a few frames.
    settle(&mut rt);
    settle(&mut rt);
    assert!(!rt.animating, "the pulse is gone with the skeleton");
    assert!(rt.wake_deadline().is_none(), "no wake is left armed");
    for i in 0..60 {
        assert!(!rt.frame(1.0 / 60.0), "frame {i} redraws nothing");
    }
}

/// A library that lands after the skeleton without a relayout, so the focus snapshot still
/// describes the skeleton grid (no cards). Reversing the 8 fixture apps makes the alphabetical
/// first card the *last* one in the availability order, so revealing it from the old snapshot
/// travels to the bottom of the grid.
fn late_load_runtime(filter: AppFilter) -> Runtime<State> {
    let mut s = scene_state(scenes::apps::loading);
    s.apps.filter = filter;
    s.domain.pulls = Default::default();
    let mut rt = Runtime::new(s, crate::root_view, TV, Env::new(true, 1.0));
    settle(&mut rt);
    let mut data = fixtures::apps_data(STRESS);
    data.apps.truncate(8);
    data.apps.reverse();
    rt.update(move |s, tx| {
        s.domain
            .profile_apps
            .insert(STRESS.to_owned(), Loadable::Ready(data).into());
        focus_after_load(s, tx, STRESS);
    });
    settle(&mut rt);
    assert!(
        cards(&rt.state)
            .iter()
            .all(|key| crate::focus::rect_of(&rt.state, key).is_none()),
        "precondition: the snapshot still describes the skeleton"
    );
    rt
}

/// The sorted grid shows its first card, focused, and Down follows the new order.
fn assert_sorted_from_the_top(rt: &mut Runtime<State>) {
    settle(rt);
    let cards = cards(&rt.state);
    assert_eq!(focused(rt).as_ref(), Some(&cards[0]));
    assert_in_viewport(rt, &cards[0]);
    let below = cards[columns(rt, &cards)].clone();
    pad(rt, Action::Down);
    assert_eq!(focused(rt), Some(below), "Down keeps the column");
}

#[test]
fn a_pointer_press_on_the_sort_control_returns_to_the_top() {
    let mut rt = late_load_runtime(AppFilter::Available);
    rt.click("apps/filter/alphabetical");
    settle(&mut rt);
    assert_eq!(rt.state.apps.filter, AppFilter::Alphabetical);
    assert_sorted_from_the_top(&mut rt);
}

#[test]
fn the_sort_action_from_a_focused_card_returns_to_the_top() {
    let mut rt = late_load_runtime(AppFilter::Alphabetical);
    pad(&mut rt, Action::Menu);
    assert_eq!(
        focused(&rt).as_deref(),
        Some("apps/filter/available"),
        "Sort focuses the first filter button"
    );
    pad(&mut rt, Action::Confirm);
    assert_eq!(rt.state.apps.filter, AppFilter::Available);
    assert_sorted_from_the_top(&mut rt);
}

#[test]
fn a_hidden_apps_screen_keeps_no_timer_and_catches_up_on_return() {
    let mut rt = stress_runtime();
    let due = rt.state.apps.poll_due.expect("armed while visible");
    assert!(rt.wake_deadline().is_some());

    rt.set_live_visible(false);
    rt.frame(1.0 / 60.0);
    assert!(rt.wake_deadline().is_none(), "hidden: no wake armed");
    assert_eq!(rt.state.apps.poll_due, Some(due), "the deadline is kept");

    // A minute later the library is stale: it refreshes on return, not an interval later.
    let mut now = 0.0;
    rt.update(|_, tx| now = tx.clock());
    rt.frame(due - now + 45.0);
    rt.set_live_visible(true);
    rt.frame(1.0 / 60.0);
    let next = rt.state.apps.poll_due.expect("re-armed on return");
    assert!(next > due + 45.0, "due {due:.2} -> {next:.2}");
    assert!(rt.wake_deadline().is_some());
}

#[test]
fn leaving_the_apps_screen_cancels_the_refresh_timer() {
    let mut rt = stress_runtime();
    assert!(rt.state.apps.poll_due.is_some());
    navigate(&mut rt, Screen::Profiles);
    assert!(rt.state.apps.poll_due.is_none());
    assert!(rt.wake_deadline().is_none(), "no hidden background work");
}

#[test]
fn a_removed_focused_card_falls_back_to_the_first_card() {
    let mut rt = stress_runtime();
    let cards = cards(&rt.state);
    let last = cards.last().unwrap().clone();
    focus_on(&mut rt, last.clone());
    assert_eq!(focused(&rt).as_ref(), Some(&last));

    // Wolf now omits that app from the profile; land the refresh the way the API path does.
    rt.update(move |s, tx| {
        let mut data = s.domain.apps_ready(STRESS).unwrap().clone();
        data.apps
            .retain(|app| format!("{CARD_PREFIX}{}", app.id) != last);
        assert!(crate::domain::apps::store_apps_result(s, STRESS, Ok(data)));
        focus_after_refresh(s, tx, STRESS);
    });
    settle(&mut rt);
    assert_eq!(focused(&rt).as_ref(), Some(&cards[0]));
}

#[test]
fn reentering_the_profile_resets_the_filter_and_focuses_the_first_card() {
    let mut rt = stress_runtime();
    let cards = cards(&rt.state);
    rt.click("apps/filter/alphabetical");
    settle(&mut rt);
    focus_on(&mut rt, cards.last().unwrap().clone());

    navigate(&mut rt, Screen::Profiles);
    navigate(&mut rt, stress_screen());
    assert_eq!(rt.state.apps.filter, AppFilter::Available);
    assert_eq!(
        focused(&rt).as_ref(),
        Some(&cards[0]),
        "not the card the previous visit left"
    );
}
