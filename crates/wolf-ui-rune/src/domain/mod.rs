//! Product logic ported from `crates/wolf-ui/src/domain` without Dioxus.
//!
//! Everything here is plain Rust over [`State`]: async loads write through
//! [`crate::api::Api`] and land in [`DomainState`], live Wolf events are pushed by one cancellable
//! SSE task per screen, and failures become toasts. Screens render [`Loadable`] states instead of
//! guessing.
//!
//! ## Screen entry points
//!
//! - Profiles: [`load_profiles`], [`start_lobby_listener`] with [`LobbyScope::Profiles`],
//!   [`join_lobby`], [`stop_lobby`], [`session::stop_current_session`].
//! - Apps: [`open_profile_apps`], [`load_apps`], [`run_app_action`], [`refresh_apps`].
//! - Settings: [`device::load_device`], [`device::save_device_choice`],
//!   [`settings::load_wolf_ui_image`], [`settings::update_wolf_ui_image`],
//!   [`pairing::load_requests`], [`pairing::submit_pin`]. Each takes its
//!   [`crate::permissions`] grant.

pub mod app_actions;
pub mod apps;
pub mod device;
pub mod image_pulls;
#[cfg(test)]
mod live_tests;
pub mod loadable;
pub mod pairing;
pub mod profiles;
pub mod session;
pub mod settings;

use std::collections::HashMap;

use wolf_api::lobbies::Lobby;

#[allow(unused_imports)] // re-exported for the screen agents
pub use app_actions::{
    LobbyAction, PendingAppAction, PendingLobbyAction, join_lobby, run_app_action, stop_lobby,
};
#[allow(unused_imports)]
pub use apps::{
    AppAction, AppCardData, AppFilter, AppStatus, AppStatusKind, AppStatusTone, AppsData,
};
#[allow(unused_imports)]
pub use apps::{load_apps, refresh_apps};
#[allow(unused_imports)]
pub use image_pulls::{ImagePullsState, PullKind, PullOutcome};
pub use loadable::{Loadable, Remote};
#[allow(unused_imports)]
pub use profiles::{ProfilesData, load_profiles};
#[allow(unused_imports)]
pub use session::stop_current_session;
#[allow(unused_imports)]
pub use settings::{WolfUiImageState, load_wolf_ui_image, update_wolf_ui_image};

use crate::state::State;

/// A finished background action, for the UI layer to react to: the toast that reports it, the
/// dialog it closes, where focus goes. The domain records the result in [`DomainState`] first and
/// never reaches into screens, dialogs or toasts itself; [`crate::state::react`] is the one place
/// that decides what each outcome means on screen.
#[derive(Debug)]
pub enum Outcome {
    /// A profile's apps landed. `first`: the screen's initial load (not a refresh). `changed`:
    /// the library differs from what was on screen.
    AppsLoaded {
        profile_id: String,
        first: bool,
        changed: bool,
    },
    AppAction {
        profile_id: String,
        app_id: String,
        action: AppAction,
        result: Result<(), app_actions::ActionError>,
    },
    LobbyAction {
        lobby_id: String,
        action: LobbyAction,
        result: Result<(), app_actions::ActionError>,
    },
    Paired {
        request: pairing::PairRequest,
        outcome: pairing::PairOutcome,
    },
    /// Wolf did not save a device setting; the old value is back on screen.
    DeviceSaveFailed(device::DeviceSetting),
    PullFinished {
        kind: PullKind,
        title: String,
        outcome: PullOutcome,
    },
}

