//! Profiles screen scenes (`profiles*`): every load state plus the live lobby list, and the toast
//! stack over it.

use crate::dev::fixtures;
use crate::domain::app_actions::INCORRECT_PIN_MESSAGE;
use crate::domain::profiles::PROFILES_LOAD_ERROR;
use crate::domain::profiles::ProfilesData;
use crate::screens::profiles::{RETRY_KEY, lobby_key, profile_key};
use crate::state::{Screen, State};
use crate::ui::toast::ToastKind;

/// `profiles`: the fixture profiles plus the multi-user "Alice's lobby", first profile focused.
pub fn profiles(s: &mut State) {
    fixtures::fill(s);
    s.images.fixtures = true;
    s.screen = Screen::Profiles;
    if let Some(profile) = fixtures::profiles().profiles.first() {
        s.focus.seed(profile_key(&profile.id));
        rune::scene_focus(profile_key(&profile.id), true);
    }
}

/// `profiles-loading`: the skeleton grid, exactly what the first frame shows before the fetch
/// lands.
pub fn loading(s: &mut State) {
    s.images.fixtures = true;
    s.screen = Screen::Profiles;
    s.domain.profiles.data.set_loading();
}

/// `profiles-error`: a failed load with the retry action focused.
pub fn error(s: &mut State) {
    s.images.fixtures = true;
    s.screen = Screen::Profiles;
    s.domain.profiles.data.set_failed(PROFILES_LOAD_ERROR);
    s.focus.seed(RETRY_KEY);
    rune::scene_focus(RETRY_KEY, true);
}

/// `profiles-empty`: a successful, empty profile list and no lobbies.
pub fn empty(s: &mut State) {
    s.images.fixtures = true;
    s.screen = Screen::Profiles;
    s.domain.profiles.data.set_ready(ProfilesData::default());
    s.domain.lobbies.clear();
}

/// `profiles-lobby`: two profiles and two multi-user lobbies in one row, the second lobby
/// focused, so the lobby card, player and PIN badges and lobby focus are all visible at once.
pub fn lobby(s: &mut State) {
    fixtures::fill(s);
    s.images.fixtures = true;
    s.screen = Screen::Profiles;
    if let Some(data) = s.domain.profiles.data.ready_mut() {
        data.profiles.truncate(2);
    }
    let mut party = fixtures::lobbies()
        .into_iter()
        .find(|lobby| lobby.multi_user)
        .expect("fixture has a multi-user lobby");
    party.id = "fixture-lobby-party".to_string();
    party.name = "Stress's lobby".to_string();
    party.started_by_profile_id = fixtures::STRESS_PROFILE_ID.to_string();
    party.pin_required = false;
    party.connected_sessions = vec![
        "party-1".to_string(),
        "party-2".to_string(),
        "party-3".to_string(),
    ];
    s.domain.lobbies.push(party);
    s.focus.seed(lobby_key("fixture-lobby-party"));
    rune::scene_focus(lobby_key("fixture-lobby-party"), true);
}

/// `toasts`: the toast stack over the screen: newest on top, an error among the notices, with
/// and without a second line.
pub fn toasts(s: &mut State) {
    profiles(s);
    let mut tx = rune::Tx::default();
    for (kind, title, description) in [
        (
            ToastKind::Info,
            "Device paired",
            Some("192.168.1.42 can start streaming now."),
        ),
        (ToastKind::Info, "Lobby stopped.", None),
        (ToastKind::Error, INCORRECT_PIN_MESSAGE, None),
    ] {
        s.toasts
            .push(&mut tx, kind, title, description.map(str::to_owned));
    }
}
