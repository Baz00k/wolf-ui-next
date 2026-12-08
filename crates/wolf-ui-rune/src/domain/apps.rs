//! Apps screen data: a profile's apps, their live status, the actions each offers, and the
//! lobbies started from them. Ported from `crates/wolf-ui/src/domain/apps.rs` without Dioxus.

use std::collections::HashMap;

use wolf_api::events::WolfEvent;
use wolf_api::lobbies::Lobby;
use wolf_api::profiles::{App, AppListResponse};
use wolf_api::types::{AppDocker, Runner};

use crate::state::State;

/// Shown when a profile's apps cannot be fetched. Same wording as the Dioxus app.
pub const APPS_LOAD_ERROR: &str =
    "Apps could not be loaded. Check that Wolf is running, then try again.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppFilter {
    #[default]
    Available,
    Alphabetical,
}

impl AppFilter {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Available => "Available",
            Self::Alphabetical => "A-Z",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Available => Self::Alphabetical,
            Self::Alphabetical => Self::Available,
        }
    }
}

/// Ported from the Dioxus `filter_label` helper.
pub fn filter_label(filter: AppFilter) -> &'static str {
    filter.label()
}

/// What the app card shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppStatusKind {
    Ready,
    Playing,
    MissingImage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppStatusTone {
    Ready,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppStatus {
    pub kind: AppStatusKind,
    pub label: String,
    pub tone: AppStatusTone,
}

/// The dialog actions an app offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppAction {
    Start,
    Connect,
    StartCoop,
    Stop,
    CheckUpdate,
    Download,
}

impl AppAction {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Start => "Start",
            Self::Connect => "Connect",
            Self::StartCoop => "Start Co-op",
            Self::Stop => "Stop",
            Self::CheckUpdate => "Check for Update",
            Self::Download => "Download",
        }
    }

    /// Actions that start an image pull instead of a lobby request.
    pub const fn is_pull(self) -> bool {
        matches!(self, Self::CheckUpdate | Self::Download)
    }

    pub const fn pull_kind(self) -> Option<crate::domain::image_pulls::PullKind> {
        match self {
            Self::CheckUpdate => Some(crate::domain::image_pulls::PullKind::Update),
            Self::Download => Some(crate::domain::image_pulls::PullKind::Download),
            _ => None,
        }
    }
}

/// One app card, ready for a screen to render.
#[derive(Debug, Clone, PartialEq)]
pub struct AppCardData {
    pub id: String,
    pub title: String,
    /// "Docker" or "Process".
    pub runner: String,
    pub source: App,
    pub status: AppStatus,
    pub supports_hdr: bool,
    /// Cover image src once the images layer has resolved it.
    pub cover_src: Option<String>,
}

/// A profile's apps plus the lobbies and Docker image availability that decide their status.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AppsData {
    pub apps: Vec<App>,
    pub lobbies: Vec<Lobby>,
    /// Whether each referenced Docker image exists locally. Missing entries count as present.
    pub images: HashMap<String, bool>,
}

impl AppsData {
    pub fn is_empty(&self) -> bool {
        self.apps.is_empty()
    }

    pub fn find(&self, app_id: &str) -> Option<&App> {
        self.apps.iter().find(|app| app.id == app_id)
    }
}

/// Fetch a profile's apps and lobbies and check every Docker image once.
///
/// Image inspection failures count as "present" so an unreachable Docker daemon never hides apps.
pub async fn fetch_apps(api: &wolf_api::WolfApi, profile_id: &str) -> Result<AppsData, String> {
    let response = api.profiles().apps(profile_id).await.map_err(|error| {
        tracing::warn!(profile_id, %error, "failed to load profile apps");
        APPS_LOAD_ERROR.to_string()
    })?;
    let lobby_response = api.lobbies().list().await.map_err(|error| {
        tracing::warn!(profile_id, %error, "failed to load lobbies");
        APPS_LOAD_ERROR.to_string()
    })?;
    let images = image_availability(api, &response.apps).await;

    Ok(AppsData {
        apps: response.apps,
        lobbies: lobby_response.lobbies,
        images,
    })
}

