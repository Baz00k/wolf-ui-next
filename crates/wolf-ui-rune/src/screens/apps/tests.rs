use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::dev::fixtures;

fn scene_state() -> State {
    let mut s = State::default();
    s.images.fixtures = true;
    crate::dev::scenes::apps::stress(&mut s);
    s
}

fn runtime_with(state: State) -> Runtime<State> {
    // These states only need rendering (no controller routing), so a plain Runtime is enough.
    let mut rt = Runtime::new(
        state,
        crate::root_view,
        (1280.0, 720.0),
        Env::new(true, 1.0),
    );
    settle(&mut rt);
    rt
}

fn runtime() -> Runtime<State> {
    let app = App::new(AppSpec::new(
        "apps-test",
        (1280.0, 720.0),
        scene_state,
        crate::root_view,
    ))
    .on_key_capture(crate::input::on_key_capture);
    let mut rt = app.headless_runtime((1280.0, 720.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

/// The production app has `state::poll` installed; these tests need it to see the timer.
fn poll_runtime() -> Runtime<State> {
    let spec = AppSpec {
        poll: Some(crate::state::poll),
        ..AppSpec::new(
            "apps-poll-test",
            (1280.0, 720.0),
            scene_state,
            crate::root_view,
        )
    };
    let app = App::new(spec).on_key_capture(crate::input::on_key_capture);
    let mut rt = app.headless_runtime((1280.0, 720.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

fn key(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
}

fn focused(rt: &Runtime<State>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

fn card_ids(s: &State) -> Vec<String> {
    card_ids_for(s, fixtures::STRESS_PROFILE_ID)
}

fn card_ids_for(s: &State, profile_id: &str) -> Vec<String> {
    cards_for(
        s,
        profile_id,
        s.domain.apps_ready(profile_id).expect("apps ready"),
    )
    .iter()
    .map(|card| card.id.clone())
    .collect()
}

fn rect_of(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("element {key:?} missing"))
        .target
}

fn first_row_columns(rt: &Runtime<State>, ids: &[String]) -> usize {
    let ys = ids
        .iter()
        .map(|id| rect_of(rt, &format!("{CARD_PREFIX}{id}"))[1])
        .collect::<Vec<_>>();
    // The focused card lifts 4 pt on its spring, so compare with a small tolerance.
    ys.iter().filter(|y| (*y - ys[0]).abs() < 8.0).count()
}

fn runtime_at(width: f32, height: f32, scene: fn(&mut State)) -> Runtime<State> {
    let mut s = State::default();
    s.images.fixtures = true;
    scene(&mut s);
    let mut rt = Runtime::new(s, crate::root_view, (width, height), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

#[test]
fn the_grid_matches_the_dioxus_tailwind_tracks_at_1080p() {
    let rt = runtime_at(1920.0, 1080.0, crate::dev::scenes::apps::stress);
    let ids = card_ids(&rt.state);
    let cards = ids
        .iter()
        .map(|id| rect_of(&rt, &format!("{CARD_PREFIX}{id}")))
        .collect::<Vec<_>>();
    // `CardGrid`: 1824 pt grid, 20 pt padding, `repeat(auto-fill, minmax(18rem,22rem))` with a
    // 32 pt gap → four 352 pt tracks centred, first one at 48 + 20 + 140 = 208.
    assert!(
        (cards[0][0] - 208.0).abs() < 1.0,
        "first card x: {:?}",
        cards[0]
    );
    assert!(
        (cards[0][2] - 352.0).abs() < 1.0,
        "card width: {:?}",
        cards[0]
    );
    assert!(
        (cards[1][0] - 592.0).abs() < 1.0,
        "32 pt gap: {:?}",
        cards[1]
    );
    assert!(
        (cards[4][0] - 208.0).abs() < 1.0 && (cards[3][1] - cards[0][1]).abs() < 1.0,
        "12 apps in a 4-column grid put card 4 right below card 0"
    );
    // Grid top: 40 pt root padding + 64 pt header + 24 pt section + 40 pt grid padding, per
    // `pt-6 sm:pt-10`, the 64 pt back button and `py-6 sm:py-8 md:py-10`.
    assert!(
        (cards[0][1] - 168.0).abs() < 1.0,
        "card top: {:?}",
        cards[0]
    );
    // Poster is `aspect-[3/4]`; the caption row (`mt-4 h-9`) reserves the rest.
    let poster = rect_of(&rt, "apps/poster");
    assert!(
        (poster[2] / poster[3] - 0.75).abs() < 0.01,
        "poster aspect: {poster:?}"
    );
    assert!(
        ((cards[4][1] - cards[0][1]) - (poster[3] + 52.0 + 32.0)).abs() < 1.0,
        "row stride = poster + mt-4 + h-9 + gap-8"
    );
}

#[test]
fn grid_track_sizing_follows_the_dioxus_breakpoints_and_max_width() {
    let columns = |window: f32| {
        let layout = grid_layout(window);
        (layout.columns, layout.column, layout.gap)
    };
    // 2560 (xl): five 352 pt tracks; 1920 (lg): four; 1536 (md): three; 1280 (sm): three.
    assert_eq!(columns(2560.0), (5, 352.0, 32.0));
    assert_eq!(columns(1920.0), (4, 352.0, 32.0));
    assert_eq!(columns(1536.0), (3, 352.0, 32.0));
    assert_eq!(columns(1280.0), (3, 352.0, 24.0));
    // Below `sm:` the narrow track bounds apply.
    let (_, column, gap) = columns(900.0);
    assert_eq!((column, gap), (288.0, 16.0));
}

#[test]
fn a_short_row_stays_left_aligned_with_the_grid_tracks() {
    // Alice has three apps: `auto-fill` still lays out four 352 pt tracks, so the cards sit
    // in the first three tracks (x = 208, 592, 976) instead of being centred as a group.
    let rt = runtime_at(1920.0, 1080.0, crate::dev::scenes::apps::covers);
    let ids = card_ids_for(&rt.state, fixtures::ALICE_PROFILE_ID);
    let xs = ids
        .iter()
        .map(|id| rect_of(&rt, &format!("{CARD_PREFIX}{id}"))[0])
        .collect::<Vec<_>>();
    assert_eq!(xs, vec![208.0, 592.0, 976.0], "left-aligned tracks");
}

#[test]
fn only_the_focused_card_shows_its_caption() {
    let rt = runtime_at(1920.0, 1080.0, crate::dev::scenes::apps::stress);
    let titles = cards_for(
        &rt.state,
        fixtures::STRESS_PROFILE_ID,
        rt.state
            .domain
            .apps_ready(fixtures::STRESS_PROFILE_ID)
            .expect("apps"),
    )
    .iter()
    .map(|card| card.title.clone())
    .collect::<Vec<_>>();
    let caption_opacity = |title: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.text.as_deref() == Some(title))
            .map(|e| e.opacity)
    };
    assert_eq!(
        caption_opacity(&titles[0]),
        Some(1.0),
        "the focused card's caption shows"
    );
    assert_eq!(
        caption_opacity(&titles[1]),
        Some(0.0),
        "other captions are invisible but keep their row"
    );
}

#[test]
fn a_missing_image_card_shows_the_not_installed_pill() {
    let rt = runtime_at(1920.0, 1080.0, crate::dev::scenes::apps::stress);
    let text = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.text)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("Not installed"), "{text}");
}

#[test]
fn boot_focuses_the_first_card() {
    let rt = runtime();
    let ids = card_ids(&rt.state);
    assert_eq!(
        focused(&rt),
        Some(format!("{CARD_PREFIX}{}", ids[0])),
        "the Dioxus app autofocuses the first card"
    );
}

#[test]
fn down_from_row_one_col_two_lands_on_row_two_col_two() {
    let mut rt = runtime();
    let ids = card_ids(&rt.state);
    let col = first_row_columns(&rt, &ids);
    assert!(col >= 2, "a 1280 pt window shows at least two columns");
    let start = format!("{CARD_PREFIX}{}", ids[1]);
    let start_key = start.clone();
    rt.update(move |s, tx| crate::focus::focus_key(s, tx, start_key));
    settle(&mut rt);

    let above = rect_of(&rt, &start);
    key(&mut rt, Key::Down);

    let expected = format!("{CARD_PREFIX}{}", ids[1 + col]);
    assert_eq!(
        focused(&rt),
        Some(expected.clone()),
        "Down keeps the column, it does not take the next index"
    );
    let below = rect_of(&rt, &expected);
    assert!(below[1] > above[1], "the card below is lower on screen");
    assert!(
        (below[0] - above[0]).abs() < 1.0,
        "the cards share a column ({above:?} vs {below:?})"
    );
}

#[test]
fn pressing_a_card_opens_the_app_actions_dialog() {
    let mut rt = runtime();
    let id = card_ids(&rt.state)[2].clone();
    let key = format!("{CARD_PREFIX}{id}");
    rt.click(&key);
    settle(&mut rt);
    assert_eq!(
        rt.state.dialogs.open,
        Some(Dialog::app_actions(
            fixtures::STRESS_PROFILE_ID.to_owned(),
            id
        ))
    );
}

#[test]
fn down_to_the_last_row_scrolls_the_focused_card_into_the_viewport() {
    let mut rt = runtime();
    let ids = card_ids(&rt.state);
    let col = first_row_columns(&rt, &ids);
    let rows = ids.len().div_ceil(col);
    let last_row_first = format!("{CARD_PREFIX}{}", ids[(rows - 1) * col]);
    let first = format!("{CARD_PREFIX}{}", ids[0]);
    let first_before = rt.presented(&first).expect("first card drawn").0;

    for _ in 1..rows {
        key(&mut rt, Key::Down);
    }
    settle(&mut rt);
    assert_eq!(
        focused(&rt),
        Some(last_row_first.clone()),
        "Down walks column one to the last row"
    );

    let viewport = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(SCROLL_KEY))
        .expect("the grid scroll viewport exists")
        .rect;
    let card = rt.presented(&last_row_first).expect("focused card drawn").0;
    // The focused card lifts 4 pt and grows 2 % on its spring (`focus-visible:-top-1` in
    // Dioxus), so its drawn rect can poke a few points past the viewport edge that its
    // layout box fits in. Allow the lift, not a card that is actually clipped.
    let lift = 8.0;
    assert!(
        card[1] >= viewport[1] - lift && card[1] + card[3] <= viewport[1] + viewport[3] + lift,
        "focused card {card:?} must sit inside the scroll viewport {viewport:?}"
    );
    let first_after = rt.presented(&first).expect("first card drawn").0;
    assert!(
        first_after[1] < first_before[1] - 1.0,
        "the content scrolled up (card 0 {first_before:?} -> {first_after:?})"
    );
}

#[test]
fn page_scrolls_the_grid_and_returns_true() {
    let mut rt = runtime();
    let ids = card_ids(&rt.state);
    let first = format!("{CARD_PREFIX}{}", ids[0]);
    let before = rt.presented(&first).expect("first card drawn").0[1];
    let handled = std::cell::Cell::new(false);
    rt.update(|s, tx| handled.set(page(s, tx, 1)));
    assert!(handled.get());
    settle(&mut rt);
    let after = rt.presented(&first).expect("first card drawn").0[1];
    assert!(
        after < before - 1.0,
        "PageDown scrolls the grid ({before} -> {after})"
    );
}

#[test]
fn filter_switching_sorts_alphabetically_and_refocuses() {
    let mut rt = runtime();
    rt.click("apps/filter/alphabetical");
    settle(&mut rt);
    assert_eq!(rt.state.apps.filter, AppFilter::Alphabetical);
    assert!(
        focused(&rt)
            .as_deref()
            .is_some_and(|key| key.starts_with(CARD_PREFIX)),
        "focus moves back into the grid after switching the filter"
    );
}

#[test]
fn menu_focuses_the_first_sort_filter_like_dioxus() {
    // Dioxus' Sort action runs `__wolfUiFocusSelector('#apps-filter button')`, the first
    // button (Available), not the active one.
    let mut rt = runtime();
    rt.update(|s, tx| {
        assert!(focus_filter(s, tx));
    });
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("apps/filter/available"));
}

// -----------------------------------------------------------------------
// Sorting a library that landed after the skeleton
// -----------------------------------------------------------------------

/// The real-server ordering that made sorting jump: the screen boots its skeleton grid, then
/// the library arrives in a change that leaves the grid the same size, so no `on_layout`
/// observer fires and the focus snapshot still describes the skeleton (no cards). Reversing
/// the 8 fixture apps makes the alphabetical first card the *last* one in the availability
/// order, so revealing it from the old snapshot travels to the bottom of the grid.
fn late_load_runtime(filter: AppFilter) -> Runtime<State> {
    let mut s = State::default();
    s.images.fixtures = true;
    s.screen = Screen::ProfileApps {
        profile_id: fixtures::STRESS_PROFILE_ID.to_owned(),
    };
    s.apps.filter = filter;
    s.domain
        .profile_apps
        .insert(fixtures::STRESS_PROFILE_ID.to_owned(), Loadable::Loading);
    s.domain.pulls = crate::domain::ImagePullsState::default();
    let mut rt = Runtime::new(s, crate::root_view, (1920.0, 1080.0), Env::new(true, 1.0));
    settle(&mut rt);
    let mut data = fixtures::apps_data(fixtures::STRESS_PROFILE_ID);
    data.apps.truncate(8);
    data.apps.reverse();
    let profile = fixtures::STRESS_PROFILE_ID.to_owned();
    rt.update(move |s, tx| {
        s.domain
            .profile_apps
            .insert(profile.clone(), Loadable::Ready(data));
        focus_after_load(s, tx, &profile);
    });
    settle(&mut rt);
    assert!(
        rt.state
            .focus
            .item_rects()
            .iter()
            .all(|(key, _)| !key.starts_with(CARD_PREFIX)),
        "precondition: the late library is on screen but the geometry snapshot is the skeleton"
    );
    rt
}

fn dispatch_action(rt: &mut Runtime<State>, action: crate::input::Action) {
    rt.update(|s, tx| {
        crate::input::dispatch(s, tx, action);
    });
    settle(rt);
}

/// The sorted grid shows its first card at the top of the viewport, and focus is on it.
fn assert_sorted_grid_at_the_top(rt: &Runtime<State>) {
    let ids = card_ids(&rt.state);
    let first = format!("{CARD_PREFIX}{}", ids[0]);
    assert_eq!(
        focused(rt),
        Some(first.clone()),
        "focus lands on the first card of the new order"
    );
    let viewport = rect_of(rt, SCROLL_KEY);
    let card = rt
        .presented(&first)
        .expect("the first card of the sorted grid is drawn")
        .0;
    assert!(
        card[1] >= viewport[1] - 8.0 && card[1] <= viewport[1] + 80.0,
        "the sorted grid shows its first row at the top (card {card:?}, viewport {viewport:?})"
    );
    assert!(
        card[1] + card[3] <= viewport[1] + viewport[3] + 8.0,
        "the first card is fully inside the viewport (card {card:?})"
    );
}

/// Down from the sorted first card uses the new order's geometry, not the pre-sort one.
fn assert_down_uses_the_sorted_order(rt: &mut Runtime<State>) {
    let ids = card_ids(&rt.state);
    let column = first_row_columns(rt, &ids);
    assert!(column >= 2, "the test window shows a wrapped grid");
    dispatch_action(rt, crate::input::Action::Down);
    assert_eq!(
        focused(rt),
        Some(format!("{CARD_PREFIX}{}", ids[column])),
        "Down keeps the column in the re-sorted grid"
    );
}

#[test]
fn a_pointer_press_on_the_sort_control_returns_to_the_top() {
    let mut rt = late_load_runtime(AppFilter::Available);
    rt.click("apps/filter/alphabetical");
    settle(&mut rt);
    assert_eq!(rt.state.apps.filter, AppFilter::Alphabetical);
    assert_sorted_grid_at_the_top(&rt);
    assert_down_uses_the_sorted_order(&mut rt);
}

#[test]
fn enter_on_the_focused_sort_control_returns_to_the_top() {
    let mut rt = late_load_runtime(AppFilter::Available);
    rt.update(|s, tx| crate::focus::focus_key(s, tx, "apps/filter/alphabetical"));
    settle(&mut rt);
    assert_eq!(
        focused(&rt).as_deref(),
        Some("apps/filter/alphabetical"),
        "the filter button holds keyboard focus"
    );
    dispatch_action(&mut rt, crate::input::Action::Confirm);
    assert_eq!(rt.state.apps.filter, AppFilter::Alphabetical);
    assert_sorted_grid_at_the_top(&rt);
    assert_down_uses_the_sorted_order(&mut rt);
}

#[test]
fn the_sort_action_from_a_focused_card_returns_to_the_top() {
    // Start sorted A-Z, as if the user had already switched once. The Sort action focuses
    // Available, so pressing Confirm re-sorts the grid while a card was focused.
    let mut rt = late_load_runtime(AppFilter::Alphabetical);
    assert!(
        focused(&rt)
            .as_deref()
            .is_some_and(|key| key.starts_with(CARD_PREFIX)),
        "precondition: a card holds focus"
    );
    dispatch_action(&mut rt, crate::input::Action::Menu);
    assert_eq!(
        focused(&rt).as_deref(),
        Some("apps/filter/available"),
        "Sort focuses the first filter button"
    );
    dispatch_action(&mut rt, crate::input::Action::Confirm);
    assert_eq!(rt.state.apps.filter, AppFilter::Available);
    assert_sorted_grid_at_the_top(&rt);
    assert_down_uses_the_sorted_order(&mut rt);
}

#[test]
fn empty_state_shows_the_dioxus_wording() {
    let mut s = State::default();
    s.images.fixtures = true;
    crate::dev::scenes::apps::empty(&mut s);
    let rt = runtime_with(s);
    let text = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.text)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("No apps found"), "{text}");
    assert!(
        text.contains("Add apps to this Wolf profile before launching a Moonlight session."),
        "{text}"
    );
}

