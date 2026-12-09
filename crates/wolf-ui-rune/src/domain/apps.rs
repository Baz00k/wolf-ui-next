//! Apps screen data: a profile's apps, their live status, the actions each offers, and the
//! lobbies started from them. Ported from `crates/wolf-ui/src/domain/apps.rs` without Dioxus.

use std::collections::HashMap;

use wolf_api::events::WolfEvent;
use wolf_api::lobbies::Lobby;
use wolf_api::profiles::App;
use wolf_api::types::{AppDocker, Runner};

use crate::domain::Loadable;
use crate::state::State;

/// Shown when a profile's apps cannot be fetched. Same wording as the Dioxus app.
pub const APPS_LOAD_ERROR: &str =
    "Apps could not be loaded. Check that Wolf is running, then try again.";

/// Shown when Wolf answers the apps request with `success: false`. The Dioxus `AppsContent`
/// draws an "Apps unavailable" alert for that response instead of the empty library, so the
/// load carries it as a failure and the screen offers Retry.
pub const APPS_UNSUCCESSFUL: &str =
    "Wolf returned an unsuccessful app response. Try again once the service is ready.";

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

    #[cfg(test)]
    pub fn next(self) -> Self {
        match self {
            Self::Available => Self::Alphabetical,
            Self::Alphabetical => Self::Available,
        }
    }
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

/// Fetch a profile's apps and lobbies and check every Docker image once.
///
/// Image inspection failures count as "present" so an unreachable Docker daemon never hides apps.
pub async fn fetch_apps(api: &wolf_api::WolfApi, profile_id: &str) -> Result<AppsData, String> {
    let response = api.profiles().apps(profile_id).await.map_err(|error| {
        tracing::warn!(profile_id, %error, "failed to load profile apps");
        APPS_LOAD_ERROR.to_string()
    })?;
    // Fail fast: an unsuccessful response is an error state, and there is no reason to inspect
    // lobbies or Docker images to draw it.
    let apps = checked_apps(response)?;
    let lobby_response = api.lobbies().list().await.map_err(|error| {
        tracing::warn!(profile_id, %error, "failed to load lobbies");
        APPS_LOAD_ERROR.to_string()
    })?;
    let images = image_availability(api, &apps).await;

    Ok(AppsData {
        apps,
        lobbies: lobby_response.lobbies,
        images,
    })
}

/// The apps half of an apps response: `success: false` is a load failure, not an empty library.
///
/// Dioxus's `AppsContent` has an explicit "Wolf returned an unsuccessful app response" alert, so
/// treating it as `Ok(vec![])` would show the wrong message ("No apps found") to the user.
pub fn checked_apps(response: wolf_api::profiles::AppListResponse) -> Result<Vec<App>, String> {
    if response.success {
        Ok(response.apps)
    } else {
        Err(APPS_UNSUCCESSFUL.to_string())
    }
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
            crate::startup_trace::mark("app.apps.loaded");
            s.apps.poll_in_flight = false;
            if store_apps_result(s, &profile_id, result) {
                // The loading skeleton had no cards; the Dioxus grid remount autofocuses its
                // first card (or the error alert's Retry) when the load lands.
                crate::screens::apps::focus_after_load(s, tx, &profile_id);
                tx.instant();
            }
        },
    );
}

/// Refresh after an action or on the apps screen's timer, without showing the loading state
/// again (keeps the screen stable). Returns whether a request was started.
///
/// A failed refresh becomes the error state, like Dioxus restarting its resource: the user sees
/// "Apps unavailable" with Retry rather than a stale library pretending Wolf is healthy. An
/// identical result does not touch state, so a quiet library never redraws on the timer.
pub fn refresh_apps(s: &mut State, profile_id: &str) -> bool {
    let profile_id = profile_id.to_string();
    let Some(api) = s.api.clone() else {
        return false;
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
            s.apps.poll_in_flight = false;
            if store_apps_result(s, &profile_id, result) {
                // A focused card can vanish in a refresh; Dioxus moves focus to the first card.
                crate::screens::apps::focus_after_refresh(s, tx, &profile_id);
                tx.instant();
            }
        },
    );
    true
}