/// First load or retry for one profile's apps.
pub fn load_apps(s: &mut State, profile_id: &str) {
    let profile_id = profile_id.to_string();
    if s.domain
        .profile_apps
        .get(&profile_id)
        .is_some_and(|loadable| loadable.is_loading())
    {
        return;
    }
    let Some(api) = s.api.clone() else {
        return;
    };

    s.domain
        .profile_apps
        .insert(profile_id.clone(), crate::domain::Loadable::Loading);
    api.run(
        move |client| {
            let profile_id = profile_id.clone();
            async move {
                let result = fetch_apps(&client, &profile_id).await;
                (profile_id, result)
            }
        },
        |s, tx, (profile_id, result)| {
            match result {
                Ok(data) => {
                    s.domain
                        .profile_apps
                        .insert(profile_id, crate::domain::Loadable::Ready(data));
                }
                Err(message) => {
                    s.domain
                        .profile_apps
                        .insert(profile_id, crate::domain::Loadable::Failed(message));
                }
            }
            tx.instant();
        },
    );
}

/// Refresh after an action without showing the loading state again (keeps the screen stable).
pub fn refresh_apps(s: &mut State, profile_id: &str) {
    let profile_id = profile_id.to_string();
    let Some(api) = s.api.clone() else {
        return;
    };
    api.run(
        move |client| {
            let profile_id = profile_id.clone();
            async move {
                let result = fetch_apps(&client, &profile_id).await;
                (profile_id, result)
            }
        },
        |s, tx, (profile_id, result)| {
            match result {
                Ok(data) => {
                    s.domain
                        .profile_apps
                        .insert(profile_id, crate::domain::Loadable::Ready(data));
                }
                Err(message) => {
                    tracing::warn!(profile_id, %message, "apps refresh failed");
                }
            }
            tx.instant();
        },
    );
}

/// `s.domain.profile_apps` entry for `profile_id`, if ready.
pub fn ready<'a>(s: &'a State, profile_id: &str) -> Option<&'a AppsData> {
    s.domain
        .profile_apps
        .get(profile_id)
        .and_then(|loadable| loadable.ready())
}

/// Cards for a ready apps dataset, sorted by the active filter.
pub fn app_cards(data: &AppsData, profile_id: &str, filter: AppFilter) -> Vec<AppCardData> {
    sorted_apps(
        profile_id,
        data.apps.clone(),
        &data.lobbies,
        &data.images,
        &HashMap::new(),
        filter,
    )
}

/// Sorts apps for display and attaches status. Availability first, alphabetical option.
pub fn sorted_apps(
    profile_id: &str,
    apps: Vec<App>,
    lobbies: &[Lobby],
    images: &HashMap<String, bool>,
    covers: &HashMap<String, String>,
    filter: AppFilter,
) -> Vec<AppCardData> {
    let mut apps = apps
        .into_iter()
        .map(|app| app_card_data(profile_id, app, lobbies, images, covers))
        .collect::<Vec<_>>();

    match filter {
        AppFilter::Available => {
            apps.sort_by_key(|app| !matches!(app.status.tone, AppStatusTone::Ready));
        }
        AppFilter::Alphabetical => apps.sort_by_key(|app| app.title.to_lowercase()),
    }

    apps
}

/// Which dialog actions an app offers.
pub fn app_actions(app: &AppCardData) -> Vec<AppAction> {
    if app.status.kind == AppStatusKind::MissingImage {
        return vec![AppAction::Download];
    }

    let mut actions = if app.status.kind == AppStatusKind::Playing {
        vec![AppAction::Connect, AppAction::Stop]
    } else {
        vec![AppAction::Start, AppAction::StartCoop]
    };
    if docker_image(&app.source).is_some() {
        actions.push(AppAction::CheckUpdate);
    }
    actions
}

