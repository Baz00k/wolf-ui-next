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
    // Live-data first frame: no profiles yet, so only the header's End session button can take
    // focus. When the fetch lands, the first profile card must take over.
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
        .and_then(|data| data.profiles.iter_mut().find(|p| p.id == "bob"))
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
    // The newly focused card rides 4 pt above its row.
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

    // Retry went through `domain::load_profiles`: either it is still in flight or the offline
    // request already came back as the domain's own load error. The seeded message is gone.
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
            profiles: crate::dev::fixtures::profiles().profiles,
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
