//! Wolf's live event stream (`GET /api/v1/events`): one listener for the whole run.
//!
//! Wolf has one global stream, so Wolf UI keeps one connection open from the moment services
//! start and applies every event in [`apply`], whatever screen is showing: lobby lists stay
//! current on every screen, Settings hears pair requests because it is the screen that lists
//! them (not because some other screen's listener happened to still be running), and the apps
//! screen learns when this session is streaming a game instead of Wolf UI.
//!
//! While the stream is healthy the task sleeps in a socket read: Wolf's 15 s keepalive comments
//! wake only the tokio thread, never the UI. An event that changes nothing the view reads does
//! not rebuild it.
//!
//! Wolf does not replay events, so when the stream comes back after dropping, what it may have
//! missed is fetched once ([`resync`]): the lobby list, and the pending pair requests when the
//! settings page is listing them.

use std::time::Duration;

use rune::Tx;
use wolf_api::events::WolfEvent;
use wolf_api::lobbies::Lobby;

use crate::api::Update;
use crate::domain::{apps, pairing, profiles};
use crate::state::State;

/// How long to wait before reconnecting after the stream ends (Wolf restarted, or the
/// stream's request timeout elapsed). Tests reconnect at once.
const RECONNECT_DELAY: Duration = if cfg!(test) {
    Duration::from_millis(50)
} else {
    Duration::from_secs(5)
};

/// Start the process-lifetime listener. Called once, from `on_services_started`.
pub fn start_listener(s: &State) {
    let Some(api) = s.api.clone() else {
        return;
    };
    api.spawn(|client, handle| async move {
        let mut reconnecting = false;
        loop {
            let events = handle.clone();
            let opened = handle.clone();
            let result = client
                .events()
                .listen_with_open(
                    move || {
                        if reconnecting {
                            opened.update_if(|s, tx| {
                                let changed = resync(s);
                                crate::api::commit(s, tx, changed.into())
                            });
                        }
                    },
                    move |event| {
                        events.update_if(move |s, tx| {
                            let update = apply(s, tx, &event);
                            crate::api::commit(s, tx, update)
                        });
                    },
                )
                .await;
            if let Err(error) = result {
                tracing::warn!(%error, "Wolf event stream ended");
            }
            // Events sent while disconnected are lost. Forget where this session was rather
            // than risk believing a game still covers Wolf UI: at worst the apps screen keeps
            // refreshing while a game runs, never the other way round. The resync after the
            // reconnect finds it again.
            handle.update_if(|s, tx| {
                if s.domain.joined_lobby.take().is_some() {
                    tx.request_poll();
                }
                false
            });
            reconnecting = true;
            tokio::time::sleep(RECONNECT_DELAY).await;
        }
    });
}

/// The stream is back after dropping: fetch what its lost events would have said. The lobby list
/// lands in [`apply_lobby_list`]; pending pair requests reload when Settings lists them. Returns
/// whether that changed what is on screen now.
fn resync(s: &mut State) -> bool {
    if let Some(api) = s.api.clone() {
        api.run(
            |client| async move { client.lobbies().list().await },
            |s, tx, result| match result {
                Ok(response) => apply_lobby_list(s, tx, response.lobbies).into(),
                Err(error) => {
                    tracing::warn!(%error, "failed to resync lobbies after the event stream dropped");
                    Update::Unchanged
                }
            },
        );
    }
    pairing::on_pair_requested(s)
}

/// Wolf's whole lobby list replaces every list that shows lobbies, and says which lobby (if any)
/// this session is streaming. Returns whether anything on screen changed.
fn apply_lobby_list(s: &mut State, tx: &mut Tx, lobbies: Vec<Lobby>) -> bool {
    if let Ok(session_id) = &s.domain.session_id {
        let joined = lobbies
            .iter()
            .find(|lobby| lobby.connected_sessions.contains(session_id))
            .map(|lobby| lobby.id.clone());
        if s.domain.joined_lobby != joined {
            s.domain.joined_lobby = joined;
            // The apps screen's refresh timer pauses or resumes.
            tx.request_poll();
        }
    }

    let mut apps_changed = false;
    for data in s.domain.loaded_apps_mut() {
        if data.lobbies != lobbies {
            data.lobbies.clone_from(&lobbies);
            apps_changed = true;
        }
    }
    if apps_changed {
        s.domain.apps_revision = s.domain.apps_revision.wrapping_add(1);
    }

    let lobbies = profiles::multi_user_lobbies(lobbies);
    let listed = s.domain.lobbies != lobbies;
    if listed {
        s.domain.lobbies = lobbies;
    }
    listed | apps_changed
}

/// Apply one Wolf event to every place that shows it. Returns what changed.
pub fn apply(s: &mut State, tx: &mut Tx, event: &WolfEvent) -> Update {
    if let WolfEvent::PairRequested(_) = event {
        return pairing::on_pair_requested(s).into();
    }

    let changed = apply_lobby_event(s, event);
    if follow_this_session(s, event) {
        // Nothing on screen changes, but the apps screen's refresh timer pauses or resumes.
        tx.request_poll();
    }
    changed.into()
}