/// All domain data for one app run. The only Dioxus-era context values that survive are these.
pub struct DomainState {
    /// Profile list plus whether it is loading or failed.
    pub profiles: Loadable<ProfilesData>,
    /// Multi-user lobbies shown on the profiles screen. Kept live by the SSE listener.
    pub lobbies: Vec<Lobby>,
    /// Per-profile apps, keyed by profile id so going back and forth does not refetch.
    pub profile_apps: HashMap<String, Loadable<AppsData>>,
    /// `WOLF_SESSION_ID` captured at startup: the Moonlight session this UI belongs to.
    pub session_id: Result<String, String>,
    /// What the admin lets players change (`WOLF_UI_SETTINGS`). Nothing by default.
    pub permissions: crate::permissions::Permissions,
    pub auto_update_enabled: bool,
    /// An "End session" request is in flight.
    pub stopping_session: bool,
    /// An app dialog action is in flight.
    pub pending_app_action: Option<PendingAppAction>,
    /// A lobby dialog action is in flight.
    pub pending_lobby_action: Option<PendingLobbyAction>,
    /// Docker image pulls (download / update) and their progress.
    pub pulls: ImagePullsState,
    /// Bumped whenever data that changes an app card changes: a profile's apps response, its
    /// lobby list, or a finished image pull. The apps screen keys its cached card view models on
    /// it, so focus moves never rebuild the list and real changes always do.
    pub apps_revision: u64,
    /// The Wolf UI image shown on the settings page.
    pub wolf_ui_image: Remote<WolfUiImageState>,
    /// This device's Wolf client settings and stream summary (settings page).
    pub device: Remote<device::Device>,
    /// Moonlight clients waiting to pair, and the attempt in flight (settings page).
    pub pairing: pairing::PairingData,
    /// Bumped whenever the lobby listener is replaced, so stale tasks never write state.
    lobby_generation: u64,
    /// Cancelled (aborted) when replaced or when the screen closes.
    lobby_task: Option<crate::api::Task>,
}

impl Default for DomainState {
    fn default() -> Self {
        Self {
            profiles: Loadable::NotLoaded,
            lobbies: Vec::new(),
            profile_apps: HashMap::new(),
            session_id: session::current_session_id(),
            permissions: crate::permissions::Permissions::none(),
            auto_update_enabled: settings::auto_update_enabled(),
            stopping_session: false,
            pending_app_action: None,
            pending_lobby_action: None,
            pulls: ImagePullsState::default(),
            apps_revision: 0,
            wolf_ui_image: Remote::default(),
            device: Remote::default(),
            pairing: pairing::PairingData::default(),
            lobby_generation: 0,
            lobby_task: None,
        }
    }
}

impl DomainState {
    /// The ready profile list, if loaded.
    pub fn profiles_ready(&self) -> Option<&ProfilesData> {
        self.profiles.ready()
    }

    /// The loadable for one profile's apps.
    pub fn apps(&self, profile_id: &str) -> Option<&Loadable<AppsData>> {
        self.profile_apps.get(profile_id)
    }

    /// The ready data for one profile's apps.
    pub fn apps_ready(&self, profile_id: &str) -> Option<&AppsData> {
        self.apps(profile_id).and_then(Loadable::ready)
    }

    /// The PIN protecting `profile_id`'s lobbies, when the profiles are loaded.
    pub fn profile_pin(&self, profile_id: &str) -> Option<Vec<i64>> {
        self.profiles_ready().and_then(|data| data.pin(profile_id))
    }

    /// Whether an image is being pulled right now.
    pub fn is_pulling(&self, image: &str) -> bool {
        self.pulls.is_pulling(image)
    }

    /// Whole-percent progress for an active pull.
    #[cfg(test)]
    pub fn pull_progress(&self, image: &str) -> u8 {
        self.pulls.progress(image)
    }

    /// Latest outcome for an image, if it was ever pulled.
    #[cfg(test)]
    pub fn pull_outcome(&self, image: &str) -> Option<PullOutcome> {
        self.pulls.outcome(image)
    }
}

/// What a lobby listener watches: the profiles screen's multi-user lobbies, or one profile's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LobbyScope {
    Profiles,
    Profile(String),
}

/// Called once when the API is available: env flags, first loads, the live lobby stream.
pub fn on_services_started(s: &mut State) {
    s.domain.permissions = crate::permissions::Permissions::from_env();
    s.domain.auto_update_enabled = settings::auto_update_enabled();
    s.domain.session_id = session::current_session_id();

    profiles::load_profiles(s);
    start_lobby_listener(s, LobbyScope::Profiles);
    if s.domain.auto_update_enabled {
        settings::startup_auto_update(s);
    }
}

/// Entering a profile's apps screen: load its apps and watch its lobbies.
pub fn open_profile_apps(s: &mut State, profile_id: &str) {
    apps::load_apps(s, profile_id);
    start_lobby_listener(s, LobbyScope::Profile(profile_id.to_string()));
}

/// Leaving the apps screen: stop watching that profile's lobbies (the next screen starts its own).
pub fn close_profile_apps(s: &mut State) {
    stop_lobby_listener(s);
}

