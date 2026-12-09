//! Product logic for the launcher: what Wolf's data means, which requests screens make, and
//! which outcomes the UI reports.
//!
//! Everything here is plain Rust over [`State`]: async loads write through
//! [`crate::api::Api`] and land in [`DomainState`], live Wolf events arrive on one listener for
//! the whole run ([`events`]), and finished actions arrive as an [`Outcome`] for the UI
//! layer to turn into toasts, focus and dialog changes. Nothing here reaches into screens,
//! dialogs or toasts. Screens render [`Loadable`] states instead of guessing.
//!
//! ## Screen entry points
//!
//! - Profiles: [`load_profiles`], [`join_lobby`], [`stop_lobby`],
//!   [`session::stop_current_session`].
//! - Apps: [`load_apps`], [`run_app_action`], [`apps::refresh_apps`].
//! - Settings: [`device::load_device`], [`device::save_device_choice`],
//!   [`settings::load_wolf_ui_image`], [`settings::update_wolf_ui_image`],
//!   [`pairing::load_requests`], [`pairing::submit_pin`]. Each takes its
//!   [`crate::permissions`] grant.

pub mod app_actions;
pub mod apps;
pub mod device;
pub mod events;
pub mod image_pulls;
pub mod loadable;
pub mod pairing;
pub mod profiles;
pub mod session;
pub mod settings;

use std::collections::HashMap;

use wolf_api::lobbies::Lobby;

pub use app_actions::{
    LobbyAction, PendingAppAction, PendingLobbyAction, join_lobby, run_app_action, stop_lobby,
};
pub use apps::{AppAction, AppCardData, AppsData, load_apps};
pub use image_pulls::{ImagePullsState, PullKind, PullOutcome};
pub use loadable::{Loadable, Remote};
pub use profiles::{ProfilesData, load_profiles};
pub use session::stop_current_session;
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
    /// The End session request settled (or could not be sent: no session id).
    SessionStopped(Result<(), String>),
}

/// All domain data for one app run, outliving the screen that loaded it.
pub struct DomainState {
    /// Profile list plus whether it is loading or failed. Going back to Profiles shows the loaded
    /// list at once and refreshes it behind the scenes.
    pub profiles: Remote<ProfilesData>,
    /// Multi-user lobbies shown on the profiles screen. Kept live by [`events`].
    pub lobbies: Vec<Lobby>,
    /// Per-profile apps, keyed by profile id. Coming back to a library shows it at once and
    /// refreshes it behind the scenes, one request per profile at a time.
    pub profile_apps: HashMap<String, Remote<AppsData>>,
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
    /// The lobby this session is streaming instead of Wolf UI (a game the player launched), from
    /// Wolf's join/leave events. While set, nobody can see Wolf UI.
    pub joined_lobby: Option<String>,
}

impl Default for DomainState {
    fn default() -> Self {
        Self {
            profiles: Remote::default(),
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
            joined_lobby: None,
        }
    }
}

impl DomainState {
    /// The ready profile list, if loaded.
    pub fn profiles_ready(&self) -> Option<&ProfilesData> {
        self.profiles.data.ready()
    }

    /// The loadable for one profile's apps.
    pub fn apps(&self, profile_id: &str) -> Option<&Loadable<AppsData>> {
        self.profile_apps.get(profile_id).map(|remote| &remote.data)
    }

    /// Whether a load or refresh of `profile_id`'s apps is out.
    #[cfg(test)]
    pub fn apps_in_flight(&self, profile_id: &str) -> bool {
        self.profile_apps
            .get(profile_id)
            .is_some_and(Remote::in_flight)
    }

    /// Every library that has loaded, whichever profile it belongs to.
    pub fn loaded_apps(&self) -> impl Iterator<Item = &AppsData> {
        self.profile_apps
            .values()
            .filter_map(|remote| remote.data.ready())
    }

    pub fn loaded_apps_mut(&mut self) -> impl Iterator<Item = &mut AppsData> {
        self.profile_apps
            .values_mut()
            .filter_map(|remote| remote.data.ready_mut())
    }

    /// Whether this session is streaming a game (a lobby) rather than Wolf UI.
    pub fn in_lobby(&self) -> bool {
        self.joined_lobby.is_some()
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

/// Called once when the API is available: env flags, first loads, the live event stream.
pub fn on_services_started(s: &mut State) {
    s.domain.permissions = crate::permissions::Permissions::from_env();
    s.domain.auto_update_enabled = settings::auto_update_enabled();
    s.domain.session_id = session::current_session_id();

    profiles::load_profiles(s);
    events::start_listener(s);
    if s.domain.auto_update_enabled {
        settings::startup_auto_update(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_domain_state_is_empty_until_loaded() {
        let s = State::default();

        assert!(s.domain.profiles.data.is_not_loaded());
        assert!(s.domain.lobbies.is_empty());
        assert!(s.domain.profile_apps.is_empty());
        assert!(!s.domain.stopping_session);
        assert!(s.domain.pending_app_action.is_none());
        assert!(!s.domain.pulls.is_active());
        assert!(s.domain.wolf_ui_image.data.is_not_loaded());
        assert_eq!(s.domain.pull_progress("ghcr.io/x/y:latest"), 0);
        assert_eq!(s.domain.pull_outcome("ghcr.io/x/y:latest"), None);
        assert!(!s.domain.in_lobby());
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
        assert!(
            session::stop_current_session(&mut s).is_some(),
            "no session id to stop"
        );
        events::start_listener(&s);

        assert!(s.domain.profiles.data.is_not_loaded());
        assert!(!s.domain.profiles.in_flight());
        assert!(s.domain.profile_apps.is_empty());
        assert!(s.domain.wolf_ui_image.data.is_not_loaded());
        assert!(!s.domain.stopping_session);
    }
}