/// Apply a lobby event to every lobby list: the profiles screen's and each loaded library's.
/// Bumps `apps_revision` when a library's list changed, so its cached cards rebuild. Returns
/// whether anything changed.
pub fn apply_lobby_event(s: &mut State, event: &WolfEvent) -> bool {
    let listed = profiles::apply_profiles_lobby_event(&mut s.domain.lobbies, event);
    let mut apps_changed = false;
    for (profile_id, remote) in &mut s.domain.profile_apps {
        if let Some(data) = remote.data.ready_mut() {
            apps_changed |= apps::apply_profile_lobby_event(profile_id, &mut data.lobbies, event);
        }
    }
    if apps_changed {
        s.domain.apps_revision = s.domain.apps_revision.wrapping_add(1);
    }
    listed | apps_changed
}

/// Track whether this session is streaming a lobby: Wolf moves the Moonlight stream to the
/// lobby's compositor and leaves Wolf UI's window running unseen, so this, not the window's
/// visibility, is what says the player can't see Wolf UI. Returns whether it changed.
fn follow_this_session(s: &mut State, event: &WolfEvent) -> bool {
    let Ok(session_id) = &s.domain.session_id else {
        return false;
    };
    let next = match event {
        WolfEvent::LobbyJoined(joined) if joined.moonlight_session_id == *session_id => {
            Some(joined.lobby_id.clone())
        }
        WolfEvent::LobbyLeft(left) if left.moonlight_session_id == *session_id => None,
        WolfEvent::LobbyStopped(lobby_id) if s.domain.joined_lobby.as_ref() == Some(lobby_id) => {
            None
        }
        _ => return false,
    };
    if s.domain.joined_lobby == next {
        return false;
    }
    s.domain.joined_lobby = next;
    true
}

#[cfg(test)]
mod tests {
    use wolf_api::types::{JoinLobbyEvent, LeaveLobbyEvent};

    use super::*;
    use crate::domain::Loadable;

    fn joined(session: &str, lobby: &str) -> WolfEvent {
        WolfEvent::LobbyJoined(JoinLobbyEvent {
            lobby_id: lobby.to_string(),
            moonlight_session_id: session.to_string(),
            pin: None,
        })
    }

    fn left(session: &str, lobby: &str) -> WolfEvent {
        WolfEvent::LobbyLeft(LeaveLobbyEvent {
            lobby_id: lobby.to_string(),
            moonlight_session_id: session.to_string(),
        })
    }

    #[test]
    fn this_sessions_joins_and_leaves_are_followed_and_others_ignored() {
        let mut s = State::default();
        s.domain.session_id = Ok("42".to_string());
        let mut tx = Tx::default();

        apply(&mut s, &mut tx, &joined("7", "other"));
        assert_eq!(s.domain.joined_lobby, None, "another session's join");

        apply(&mut s, &mut tx, &joined("42", "game"));
        assert_eq!(s.domain.joined_lobby.as_deref(), Some("game"));
        assert!(s.domain.in_lobby());

        apply(&mut s, &mut tx, &left("42", "game"));
        assert_eq!(s.domain.joined_lobby, None);

        apply(&mut s, &mut tx, &joined("42", "game"));
        apply(
            &mut s,
            &mut tx,
            &WolfEvent::LobbyStopped("game".to_string()),
        );
        assert_eq!(s.domain.joined_lobby, None, "a stopped lobby sends us back");
    }

    #[test]
    fn a_lobby_event_updates_every_loaded_list_at_once() {
        let mut s = State::default();
        crate::dev::fixtures::fill(&mut s);
        let stress = crate::dev::fixtures::STRESS_PROFILE_ID;
        let revision = s.domain.apps_revision;
        let mut tx = Tx::default();

        let update = apply(
            &mut s,
            &mut tx,
            &WolfEvent::LobbyStopped("fixture-lobby-arcade".to_string()),
        );
        assert!(matches!(update, Update::Changed));
        assert!(
            s.domain
                .apps_ready(stress)
                .is_some_and(|data| data.lobbies.iter().all(|l| l.id != "fixture-lobby-arcade"))
        );
        assert_ne!(s.domain.apps_revision, revision, "app cards rebuild");

        let update = apply(&mut s, &mut tx, &WolfEvent::Other("keepalive".into()));
        assert!(
            matches!(update, Update::Unchanged),
            "noise rebuilds nothing"
        );
        let update = apply(
            &mut s,
            &mut tx,
            &WolfEvent::LobbyStopped("not-listed".to_string()),
        );
        assert!(matches!(update, Update::Unchanged));
        assert!(matches!(s.domain.apps(stress), Some(Loadable::Ready(_))));
    }

    #[test]
    fn a_resync_that_finds_nothing_new_rebuilds_nothing() {
        let mut s = State::default();
        crate::dev::fixtures::fill(&mut s);
        let mut tx = Tx::default();
        let lobbies = crate::dev::fixtures::lobbies();
        apply_lobby_list(&mut s, &mut tx, lobbies.clone());
        let revision = s.domain.apps_revision;

        assert!(!apply_lobby_list(&mut s, &mut tx, lobbies));
        assert_eq!(s.domain.apps_revision, revision, "the cards stay cached");
        assert!(
            apply_lobby_list(&mut s, &mut tx, Vec::new()),
            "every lobby stopped"
        );
        assert!(s.domain.lobbies.is_empty());
        assert!(s.domain.loaded_apps().all(|data| data.lobbies.is_empty()));
    }
}
