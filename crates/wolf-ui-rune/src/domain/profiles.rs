//! Profiles screen data: the Wolf profile list plus the multi-user lobbies shown on it.

use wolf_api::events::WolfEvent;
use wolf_api::lobbies::Lobby;
use wolf_api::types::Profile;

use crate::state::State;

/// Shown when the profile list cannot be fetched.
pub const PROFILES_LOAD_ERROR: &str =
    "Profiles could not be loaded. Check that Wolf is running, then try again.";

/// Shown when Wolf answers the profile list with `success: false`. That is a failure, not an
/// empty list: the screen shows this and offers Retry.
pub const PROFILES_UNSUCCESSFUL: &str =
    "Wolf returned an unsuccessful profiles response. Try again once the service is ready.";

/// The profile list Wolf answered successfully.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProfilesData {
    pub profiles: Vec<Profile>,
}

impl ProfilesData {
    pub fn profiles(&self) -> &[Profile] {
        &self.profiles
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.profiles.is_empty()
    }

    pub fn find(&self, profile_id: &str) -> Option<&Profile> {
        self.profiles()
            .iter()
            .find(|profile| profile.id == profile_id)
    }

    /// The PIN that protects stopping this profile's lobbies, when it has one.
    pub fn pin(&self, profile_id: &str) -> Option<Vec<i64>> {
        self.find(profile_id)
            .and_then(profile_pin)
            .map(<[i64]>::to_vec)
    }
}

/// The PIN protecting `profile`, the one way a profile's PIN is read. Wolf sends `"pin": []` for
/// a profile whose PIN was cleared: that is no PIN, not a PIN nobody can enter.
pub fn profile_pin(profile: &Profile) -> Option<&[i64]> {
    profile.pin.as_deref().filter(|pin| !pin.is_empty())
}

/// Fetch the profile list and the multi-user lobbies in one round trip pair.
pub async fn fetch_profiles(api: &wolf_api::WolfApi) -> Result<(ProfilesData, Vec<Lobby>), String> {
    let response = api.profiles().list().await.map_err(|error| {
        tracing::warn!(%error, "failed to load profiles");
        PROFILES_LOAD_ERROR.to_string()
    })?;
    // Fail fast, like the apps request: an unsuccessful response is the error state with Retry,
    // and there is no reason to list lobbies to draw it.
    if !response.success {
        return Err(PROFILES_UNSUCCESSFUL.to_string());
    }
    let lobbies = api.lobbies().list().await.map_err(|error| {
        tracing::warn!(%error, "failed to load lobbies");
        PROFILES_LOAD_ERROR.to_string()
    })?;

    Ok((
        ProfilesData {
            profiles: response.profiles,
        },
        multi_user_lobbies(lobbies.lobbies),
    ))
}

/// Load the profile list: the first load shows the skeleton, a list already loaded stays on
/// screen while it refreshes (Back to Profiles). Safe to call twice: a load already in flight is
/// not duplicated.
pub fn load_profiles(s: &mut State) {
    let Some(api) = s.api.clone() else {
        return;
    };
    if !s.domain.profiles.start() {
        return;
    }
    api.run(
        |client| async move { fetch_profiles(&client).await },
        |s, _tx, result| {
            let changed = match result {
                Ok((data, lobbies)) => {
                    let listed = s.domain.lobbies != lobbies;
                    if listed {
                        s.domain.lobbies = lobbies;
                    }
                    s.domain.profiles.land(Ok(data)) | listed
                }
                Err(message) => s.domain.profiles.land(Err(message)),
            };
            changed.into()
        },
    );
}

/// Only multi-user lobbies are shown on the profiles screen (`multi_user == true`).
pub fn multi_user_lobbies(lobbies: Vec<Lobby>) -> Vec<Lobby> {
    lobbies
        .into_iter()
        .filter(|lobby| lobby.multi_user)
        .collect()
}