#[test]
fn error_state_shows_the_dioxus_alert_and_a_focusable_retry() {
    let mut s = State::default();
    s.images.fixtures = true;
    crate::dev::scenes::apps::error(&mut s);
    let rt = runtime_with(s);
    let elements = rt.elements();
    let text = elements
        .iter()
        .filter_map(|e| e.text.clone())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("Apps unavailable"), "{text}");
    assert!(
        text.contains(crate::domain::apps::APPS_LOAD_ERROR),
        "{text}"
    );
    let retry = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("apps/retry"))
        .expect("Retry button");
    assert!(retry.focusable, "Retry is reachable with a controller");
}

#[test]
fn loading_state_draws_a_skeleton_grid_with_no_focusable_cards() {
    let mut s = State::default();
    s.images.fixtures = true;
    crate::dev::scenes::apps::loading(&mut s);
    let rt = runtime_with(s);
    assert!(
        !rt.elements()
            .iter()
            .any(|e| e.key.as_deref().is_some_and(|k| k.starts_with(CARD_PREFIX))),
        "no app cards while loading"
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(SCROLL_KEY)),
        "the skeleton grid lives in the same scroll viewport"
    );
}

#[test]
fn the_skeleton_cells_keep_the_loaded_grid_geometry() {
    let loading = runtime_at(1920.0, 1080.0, crate::dev::scenes::apps::loading);
    let loaded = runtime_at(1920.0, 1080.0, crate::dev::scenes::apps::stress);

    for index in 0..LOADING_CARD_COUNT {
        let cell = format!("apps/cell/{index}");
        let skeleton_cell = rect_of(&loading, &cell);
        let loaded_cell = rect_of(&loaded, &cell);
        assert_eq!(
            skeleton_cell, loaded_cell,
            "cell {index}: the skeleton must reserve the exact loaded cell"
        );

        // The pulsing article is the poster; the caption row below it is static, like Dioxus.
        let poster = rect_of(&loading, &format!("apps/skeleton/{index}"));
        assert_eq!(
            poster,
            [
                loaded_cell[0],
                loaded_cell[1],
                loaded_cell[2],
                loaded_cell[3] - (space::S4 + CAPTION_HEIGHT)
            ],
            "skeleton {index}: poster box matches the loaded poster"
        );
    }
}