/// Apply a live Wolf event to one profile's lobby list. Returns whether anything changed.
pub fn apply_profile_lobby_event(
    profile_id: &str,
    lobbies: &mut Vec<Lobby>,
    event: &WolfEvent,
) -> bool {
    match event {
        WolfEvent::LobbyCreated(lobby) if lobby.started_by_profile_id == profile_id => {
            lobbies.retain(|item| item.id != lobby.id);
            lobbies.push((**lobby).clone());
            true
        }
        WolfEvent::LobbyStopped(lobby_id) => {
            let before = lobbies.len();
            lobbies.retain(|item| &item.id != lobby_id);
            lobbies.len() != before
        }
        _ => false,
    }
}

async fn image_availability(api: &wolf_api::WolfApi, apps: &[App]) -> HashMap<String, bool> {
    let images = apps
        .iter()
        .filter_map(docker_image)
        .fold(Vec::new(), |mut acc, image| {
            if !acc.contains(&image) {
                acc.push(image);
            }
            acc
        });

    let checks = images.into_iter().map(|image| async move {
        let exists = match api.docker().image_exists(image).await {
            Ok(exists) => exists,
            Err(error) => {
                tracing::warn!(image, %error, "failed to inspect Docker image");
                true
            }
        };
        (image.to_string(), exists)
    });

    futures_util::future::join_all(checks)
        .await
        .into_iter()
        .collect()
}

fn app_card_data(
    profile_id: &str,
    app: App,
    lobbies: &[Lobby],
    images: &HashMap<String, bool>,
    covers: &HashMap<String, String>,
) -> AppCardData {
    let image = docker_image(&app);
    let image_exists = image
        .and_then(|image| images.get(image))
        .copied()
        .unwrap_or(true);
    let running = lobbies
        .iter()
        .any(|lobby| is_app_lobby(profile_id, &app, lobby, false));
    let status = if running {
        AppStatus {
            kind: AppStatusKind::Playing,
            label: "Playing".to_string(),
            tone: AppStatusTone::Ready,
        }
    } else if !image_exists {
        AppStatus {
            kind: AppStatusKind::MissingImage,
            label: "Missing image".to_string(),
            tone: AppStatusTone::Warning,
        }
    } else {
        AppStatus {
            kind: AppStatusKind::Ready,
            label: "Ready".to_string(),
            tone: AppStatusTone::Ready,
        }
    };

    AppCardData {
        id: app.id.clone(),
        title: app.title.clone(),
        runner: runner_label(&app.runner).to_string(),
        status,
        supports_hdr: app.support_hdr,
        cover_src: covers.get(&app.id).cloned(),
        source: app,
    }
}

/// Whether a lobby was started for `app` by `profile_id` in the given mode.
pub fn is_app_lobby(profile_id: &str, app: &App, lobby: &Lobby, multi_user: bool) -> bool {
    lobby.started_by_profile_id == profile_id
        && lobby.multi_user == multi_user
        && (lobby.name == app.title || runner_matches(&app.runner, &lobby.runner))
}

fn runner_matches(app_runner: &Runner, lobby_runner: &Runner) -> bool {
    match (app_runner, lobby_runner) {
        (Runner::Docker(app), Runner::Docker(lobby)) => app.name == lobby.name,
        (Runner::Cmd(_), Runner::Cmd(_)) => false,
        _ => false,
    }
}

pub fn docker_image(app: &App) -> Option<&str> {
    docker_runner(app).map(|runner| runner.image.as_str())
}

fn docker_runner(app: &App) -> Option<&AppDocker> {
    match &app.runner {
        Runner::Docker(runner) => Some(runner),
        Runner::Cmd(_) => None,
    }
}

pub fn runner_label(runner: &Runner) -> &'static str {
    match runner {
        Runner::Docker(_) => "Docker",
        Runner::Cmd(_) => "Process",
    }
}