/// Apply a live Wolf event to the profiles screen lobby list. Returns whether anything changed,
/// so an event the screen does not care about never redraws it.
pub fn apply_profiles_lobby_event(lobbies: &mut Vec<Lobby>, event: &WolfEvent) -> bool {
    match event {
        WolfEvent::LobbyCreated(lobby) if lobby.multi_user => {
            lobbies.retain(|item| item.id != lobby.id);
            lobbies.push((**lobby).clone());
            true
        }
        WolfEvent::LobbyStopped(lobby_id) => {
            let before = lobbies.len();
            lobbies.retain(|item| &item.id != lobby_id);
            lobbies.len() != before
        }
        WolfEvent::LobbyJoined(event) => {
            let session_id = &event.moonlight_session_id;
            if let Some(lobby) = lobbies.iter_mut().find(|lobby| lobby.id == event.lobby_id)
                && !lobby.connected_sessions.contains(session_id)
            {
                lobby.connected_sessions.push(session_id.clone());
                return true;
            }
            false
        }
        WolfEvent::LobbyLeft(event) => {
            let session_id = &event.moonlight_session_id;
            if let Some(lobby) = lobbies.iter_mut().find(|lobby| lobby.id == event.lobby_id) {
                let before = lobby.connected_sessions.len();
                lobby
                    .connected_sessions
                    .retain(|session| session != session_id);
                return lobby.connected_sessions.len() != before;
            }
            false
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wolf_api::types::{AppCmd, AppCmdType, JoinLobbyEvent, LeaveLobbyEvent, Runner};

    #[test]
    fn multi_user_lobbies_filters_single_user_lobbies() {
        let lobbies = vec![
            lobby("multi", true),
            lobby("solo", false),
            lobby("multi-2", true),
        ];

        let filtered = multi_user_lobbies(lobbies);

        assert_eq!(
            filtered
                .iter()
                .map(|lobby| lobby.id.as_str())
                .collect::<Vec<_>>(),
            vec!["multi", "multi-2"]
        );
    }

    #[test]
    fn created_multi_user_lobby_replaces_the_same_id() {
        let mut lobbies = vec![lobby("lobby-1", true)];
        let mut created = lobby("lobby-1", true);
        created.name = "Alice's lobby".to_string();

        assert!(apply_profiles_lobby_event(
            &mut lobbies,
            &WolfEvent::LobbyCreated(Box::new(created))
        ));

        assert_eq!(lobbies.len(), 1);
        assert_eq!(lobbies[0].name, "Alice's lobby");
    }

    #[test]
    fn created_single_user_lobby_is_ignored() {
        let mut lobbies = Vec::new();

        assert!(!apply_profiles_lobby_event(
            &mut lobbies,
            &WolfEvent::LobbyCreated(Box::new(lobby("solo", false)))
        ));
        assert!(lobbies.is_empty());
    }

    #[test]
    fn join_and_leave_update_connected_sessions_once() {
        let mut lobbies = vec![lobby("lobby-1", true)];
        let joined = WolfEvent::LobbyJoined(JoinLobbyEvent {
            lobby_id: "lobby-1".to_string(),
            moonlight_session_id: "session-1".to_string(),
            pin: None,
        });

        assert!(apply_profiles_lobby_event(&mut lobbies, &joined));
        assert_eq!(lobbies[0].connected_sessions, vec!["session-1"]);
        assert!(!apply_profiles_lobby_event(&mut lobbies, &joined));
        assert_eq!(lobbies[0].connected_sessions, vec!["session-1"]);

        let left = WolfEvent::LobbyLeft(LeaveLobbyEvent {
            lobby_id: "lobby-1".to_string(),
            moonlight_session_id: "session-1".to_string(),
        });
        assert!(apply_profiles_lobby_event(&mut lobbies, &left));
        assert!(lobbies[0].connected_sessions.is_empty());
        assert!(!apply_profiles_lobby_event(&mut lobbies, &left));
    }

    #[test]
    fn stopped_lobby_is_removed() {
        let mut lobbies = vec![lobby("lobby-1", true), lobby("lobby-2", true)];

        assert!(apply_profiles_lobby_event(
            &mut lobbies,
            &WolfEvent::LobbyStopped("lobby-1".to_string())
        ));
        assert_eq!(lobbies.len(), 1);
        assert_eq!(lobbies[0].id, "lobby-2");
        assert!(!apply_profiles_lobby_event(
            &mut lobbies,
            &WolfEvent::LobbyStopped("lobby-1".to_string())
        ));
    }

    #[test]
    fn profile_pin_is_read_from_the_profile() {
        let mut data = ProfilesData::default();
        let mut profile = Profile {
            apps: Vec::new(),
            icon_png_path: String::new(),
            id: "bob".to_string(),
            name: "Bob".to_string(),
            pin: Some(vec![1, 2, 3, 4]),
        };
        data.profiles.push(profile.clone());
        profile.id = "alice".to_string();
        profile.pin = None;
        data.profiles.push(profile);

        assert_eq!(data.pin("bob"), Some(vec![1, 2, 3, 4]));
        assert_eq!(data.pin("alice"), None);
        assert_eq!(data.pin("missing"), None);
        data.profiles[0].pin = Some(Vec::new());
        assert_eq!(data.pin("bob"), None, "an empty PIN is no PIN");
        assert!(data.find("bob").is_some());
        assert!(!data.is_empty());
    }

    fn lobby(id: &str, multi_user: bool) -> Lobby {
        Lobby {
            connected_sessions: Vec::new(),
            icon_png_path: None,
            id: id.to_string(),
            multi_user,
            name: "Lobby".to_string(),
            pin_required: false,
            runner: Runner::Cmd(AppCmd {
                run_cmd: String::new(),
                type_: AppCmdType::Process,
            }),
            started_by_profile_id: "profile-1".to_string(),
            stop_when_everyone_leaves: false,
        }
    }
}