#[test]
fn the_loading_pulse_stops_when_the_library_arrives() {
    let mut s = State::default();
    s.images.fixtures = true;
    let profile_id = fixtures::STRESS_PROFILE_ID;
    s.screen = Screen::ProfileApps {
        profile_id: profile_id.to_owned(),
    };
    s.domain
        .profile_apps
        .insert(profile_id.to_owned(), crate::domain::Loadable::Loading);
    let mut rt = Runtime::new(s, crate::root_view, (1920.0, 1080.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(rt.animating, "the skeleton pulses while loading");
    assert!(rt.frame(1.0), "a pulsing skeleton draws a frame");

    rt.update(|s, _tx| {
        s.domain.profile_apps.insert(
            profile_id.to_owned(),
            crate::domain::Loadable::Ready(fixtures::apps_data(profile_id)),
        );
    });
    // Rune cools a removed loop over ~0.24 s, then the loaded screen is idle.
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    assert!(!rt.animating, "the pulse is gone with the skeleton");
    assert!(
        rt.wake_deadline().is_none(),
        "a loaded apps screen schedules no wake"
    );
    for i in 0..60 {
        assert!(
            !rt.frame(1.0 / 60.0),
            "frame {i}: nothing redraws after the library loads"
        );
    }
}

#[test]
fn the_pull_bar_matches_the_dioxus_card_metrics() {
    let c = palette();
    let rt = runtime_at(1920.0, 1080.0, crate::dev::scenes::apps::pulling);
    let elements = rt.elements();
    let bar = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("apps/progress"))
        .expect("the pulling card's progress bar");
    let poster = elements
        .iter()
        .find(|e| {
            e.key.as_deref() == Some("apps/poster")
                && bar.target[0] >= e.target[0]
                && bar.target[0] < e.target[0] + e.target[2]
                && bar.target[1] >= e.target[1]
                && bar.target[1] < e.target[1] + e.target[3]
        })
        .expect("the pulling card's poster");

    // Dioxus `h-2 bg-black/60` over the cover: 8 pt tall on the black 60 % veil.
    assert_eq!(bar.target[3], 8.0, "h-2");
    assert_eq!(bar.fill, c.track_over_art, "bg-black/60 track");
    assert_eq!(bar.radius, radius::FULL, "rounded-full track");
    // `inset-x-6` at 1920 inside the poster's 2 pt border, `bottom-6` above the artwork.
    assert_eq!(bar.target[0], poster.target[0] + POSTER_BORDER + 24.0);
    assert_eq!(
        bar.target[1] + bar.target[3],
        poster.target[1] + poster.target[3] - POSTER_BORDER - 24.0,
        "the bar sits `bottom-6` above the poster edge"
    );
    assert_eq!(
        bar.target[2],
        poster.target[2] - POSTER_BORDER * 2.0 - 24.0 * 2.0,
        "inset-x-6 leaves the bar between the two insets"
    );

    // The fill is yellow-300 at the pull's 42 %.
    let fill = elements
        .iter()
        .find(|e| {
            e.fill == c.warning_text
                && (e.target[3] - 8.0).abs() < 0.1
                && e.target[2] > 20.0
                && e.test_id.is_none()
        })
        .expect("the yellow fill");
    assert!(
        (fill.target[2] - bar.target[2] * 0.42).abs() < 1.0,
        "fill width is 42 % of the track: {:?} of {:?}",
        fill.target,
        bar.target
    );
}

#[test]
fn the_screen_at_rest_draws_no_frames() {
    let mut rt = runtime();
    // Land on a card with covers decoded and springs settled. This runtime has no `poll`
    // hook, so it isolates rendering: nothing here animates on its own.
    settle(&mut rt);
    assert!(
        rt.wake_deadline().is_none(),
        "a settled apps screen must not schedule a wake"
    );
    for i in 0..60 {
        assert!(
            !rt.frame(1.0 / 60.0),
            "frame {i}: an idle apps screen draws nothing"
        );
    }
}

#[test]
fn a_hidden_or_covered_apps_screen_keeps_no_timer_and_catches_up_on_return() {
    let mut rt = poll_runtime();
    let due = rt.state.apps.poll_due.expect("armed while visible");
    assert!(rt.wake_deadline().is_some());

    rt.set_live_visible(false);
    rt.frame(1.0 / 60.0);
    assert!(
        rt.wake_deadline().is_none(),
        "hidden: no wake armed, nothing runs until the window shows again"
    );
    assert_eq!(
        rt.state.apps.poll_due,
        Some(due),
        "the deadline is remembered"
    );

    // A minute later the window shows again: the library is stale, so the timer fires on
    // the visibility change instead of waiting another interval.
    let mut now = 0.0;
    rt.update(|_, tx| now = tx.clock());
    rt.frame(due - now + 45.0);
    rt.set_live_visible(true);
    rt.frame(1.0 / 60.0);
    let next = rt.state.apps.poll_due.expect("re-armed on return");
    assert!(
        next > due + 45.0,
        "refreshed on return (due {due:.2} -> {next:.2})"
    );
    assert!(rt.wake_deadline().is_some());
}

#[test]
fn a_game_streaming_instead_of_wolf_ui_pauses_the_timer() {
    let mut rt = poll_runtime();
    assert!(rt.wake_deadline().is_some());

    rt.update(|s, _| s.domain.joined_lobby = Some("game".to_string()));
    rt.frame(1.0 / 60.0);
    assert!(
        rt.wake_deadline().is_none(),
        "no timer while a game streams"
    );

    rt.update(|s, _| s.domain.joined_lobby = None);
    rt.frame(1.0 / 60.0);
    assert!(
        rt.wake_deadline().is_some(),
        "back on Wolf UI: the timer resumes"
    );
}

#[test]
fn an_idle_apps_screen_arms_one_far_refresh_and_draws_nothing_before_it() {
    let mut rt = poll_runtime();
    // The first poll armed the timer; the screen is not due for another ~15 s.
    let due = rt.state.apps.poll_due.expect("the apps timer is armed");
    let mut now = 0.0;
    rt.update(|_, tx| now = tx.clock());
    assert!(
        due - now > ACTIVE_POLL_DELAY.as_secs_f64() - 2.0 && due - now <= 15.0,
        "due in {:.2} s of {now:.2} s (due {due:.2})",
        due - now
    );
    assert!(rt.wake_deadline().is_some(), "the timer keeps a wake armed");
    for i in 0..60 {
        assert!(
            !rt.frame(1.0 / 60.0),
            "frame {i}: nothing redraws before the refresh is due"
        );
    }
}

#[test]
fn the_refresh_timer_fires_at_its_deadline_and_rearms() {
    let mut rt = poll_runtime();
    let due = rt.state.apps.poll_due.expect("armed");
    let mut now = 0.0;
    rt.update(|_, tx| now = tx.clock());
    assert!(
        !rt.frame(due - now + 0.001),
        "a due tick with no API and no data change draws nothing"
    );
    let next = rt.state.apps.poll_due.expect("re-armed after firing");
    assert!(
        next > due + 10.0,
        "the timer waits another interval (due {due:.2} -> {next:.2})"
    );
}

#[test]
fn leaving_the_apps_screen_cancels_the_refresh_timer() {
    let mut rt = poll_runtime();
    assert!(rt.state.apps.poll_due.is_some());

    rt.update(|s, tx| crate::screens::navigate(s, tx, Screen::Profiles));
    settle(&mut rt);

    assert!(
        rt.state.apps.poll_due.is_none(),
        "the deadline is dropped when the screen closes"
    );
    assert!(
        rt.wake_deadline().is_none(),
        "and the keyed wake is cancelled, leaving no hidden background work"
    );
}

#[test]
fn a_removed_focused_card_falls_back_to_the_first_card() {
    let mut rt = poll_runtime();
    let ids = card_ids(&rt.state);
    let last = format!("{CARD_PREFIX}{}", ids.last().expect("cards"));
    let last_id = ids.last().expect("cards").clone();
    let last_key = last.clone();
    rt.update(move |s, tx| crate::focus::focus_key(s, tx, last_key));
    settle(&mut rt);
    assert_eq!(focused(&rt), Some(last));

    // Wolf now omits that app from the profile; land the refresh the way the API path does.
    rt.update(move |s, tx| {
        let mut data = s
            .domain
            .apps_ready(fixtures::STRESS_PROFILE_ID)
            .expect("fixture apps are ready")
            .clone();
        data.apps.retain(|app| app.id != last_id);
        assert!(crate::domain::apps::store_apps_result(
            s,
            fixtures::STRESS_PROFILE_ID,
            Ok(data)
        ));
        focus_after_refresh(s, tx, fixtures::STRESS_PROFILE_ID);
    });
    settle(&mut rt);

    assert_eq!(
        focused(&rt),
        Some(format!("{CARD_PREFIX}{}", ids[0])),
        "the Dioxus focus observer focuses the first card when the focused one disappears"
    );
}

#[test]
fn reentering_the_profile_resets_the_filter_and_focuses_the_first_card() {
    let mut rt = poll_runtime();
    let ids = card_ids(&rt.state);

    rt.click("apps/filter/alphabetical");
    settle(&mut rt);
    let last = format!("{CARD_PREFIX}{}", ids.last().expect("cards"));
    let last_key = last.clone();
    rt.update(move |s, tx| crate::focus::focus_key(s, tx, last_key));
    settle(&mut rt);
    assert_eq!(focused(&rt), Some(last));

    rt.update(|s, tx| crate::screens::navigate(s, tx, Screen::Profiles));
    settle(&mut rt);
    let profile_id = fixtures::STRESS_PROFILE_ID.to_string();
    rt.update(move |s, tx| {
        crate::screens::navigate(
            s,
            tx,
            Screen::ProfileApps {
                profile_id: profile_id.clone(),
            },
        )
    });
    settle(&mut rt);

    assert_eq!(
        rt.state.apps.filter,
        AppFilter::Available,
        "the Dioxus route remount resets the sort to Available"
    );
    assert_eq!(
        focused(&rt),
        Some(format!("{CARD_PREFIX}{}", ids[0])),
        "and autofocus lands on the first card, not the last one from the previous visit"
    );
}