/// Land one apps fetch/refresh result, but only when it differs from what the screen already
/// shows. Returns whether state changed.
///
/// This is what keeps the timer from redrawing an idle library: an unchanged response is dropped
/// before it bumps `apps_revision`, so the cached card view models are not invalidated either.
pub fn store_apps_result(
    s: &mut State,
    profile_id: &str,
    result: Result<AppsData, String>,
) -> bool {
    let next = match result {
        Ok(data) => Loadable::Ready(data),
        Err(message) => {
            tracing::warn!(profile_id, %message, "apps request failed");
            Loadable::Failed(message)
        }
    };
    if s.domain.profile_apps.get(profile_id) == Some(&next) {
        return false;
    }
    s.domain.profile_apps.insert(profile_id.to_owned(), next);
    s.domain.apps_revision = s.domain.apps_revision.wrapping_add(1);
    true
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

/// One app's card with its status, without building (or sorting) the rest of the library.
pub fn app_card(data: &AppsData, profile_id: &str, app_id: &str) -> Option<AppCardData> {
    let app = data.apps.iter().find(|app| app.id == app_id)?;
    Some(app_card_data(
        profile_id,
        app.clone(),
        &data.lobbies,
        &data.images,
        &HashMap::new(),
    ))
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
            // Wolf can re-announce a lobby that is already listed; that is not a change, and
            // redrawing the library for it would be idle work.
            if lobbies.iter().any(|item| item == lobby.as_ref()) {
                return false;
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    use wolf_api::profiles::AppListResponse;
    use wolf_api::types::{AppCmd, AppCmdType, AppDockerType};

    #[test]
    fn unsuccessful_apps_response_is_an_error_not_an_empty_library() {
        let response = AppListResponse {
            apps: Vec::new(),
            success: false,
        };
        assert_eq!(
            checked_apps(response).expect_err("success false is a failure"),
            APPS_UNSUCCESSFUL
        );

        // A successful but empty response really is the empty library.
        let empty = checked_apps(AppListResponse {
            apps: Vec::new(),
            success: true,
        })
        .expect("success true is ready");
        assert!(empty.is_empty());

        // A partial list (some apps, some images unresolved) is ready as-is.
        let partial = checked_apps(AppListResponse {
            apps: vec![
                docker_app("steam", "Steam", "steam", "ghcr.io/wolf/steam"),
                cmd_app("retroarch", "RetroArch", "retroarch"),
            ],
            success: true,
        })
        .expect("success true is ready");
        assert_eq!(partial.len(), 2);
    }

    #[test]
    fn an_unchanged_refresh_neither_swaps_state_nor_bumps_the_revision() {
        let mut s = State::default();
        crate::fixtures::fill(&mut s);
        let profile_id = crate::fixtures::STRESS_PROFILE_ID;
        let ready = s
            .domain
            .apps_ready(profile_id)
            .expect("fixture apps are ready")
            .clone();
        let revision = s.domain.apps_revision;

        assert!(
            !store_apps_result(&mut s, profile_id, Ok(ready.clone())),
            "the same response is dropped"
        );
        assert_eq!(s.domain.apps_revision, revision, "no redraw is requested");
        assert_eq!(s.domain.apps_ready(profile_id), Some(&ready));

        let mut changed = ready;
        changed.apps.pop();
        assert!(
            store_apps_result(&mut s, profile_id, Ok(changed.clone())),
            "a real change lands"
        );
        assert_eq!(s.domain.apps_revision, revision.wrapping_add(1));
        assert_eq!(s.domain.apps_ready(profile_id), Some(&changed));
    }

    #[test]
    fn a_failed_refresh_shows_the_error_state_once() {
        let mut s = State::default();
        crate::fixtures::fill(&mut s);
        let profile_id = crate::fixtures::STRESS_PROFILE_ID;
        let revision = s.domain.apps_revision;

        assert!(store_apps_result(
            &mut s,
            profile_id,
            Err(APPS_LOAD_ERROR.to_string())
        ));
        assert_eq!(
            s.domain.apps(profile_id).and_then(Loadable::error),
            Some(APPS_LOAD_ERROR)
        );
        assert_eq!(s.domain.apps_revision, revision.wrapping_add(1));

        // The next identical failure is not another redraw.
        assert!(!store_apps_result(
            &mut s,
            profile_id,
            Err(APPS_LOAD_ERROR.to_string())
        ));
        assert_eq!(s.domain.apps_revision, revision.wrapping_add(1));
    }

    #[test]
    fn a_reannounced_lobby_is_not_a_change_but_a_new_one_is() {
        let mut lobbies = vec![lobby(
            "lobby-1",
            "profile-1",
            "Steam",
            docker_lobby_runner("steam"),
            false,
        )];

        let same = lobbies[0].clone();
        assert!(!apply_profile_lobby_event(
            "profile-1",
            &mut lobbies,
            &WolfEvent::LobbyCreated(Box::new(same)),
        ));
        assert_eq!(lobbies.len(), 1);

        let mut renamed = lobbies[0].clone();
        renamed.name = "Steam (new)".to_string();
        assert!(apply_profile_lobby_event(
            "profile-1",
            &mut lobbies,
            &WolfEvent::LobbyCreated(Box::new(renamed.clone())),
        ));
        assert_eq!(lobbies.len(), 1);
        assert_eq!(lobbies[0].name, renamed.name);
    }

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
    fn alphabetical_sort_folds_case_while_available_keeps_api_order() {
        let apps = vec![
            cmd_app("banana", "banana", "banana"),
            cmd_app("apple", "Apple", "apple"),
            cmd_app("cherry", "cherry", "cherry"),
        ];
        let ids = |filter| {
            sorted_apps(
                "profile-1",
                apps.clone(),
                &[],
                &HashMap::new(),
                &HashMap::new(),
                filter,
            )
            .into_iter()
            .map(|card| card.id)
            .collect::<Vec<_>>()
        };

        assert_eq!(
            ids(AppFilter::Alphabetical),
            vec!["apple", "banana", "cherry"],
            "A-Z compares lowercased titles"
        );
        assert_eq!(
            ids(AppFilter::Available),
            vec!["banana", "apple", "cherry"],
            "Available only moves non-ready apps down; ready ones keep Wolf's order"
        );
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