/// A profile's apps without a `ProfileListResponse` wrapper, for screens that only need the list.
pub fn app_list_response(data: &AppsData) -> AppListResponse {
    AppListResponse {
        success: true,
        apps: data.apps.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wolf_api::types::{AppCmd, AppCmdType, AppDockerType};

    #[test]
    fn sorted_apps_marks_running_and_missing_image_states() {
        let apps = vec![
            docker_app("steam", "Steam", "steam", "ghcr.io/wolf/steam"),
            cmd_app("retroarch", "RetroArch", "retroarch"),
        ];
        let lobbies = vec![lobby(
            "lobby-1",
            "profile-1",
            "Steam",
            docker_lobby_runner("steam"),
            false,
        )];
        let images = HashMap::from([("ghcr.io/wolf/steam".to_string(), false)]);
        let apps = sorted_apps(
            "profile-1",
            apps,
            &lobbies,
            &images,
            &HashMap::new(),
            AppFilter::Available,
        );

        assert!(matches!(apps[0].status.kind, AppStatusKind::Playing));
        assert!(matches!(apps[1].status.kind, AppStatusKind::Ready));
    }

    #[test]
    fn unavailable_apps_only_offer_download_action() {
        let apps = vec![docker_app("steam", "Steam", "steam", "ghcr.io/wolf/steam")];
        let images = HashMap::from([("ghcr.io/wolf/steam".to_string(), false)]);
        let app = sorted_apps(
            "profile-1",
            apps,
            &[],
            &images,
            &HashMap::new(),
            AppFilter::Available,
        )
        .into_iter()
        .next()
        .expect("app is present");

        assert!(matches!(app.status.kind, AppStatusKind::MissingImage));
        assert_eq!(app_actions(&app), vec![AppAction::Download]);
    }

    #[test]
    fn only_docker_apps_offer_update_action() {
        let apps = vec![
            docker_app("steam", "Steam", "steam", "ghcr.io/wolf/steam"),
            cmd_app("retroarch", "RetroArch", "retroarch"),
        ];
        let apps = sorted_apps(
            "profile-1",
            apps,
            &[],
            &HashMap::new(),
            &HashMap::new(),
            AppFilter::Alphabetical,
        );

        assert_eq!(
            app_actions(&apps[0]),
            vec![AppAction::Start, AppAction::StartCoop]
        );
        assert_eq!(
            app_actions(&apps[1]),
            vec![
                AppAction::Start,
                AppAction::StartCoop,
                AppAction::CheckUpdate
            ]
        );
    }

    #[test]
    fn lobbies_match_by_profile_mode_and_runner_identity() {
        let app = docker_app("steam", "Steam Big Picture", "steam", "ghcr.io/wolf/steam");
        let lobby = lobby(
            "lobby-1",
            "profile-1",
            "Different title",
            docker_lobby_runner("steam"),
            false,
        );

        assert!(is_app_lobby("profile-1", &app, &lobby, false));
        assert!(!is_app_lobby("other-profile", &app, &lobby, false));
        assert!(!is_app_lobby("profile-1", &app, &lobby, true));
    }

    #[test]
    fn process_lobby_only_marks_the_named_app_as_playing() {
        let run_cmd = "sh -c \"while :; do sleep 10; done\"";
        let apps = vec![
            cmd_app("process-1", "Process One", run_cmd),
            cmd_app("process-2", "Process Two", run_cmd),
        ];
        let lobbies = vec![lobby(
            "lobby-1",
            "profile-1",
            "Process One",
            Runner::Cmd(AppCmd {
                run_cmd: run_cmd.to_string(),
                type_: AppCmdType::Process,
            }),
            false,
        )];

        let apps = sorted_apps(
            "profile-1",
            apps,
            &lobbies,
            &HashMap::new(),
            &HashMap::new(),
            AppFilter::Alphabetical,
        );

        assert!(matches!(apps[0].status.kind, AppStatusKind::Playing));
        assert!(matches!(apps[1].status.kind, AppStatusKind::Ready));
    }

    #[test]
    fn available_filter_sorts_ready_apps_first() {
        let apps = vec![
            docker_app("missing", "Alpha", "alpha", "img/missing"),
            cmd_app("ready", "Zulu", "zulu"),
        ];
        let images = HashMap::from([("img/missing".to_string(), false)]);

        let apps = sorted_apps(
            "profile-1",
            apps,
            &[],
            &images,
            &HashMap::new(),
            AppFilter::Available,
        );

        assert_eq!(apps[0].id, "ready");
        assert_eq!(apps[1].id, "missing");
        assert_eq!(AppFilter::Available.next(), AppFilter::Alphabetical);
        assert_eq!(AppFilter::Alphabetical.next(), AppFilter::Available);
        assert_eq!(AppFilter::Available.label(), "Available");
        assert_eq!(AppFilter::Alphabetical.label(), "A-Z");
    }

    #[test]
    fn profile_lobby_events_only_touch_listed_lobbies() {
        let mut lobbies = vec![lobby(
            "lobby-1",
            "profile-1",
            "Steam",
            docker_lobby_runner("steam"),
            false,
        )];

        assert!(!apply_profile_lobby_event(
            "profile-1",
            &mut lobbies,
            &WolfEvent::LobbyStopped("lobby-2".to_string()),
        ));
        assert!(apply_profile_lobby_event(
            "profile-1",
            &mut lobbies,
            &WolfEvent::LobbyStopped("lobby-1".to_string()),
        ));
        assert!(lobbies.is_empty());

        assert!(!apply_profile_lobby_event(
            "profile-1",
            &mut lobbies,
            &WolfEvent::LobbyJoined(wolf_api::types::JoinLobbyEvent {
                lobby_id: "lobby-1".to_string(),
                moonlight_session_id: "session".to_string(),
                pin: None,
            }),
        ));
    }

    fn docker_app(id: &str, title: &str, name: &str, image: &str) -> App {
        App {
            av1_gst_pipeline: String::new(),
            h264_gst_pipeline: String::new(),
            hevc_gst_pipeline: String::new(),
            icon_png_path: None,
            id: id.to_string(),
            opus_gst_pipeline: String::new(),
            render_node: String::new(),
            runner: Runner::Docker(AppDocker {
                base_create_json: None,
                devices: Vec::new(),
                env: Vec::new(),
                image: image.to_string(),
                mounts: Vec::new(),
                name: name.to_string(),
                ports: Vec::new(),
                type_: AppDockerType::Docker,
            }),
            start_audio_server: false,
            start_virtual_compositor: false,
            support_hdr: false,
            title: title.to_string(),
        }
    }

    fn cmd_app(id: &str, title: &str, run_cmd: &str) -> App {
        App {
            av1_gst_pipeline: String::new(),
            h264_gst_pipeline: String::new(),
            hevc_gst_pipeline: String::new(),
            icon_png_path: None,
            id: id.to_string(),
            opus_gst_pipeline: String::new(),
            render_node: String::new(),
            runner: Runner::Cmd(AppCmd {
                run_cmd: run_cmd.to_string(),
                type_: AppCmdType::Process,
            }),
            start_audio_server: false,
            start_virtual_compositor: false,
            support_hdr: false,
            title: title.to_string(),
        }
    }

    fn lobby(id: &str, profile_id: &str, name: &str, runner: Runner, multi_user: bool) -> Lobby {
        Lobby {
            connected_sessions: Vec::new(),
            icon_png_path: None,
            id: id.to_string(),
            multi_user,
            name: name.to_string(),
            pin_required: false,
            runner,
            started_by_profile_id: profile_id.to_string(),
            stop_when_everyone_leaves: false,
        }
    }

    fn docker_lobby_runner(name: &str) -> Runner {
        Runner::Docker(AppDocker {
            base_create_json: None,
            devices: Vec::new(),
            env: Vec::new(),
            image: String::new(),
            mounts: Vec::new(),
            name: name.to_string(),
            ports: Vec::new(),
            type_: AppDockerType::Docker,
        })
    }
}
