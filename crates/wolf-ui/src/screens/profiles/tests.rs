use super::*;
use crate::domain::profiles::ProfilesData;
use crate::test_support::{app_runtime, element, fixture_state, focused, settle};
use rune::{Env, Runtime};

const HD: (f32, f32) = (1280.0, 720.0);

#[test]
fn profiles_landing_before_the_first_layout_report_take_the_entry_focus() {
    // Wolf can answer between the first frame (a skeleton) and that frame's layout report.
    let mut rt = Runtime::new(State::default(), crate::root_view, HD, Env::new(true, 1.0));
    settle(&mut rt);

    rt.update(|s, tx| {
        crate::focus::forget_screen(s);
        crate::focus::screen_entered(s, tx);
        crate::dev::fixtures::fill_profiles(s);
        crate::focus::claim_entry(s, tx);
    });
    settle(&mut rt);

    assert_eq!(focused(&rt).as_deref(), Some("profiles/card/alice"));
}

/// Wolf sends `"pin": []` for a profile whose PIN was cleared. That is no PIN: no badge, no gate,
/// and nothing to match when stopping its lobbies.
#[test]
fn an_empty_pin_is_no_pin() {
    let badges = |rt: &Runtime<State>| {
        rt.elements()
            .iter()
            .filter(|e| e.key.as_deref() == Some("pin-badge"))
            .count()
    };
    let mut rt = app_runtime(HD, fixture_state);
    let with_pin = badges(&rt);
    rt.update(|s, _| {
        s.domain
            .profiles
            .data
            .ready_mut()
            .and_then(|data| data.profiles.iter_mut().find(|p| p.id == "bob"))
            .expect("bob is a fixture profile")
            .pin = Some(Vec::new());
    });
    settle(&mut rt);
    assert_eq!(rt.state.domain.profile_pin("bob"), None);
    assert_eq!(badges(&rt), with_pin - 1, "bob has no PIN badge");

    rt.click("profiles/card/bob");
    settle(&mut rt);
    assert_eq!(rt.state.dialogs.open, None, "no PIN gate");
    assert_eq!(
        rt.state.screen,
        Screen::ProfileApps {
            profile_id: "bob".to_string()
        }
    );
}

#[test]
fn an_empty_profile_list_says_so() {
    let mut rt = app_runtime(HD, State::default);
    rt.update(|s, _| s.domain.profiles.data.set_ready(ProfilesData::default()));
    settle(&mut rt);
    assert_eq!(element(&rt, "status-alert").role, "alert");
}
