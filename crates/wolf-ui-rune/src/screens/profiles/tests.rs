use super::*;
use crate::domain::profiles::ProfilesData;
use crate::focus::NavDirection;
use rune::{App, AppSpec, ElementInfo, Env, Runtime};

fn fixture_state() -> State {
    let mut s = State::default();
    crate::dev::fixtures::fill(&mut s);
    s.images.fixtures = true;
    s.screen = Screen::Profiles;
    s
}

fn profiles_runtime() -> Runtime<State> {
    let mut rt = Runtime::new(fixture_state(), view, (1280.0, 720.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
}

fn elem(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("element {key:?} missing"))
}

fn focused(rt: &Runtime<State>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

#[test]
fn first_show_focuses_the_first_profile() {
    let rt = profiles_runtime();

    assert_eq!(focused(&rt).as_deref(), Some("profiles/card/alice"));
    assert!(
        elem(&rt, "profiles/card/alice").focusable,
        "profile cards are gamepad targets"
    );
    assert!(
        elem(&rt, "profiles/lobby/fixture-lobby-coop").focusable,
        "the multi-user lobby is a gamepad target"
    );
}

#[test]
fn late_profiles_take_initial_focus_from_the_header_chrome() {
    // The live-data first frame: no profiles yet, so the shell's first-layout focus hook can
    // only land on the header's End session button. When the fetch lands, the first profile
    // card must take focus.
    fn app_view(s: &State, cx: &mut Cx<State>) -> El {
        crate::root_view(s, cx)
    }

    let mut rt = Runtime::new(
        State::default(),
        app_view,
        (1280.0, 720.0),
        Env::new(true, 1.0),
    );
    settle(&mut rt);
    assert_eq!(
        focused(&rt).as_deref(),
        Some("shell/session"),
        "while loading, header chrome is the only focusable"
    );

    rt.update(|s, _tx| crate::dev::fixtures::fill_profiles(s));
    settle(&mut rt);

    assert_eq!(
        focused(&rt).as_deref(),
        Some("profiles/card/alice"),
        "profiles arriving after the first layout focus the first card"
    );
}

#[test]
fn pressing_an_unlocked_profile_opens_its_apps() {
    let mut rt = profiles_runtime();

    rt.click("profiles/card/alice");

    assert_eq!(
        rt.state.screen,
        Screen::ProfileApps {
            profile_id: "alice".to_string()
        }
    );
    assert_eq!(rt.state.dialogs.open, None);
}

#[test]
fn pressing_a_pin_profile_opens_the_pin_dialog() {
    let mut rt = profiles_runtime();

    rt.click("profiles/card/bob");

    assert_eq!(
        rt.state.dialogs.open,
        Some(Dialog::profile_pin("bob".to_string()))
    );
    assert_eq!(
        rt.state.screen,
        Screen::Profiles,
        "the PIN gate stays on profiles"
    );
}

/// Wolf sends `"pin": []` for a profile whose PIN was cleared. That is no PIN: no badge, no gate,
/// and nothing to match when stopping its lobbies.
#[test]
fn an_empty_pin_is_no_pin() {
    let mut s = fixture_state();
    let pin_badges = |rt: &Runtime<State>| {
        rt.elements()
            .iter()
            .filter(|e| e.key.as_deref() == Some("pin-badge"))
            .count()
    };
    let with_pin = {
        let mut rt = Runtime::new(fixture_state(), view, (1280.0, 720.0), Env::new(true, 1.0));
        settle(&mut rt);
        pin_badges(&rt)
    };
    s.domain
        .profiles
        .data
        .ready_mut()
        .and_then(|data| data.response.profiles.iter_mut().find(|p| p.id == "bob"))
        .expect("bob is a fixture profile")
        .pin = Some(Vec::new());
    assert_eq!(s.domain.profile_pin("bob"), None);
    let mut rt = Runtime::new(s, view, (1280.0, 720.0), Env::new(true, 1.0));
    settle(&mut rt);
    assert_eq!(pin_badges(&rt), with_pin - 1, "bob has no PIN badge");

    rt.click("profiles/card/bob");

    assert_eq!(rt.state.dialogs.open, None, "no PIN gate");
    assert_eq!(
        rt.state.screen,
        Screen::ProfileApps {
            profile_id: "bob".to_string()
        }
    );
}

#[test]
fn the_connected_players_badge_leads_with_the_group_icon() {
    let rt = runtime_at(1920.0, 1080.0, crate::dev::scenes::profiles::profiles);
    let elements = rt.elements();
    let index_of = |key: &str| {
        elements
            .iter()
            .position(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("element {key:?} missing"))
    };
    let badge = index_of("players-badge");
    let pill = elements
        .iter()
        .position(|e| e.parent == Some(badge))
        .expect("the pill inside the pinned players-badge wrapper");
    let glyph = elements
        .iter()
        .position(|e| e.parent == Some(pill) && e.key.as_deref() == Some("glyph"))
        .map(|index| &elements[index])
        .expect("HiUserGroup leads the connected-players badge");
    assert_eq!((glyph.rect[2], glyph.rect[3]), (14.0, 14.0), "a 14 pt icon");
    let pill_rect = elements[pill].rect;
    assert!(
        glyph.rect[0] >= pill_rect[0] && glyph.rect[1] >= pill_rect[1],
        "the icon sits inside the pill: {:?} in {:?}",
        glyph.rect,
        pill_rect
    );
    let label = elements
        .iter()
        .find(|e| e.parent == Some(pill) && e.key.as_deref() == Some("label"))
        .expect("the player count label");
    assert_eq!(label.text.as_deref(), Some("2 players"));
    assert!(
        (label.rect[0] - (glyph.rect[0] + glyph.rect[2] + space::S1_5)).abs() < 0.5,
        "gap-1.5 separates the icon and the count"
    );
}

#[test]
fn pressing_a_lobby_opens_the_lobby_dialog() {
    let mut rt = Runtime::new(fixture_state(), view, (1920.0, 1080.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt.click("profiles/lobby/fixture-lobby-coop");

    assert_eq!(
        rt.state.dialogs.open,
        Some(Dialog::lobby_actions("fixture-lobby-coop".to_string()))
    );
}

#[test]
fn right_arrow_moves_focus_between_two_persona_cards() {
    let mut rt = profiles_runtime();
    rt.update(|s, tx| crate::focus::focus_key(s, tx, "profiles/card/alice"));
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("profiles/card/alice"));

    assert!(
        rt.update_if(|s, tx| crate::focus::move_focus(s, tx, NavDirection::Right)),
        "Right moves off the first card"
    );
    settle(&mut rt);

    assert_eq!(focused(&rt).as_deref(), Some("profiles/card/bob"));
    assert_eq!(rt.state.focus.current(), Some("profiles/card/bob"));
    // `focus-visible:-top-1`: the newly focused card rides 4 pt above its row.
    assert_eq!(
        elem(&rt, "profiles/card/bob").rect[1] + 4.0,
        elem(&rt, "profiles/card/empty").rect[1],
        "the focused card lifts above the unfocused one"
    );
}

#[test]
fn retry_from_the_error_state_starts_a_new_load() {
    let app = App::new(AppSpec::new(
        "profiles-retry",
        (1280.0, 720.0),
        State::default,
        view,
    ));
    let handle = app.handle();
    let mut rt = app.headless_runtime((1280.0, 720.0), Env::new(true, 1.0));
    rt.update(|s, _tx| {
        crate::dev::fixtures::fill(s);
        s.images.fixtures = true;
        s.screen = Screen::Profiles;
        s.domain.profiles.data.set_failed("offline (test)");
        s.api = Some(crate::api::Api::start(handle.clone()));
    });
    settle(&mut rt);
    assert!(
        elem(&rt, RETRY_KEY).focusable,
        "the retry action takes focus"
    );

    rt.click(RETRY_KEY);

    // The retry went through `domain::load_profiles`: either it is in flight or the
    // (offline) request already came back as the domain's own load error. Both prove the
    // domain was called; the seeded test message is gone.
    match &rt.state.domain.profiles.data {
        Loadable::Loading => {}
        Loadable::Failed(message) => {
            assert_eq!(message, crate::domain::profiles::PROFILES_LOAD_ERROR);
        }
        other => panic!("retry did not start a profiles load: {other:?}"),
    }
}

#[test]
fn empty_profile_list_shows_the_info_alert() {
    let mut s = State {
        screen: Screen::Profiles,
        ..Default::default()
    };
    s.domain.profiles.data.set_ready(ProfilesData::default());
    let mut rt = Runtime::new(s, view, (1280.0, 720.0), Env::new(true, 1.0));
    settle(&mut rt);

    let alert = elem(&rt, "status-alert");
    assert_eq!(alert.role, "alert");
    assert!(
        rt.elements().iter().any(|e| e.text.as_deref()
            == Some("Create a Wolf profile before launching a Moonlight session.")),
        "empty-state copy is shown"
    );
}

fn runtime_at(width: f32, height: f32, scene: fn(&mut State)) -> Runtime<State> {
    let mut s = State::default();
    s.images.fixtures = true;
    scene(&mut s);
    let mut rt = Runtime::new(s, view, (width, height), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn nth_with_key(rt: &Runtime<State>, key: &str, index: usize) -> ElementInfo {
    rt.elements()
        .into_iter()
        .filter(|e| e.key.as_deref() == Some(key))
        .nth(index)
        .unwrap_or_else(|| panic!("element {key:?} #{index} missing"))
}

/// A rect relative to its card's top-left, so a focused card's 4 pt lift cancels out.
fn relative(rect: [f32; 4], card: [f32; 4]) -> [f32; 4] {
    [rect[0] - card[0], rect[1] - card[1], rect[2], rect[3]]
}

/// The profiles fixture with no lobbies: one full row of profile cards.
fn scene_profiles_four(s: &mut State) {
    crate::dev::scenes::profiles::profiles(s);
    s.domain.lobbies.clear();
}

fn cells(rt: &Runtime<State>) -> Vec<ElementInfo> {
    rt.elements()
        .into_iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("persona-cell/"))
        })
        .collect()
}

fn approx(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() < 0.75,
        "{what}: got {actual}, expected {expected}"
    );
}

#[test]
fn loading_skeletons_occupy_the_loaded_grid_cells() {
    let loading = runtime_at(1920.0, 1080.0, crate::dev::scenes::profiles::loading);
    let loaded = runtime_at(1920.0, 1080.0, crate::dev::scenes::profiles::profiles);

    // Four 22 rem tracks fit at 1920 (see `card_columns_match_the_webkit_grid`).
    let capacity =
        CardGrid::at(1920.0).capacity(1920.0 - 2.0 * space::S16 - 2.0 * space::S5, COLUMNS);
    assert_eq!(capacity, 4);

    // The skeleton reserves exactly one full row of the loaded grid. The fixture has four
    // profiles plus Alice's multi-user lobby, so the loaded grid wraps a fifth card onto a
    // second row (the skeleton cannot reserve a row count it does not know yet).
    let loaded_cells = cells(&loaded);
    assert_eq!(
        loaded_cells.len(),
        5,
        "four profiles + the multi-user lobby"
    );
    let skeletons: Vec<ElementInfo> = (0..capacity)
        .map(|index| elem(&loading, &format!("persona-skeleton/{index}")))
        .collect();
    assert_eq!(
        skeletons.len(),
        capacity,
        "one placeholder per loaded track in the first row"
    );

    for index in 0..capacity {
        let skeleton = &skeletons[index];
        let loaded_cell = &loaded_cells[index];
        // Horizontal track geometry must match; the y differs only because the loaded grid
        // has a second row and is re-centred vertically as a taller block.
        assert_eq!(
            [skeleton.rect[0], skeleton.rect[2], skeleton.rect[3]],
            [
                loaded_cell.rect[0],
                loaded_cell.rect[2],
                loaded_cell.rect[3]
            ],
            "skeleton {index}: same track x, width and aspect box as the loaded cell"
        );
        // Per-card content sits where the loaded card puts it (the focused card lifts 4 pt).
        let loaded_card = loaded
            .elements()
            .into_iter()
            .find(|e| {
                e.key.as_deref().is_some_and(|k| {
                    k.starts_with("profiles/card/") || k.starts_with("profiles/lobby/")
                }) && (e.rect[0] - loaded_cell.rect[0]).abs() < 0.5
            })
            .expect("loaded card at the cell");
        for key in ["persona-media", "persona-label"] {
            let skeleton_box = relative(nth_with_key(&loading, key, index).rect, skeleton.rect);
            let loaded_box = relative(nth_with_key(&loaded, key, index).rect, loaded_card.rect);
            for (slot, (got, want)) in skeleton_box.iter().zip(loaded_box).enumerate() {
                approx(*got, want, &format!("skeleton {index}: {key} box[{slot}]"));
            }
        }
    }
}

/// The grid layout: four 22 rem tracks at 1920 (not five squeezed ones), the wrapped card
/// keeping its column.
#[test]
fn card_columns_match_the_webkit_grid() {
    // Four profiles: one row of 352 pt cards, centred at x=208.
    let four = cells(&runtime_at(1920.0, 1080.0, scene_profiles_four));
    assert_eq!(four.len(), 4);
    for (index, x) in [208.0, 592.0, 976.0, 1360.0].into_iter().enumerate() {
        approx(four[index].rect[0], x, &format!("four-card x[{index}]"));
        approx(four[index].rect[2], 352.0, &format!("four-card w[{index}]"));
        approx(
            four[index].rect[1],
            four[0].rect[1],
            "four cards share a row",
        );
    }

    // Four profiles + Alice's lobby at 1920: the lobby wraps to row 2 under Alice.
    let five = cells(&runtime_at(
        1920.0,
        1080.0,
        crate::dev::scenes::profiles::profiles,
    ));
    assert_eq!(five.len(), 5);
    for (index, x) in [208.0, 592.0, 976.0, 1360.0].into_iter().enumerate() {
        approx(five[index].rect[0], x, &format!("five-card x[{index}]"));
        approx(five[index].rect[2], 352.0, &format!("five-card w[{index}]"));
        approx(five[index].rect[1], five[0].rect[1], "first row shares y");
    }
    approx(five[4].rect[0], 208.0, "the wrapped lobby keeps column 1");
    approx(
        five[4].rect[2],
        352.0,
        "the wrapped lobby keeps the 352 pt track",
    );
    approx(
        five[4].rect[1],
        five[0].rect[1] + 352.0 * 4.0 / 3.0 + space::S8,
        "the wrapped lobby is one row below the first",
    );

    // 1280 (`sm:gap-6`, `p-4`): three tracks, 352 wide, at x=88/464/840; wrap keeps column.
    let small = cells(&runtime_at(
        1280.0,
        720.0,
        crate::dev::scenes::profiles::profiles,
    ));
    for (index, x) in [88.0, 464.0, 840.0].into_iter().enumerate() {
        approx(small[index].rect[0], x, &format!("1280 x[{index}]"));
        approx(small[index].rect[2], 352.0, &format!("1280 w[{index}]"));
    }
    approx(small[3].rect[0], 88.0, "1280 wrap keeps column 1");
    approx(small[4].rect[0], 464.0, "1280 wrap keeps column 2");

    // 2560: the grid caps at `22rem * 5 + 2rem * 4`, four tracks at x=528/912/1296/1680.
    let wide = cells(&runtime_at(
        2560.0,
        1440.0,
        crate::dev::scenes::profiles::profiles,
    ));
    for (index, x) in [528.0, 912.0, 1296.0, 1680.0].into_iter().enumerate() {
        approx(wide[index].rect[0], x, &format!("2560 x[{index}]"));
        approx(wide[index].rect[2], 352.0, &format!("2560 w[{index}]"));
    }
    approx(wide[4].rect[0], 528.0, "2560 wrap keeps column 1");
}

#[test]
fn grid_capacity_matches_webkit_autofit_track_counts() {
    // Track counts: five, six or nine cards all draw the same tracks; the extras wrap.
    for (width, expected) in [
        (1280.0, 3),
        (1536.0, 3),
        (1920.0, 4),
        (2560.0, 4),
        (3840.0, 4),
    ] {
        let grid = CardGrid::at(width);
        let grid_box = (width - 2.0 * space::S16).min(GRID_MAX_WIDTH);
        assert_eq!(
            grid.capacity(grid_box - 2.0 * grid.pad, COLUMNS),
            expected,
            "{width}: tracks"
        );
    }
}

#[test]
fn down_from_alice_reaches_the_wrapped_lobby_at_1920() {
    let mut rt = runtime_at(1920.0, 1080.0, crate::dev::scenes::profiles::profiles);
    rt.update(|s, tx| crate::focus::focus_key(s, tx, "profiles/card/alice"));
    settle(&mut rt);
    assert_eq!(focused(&rt).as_deref(), Some("profiles/card/alice"));

    assert!(
        rt.update_if(|s, tx| crate::focus::move_focus(s, tx, NavDirection::Down)),
        "Down leaves the first row instead of dead-ending"
    );
    settle(&mut rt);

    assert_eq!(
        focused(&rt).as_deref(),
        Some("profiles/lobby/fixture-lobby-coop"),
        "Down from Alice lands on the lobby wrapped below her"
    );
}

#[test]
fn the_skeleton_pulse_stops_when_profiles_arrive() {
    let mut s = State::default();
    s.images.fixtures = true;
    s.screen = Screen::Profiles;
    s.domain.profiles.data.set_loading();
    let mut rt = Runtime::new(s, view, (1920.0, 1080.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(rt.animating, "the skeleton card pulses while loading");
    assert!(rt.frame(1.0), "a pulsing skeleton draws a frame");

    rt.update(|s, _tx| {
        s.domain.profiles.data.set_ready(ProfilesData {
            response: crate::dev::fixtures::profiles(),
        });
        s.domain.lobbies.clear();
    });
    // Rune cools a removed loop over ~0.24 s, then the loaded screen is idle.
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    assert!(!rt.animating, "the pulse is gone with the skeletons");
    assert!(
        rt.wake_deadline().is_none(),
        "a loaded profiles screen schedules no wake"
    );
    for i in 0..60 {
        assert!(
            !rt.frame(1.0 / 60.0),
            "frame {i}: nothing redraws after the profiles load"
        );
    }
}