/// (Re)subscribe to Wolf's live lobby events for `scope`.
///
/// One listener at a time: replacing it cancels the previous task, and the generation counter
/// makes any update it already queued a no-op. The task is also a reconnect loop: if the event
/// stream ends (Wolf restarted), it waits five seconds and resubscribes. It draws nothing while
/// the stream is healthy.
pub fn start_lobby_listener(s: &mut State, scope: LobbyScope) {
    let Some(api) = s.api.clone() else {
        return;
    };
    s.domain.lobby_generation = s.domain.lobby_generation.wrapping_add(1);
    let generation = s.domain.lobby_generation;
    s.domain.lobby_task = None;

    let task = api.spawn_cancellable(move |client, handle, cancel| async move {
        while !cancel.is_cancelled() {
            let event_scope = scope.clone();
            let event_handle = handle.clone();
            let result = client
                .events()
                .listen(move |event| {
                    let scope = event_scope.clone();
                    let handle = event_handle.clone();
                    handle.update(move |s, tx| {
                        if s.domain.lobby_generation != generation {
                            return;
                        }
                        // The settings page lists pending pair requests; this stream is the
                        // only thing that says a new one arrived, so nothing has to poll.
                        if matches!(event, wolf_api::events::WolfEvent::PairRequested(_)) {
                            pairing::on_pair_requested(s);
                            return;
                        }
                        let changed = match &scope {
                            LobbyScope::Profiles => {
                                profiles::apply_profiles_lobby_event(&mut s.domain.lobbies, &event)
                            }
                            LobbyScope::Profile(profile_id) => s
                                .domain
                                .profile_apps
                                .get_mut(profile_id)
                                .and_then(Loadable::ready_mut)
                                .is_some_and(|data| {
                                    apps::apply_profile_lobby_event(
                                        profile_id,
                                        &mut data.lobbies,
                                        &event,
                                    )
                                }),
                        };
                        if changed {
                            s.domain.apps_revision = s.domain.apps_revision.wrapping_add(1);
                            tx.instant();
                        }
                    });
                })
                .await;

            if let Err(error) = result {
                tracing::warn!(%error, "lobby event stream ended");
            }
            if cancel.is_cancelled() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        }
    });
    s.domain.lobby_task = Some(task);
}

/// Stop the live lobby listener without starting another.
pub fn stop_lobby_listener(s: &mut State) {
    s.domain.lobby_generation = s.domain.lobby_generation.wrapping_add(1);
    s.domain.lobby_task = None;
}

/// Bumped by [`start_lobby_listener`] / [`stop_lobby_listener`]; read by tests.
#[cfg(test)]
pub fn lobby_generation(s: &State) -> u64 {
    s.domain.lobby_generation
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_domain_state_is_empty_until_loaded() {
        let s = State::default();

        assert!(s.domain.profiles.is_not_loaded());
        assert!(s.domain.lobbies.is_empty());
        assert!(s.domain.profile_apps.is_empty());
        assert!(!s.domain.stopping_session);
        assert!(s.domain.pending_app_action.is_none());
        assert!(!s.domain.pulls.is_active());
        assert!(s.domain.wolf_ui_image.data.is_not_loaded());
        assert_eq!(s.domain.pull_progress("ghcr.io/x/y:latest"), 0);
        assert_eq!(s.domain.pull_outcome("ghcr.io/x/y:latest"), None);
        assert_eq!(lobby_generation(&s), 0);
    }

    #[test]
    fn loads_do_nothing_without_an_api() {
        let mut s = State::default();

        profiles::load_profiles(&mut s);
        apps::load_apps(&mut s, "stress");
        apps::refresh_apps(&mut s, "stress");
        let update = crate::permissions::Permissions::all().update.unwrap();
        settings::load_wolf_ui_image(&mut s, update);
        settings::update_wolf_ui_image(&mut s, update);
        session::stop_current_session(&mut s, &mut rune::Tx::default());
        start_lobby_listener(&mut s, LobbyScope::Profiles);

        assert!(s.domain.profiles.is_not_loaded());
        assert!(s.domain.profile_apps.is_empty());
        assert!(s.domain.wolf_ui_image.data.is_not_loaded());
        assert!(!s.domain.stopping_session);
        assert_eq!(lobby_generation(&s), 0);
    }
}
