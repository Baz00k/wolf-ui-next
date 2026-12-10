//! Fixture data for scenes and tests (no network).
//!
//! The dev Wolf (`dev/wolf/` at the repository root) is the one source of truth: its
//! `profiles.json` is the `GET /api/v1/profiles` response for `dev/wolf/config.toml`
//! (`mise run update-fixtures` recaptures it), deserialized through the generated
//! `wolf_api::types`, so the fixtures exercise the real response shapes rather than hand-written
//! ones, and its `icons/` are the images. Lobbies, sessions and pairing requests are synthesized
//! on top because the capture has no active stream.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use wolf_api::lobbies::Lobby;
use wolf_api::profiles::{App, AppListResponse, ProfileListResponse};
use wolf_api::types::{AppCmd, AppCmdType, AppDocker, AppDockerType, Runner};

use crate::domain::Loadable;
use crate::domain::apps::{AppCardData, AppFilter, AppsData, sorted_apps};
use crate::domain::image_pulls::{ImagePullsState, PullKind, PullOutcome};
use crate::domain::profiles::{ProfilesData, multi_user_lobbies};
use crate::domain::settings::WolfUiImageState;
use crate::state::State;

pub const PROFILES_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../dev/wolf/profiles.json"
));

/// Profile protected by a PIN (`[1, 2, 3, 4]` in the dev Wolf config).
pub const PIN_PROFILE_ID: &str = "bob";
/// Profile with many apps, used for grid/layout scenes.
pub const STRESS_PROFILE_ID: &str = "stress";
/// Profile with no apps at all.
pub const EMPTY_PROFILE_ID: &str = "empty";
/// Profile mixing Docker and process runners.
pub const ALICE_PROFILE_ID: &str = "alice";

pub const STEAM_IMAGE: &str = "ghcr.io/games-on-whales/steam:edge";
pub const MISSING_IMAGE: &str = "example.invalid/wolf-ui/missing:latest";
pub const WOLF_UI_IMAGE: &str = "wolf-ui-next:dev";

/// The live `GET /api/v1/profiles` response.
pub fn profiles() -> ProfileListResponse {
    serde_json::from_str(PROFILES_JSON).expect("captured profiles fixture is valid")
}

/// One profile's apps, straight from the captured profile list.
pub fn apps_for(profile_id: &str) -> AppListResponse {
    let profiles = profiles();
    let success = profiles.success;
    let apps = profiles
        .profiles
        .into_iter()
        .find(|profile| profile.id == profile_id)
        .map(|profile| profile.apps)
        .unwrap_or_default();
    AppListResponse { success, apps }
}

/// Lobbies the capture does not contain: one running multi-user lobby with a PIN and two
/// connected sessions, plus a single-user lobby for the stress profile's "Arcade 02".
pub fn lobbies() -> Vec<Lobby> {
    let stress_lobby_runner = apps_for(STRESS_PROFILE_ID)
        .apps
        .into_iter()
        .find(|app| app.title == "Arcade 02")
        .map(|app| app.runner)
        .unwrap_or(Runner::Cmd(AppCmd {
            run_cmd: String::new(),
            type_: AppCmdType::Process,
        }));

    vec![
        Lobby {
            connected_sessions: vec![
                "fixture-session-1".to_string(),
                "fixture-session-2".to_string(),
            ],
            icon_png_path: Some("icons/blue.png".to_string()),
            id: "fixture-lobby-coop".to_string(),
            multi_user: true,
            name: "Alice's lobby".to_string(),
            pin_required: true,
            runner: docker_runner("WolfSteam", STEAM_IMAGE),
            started_by_profile_id: ALICE_PROFILE_ID.to_string(),
            stop_when_everyone_leaves: false,
        },
        Lobby {
            connected_sessions: vec!["fixture-session-1".to_string()],
            icon_png_path: None,
            id: "fixture-lobby-arcade".to_string(),
            multi_user: false,
            name: "Arcade 02".to_string(),
            pin_required: false,
            runner: stress_lobby_runner,
            started_by_profile_id: STRESS_PROFILE_ID.to_string(),
            stop_when_everyone_leaves: false,
        },
    ]
}

/// Ready apps data for a profile, with image availability and lobbies pre-filled.
///
/// The stress profile is trimmed to 12 apps and three of them get Docker runners so scenes show
/// process apps, a present image, a missing image and a playing game at once.
pub fn apps_data(profile_id: &str) -> AppsData {
    let mut apps = apps_for(profile_id).apps;

    if profile_id == STRESS_PROFILE_ID && apps.len() > 12 {
        apps.truncate(12);
        replace_runner(
            &mut apps,
            "Arcade 08",
            docker_runner("WolfSteam", STEAM_IMAGE),
        );
        replace_runner(
            &mut apps,
            "Arcade 09",
            docker_runner("WolfDevBrokenPull", MISSING_IMAGE),
        );
        replace_runner(
            &mut apps,
            "Arcade 05",
            docker_runner("WolfUINextDev", WOLF_UI_IMAGE),
        );
    }

    // The images referenced by these apps; the broken-pull image is the one known to be missing.
    let mut images = HashMap::new();
    for app in &apps {
        if let Runner::Docker(runner) = &app.runner {
            images.insert(runner.image.clone(), runner.image != MISSING_IMAGE);
        }
    }

    let lobbies = lobbies()
        .into_iter()
        .filter(|lobby| lobby.started_by_profile_id == profile_id)
        .collect();

    AppsData {
        apps,
        lobbies,
        images,
    }
}

/// The Wolf UI image state the update screen shows.
pub fn wolf_ui_image() -> WolfUiImageState {
    WolfUiImageState {
        source: WOLF_UI_IMAGE.to_string(),
        repository: "wolf-ui-next".to_string(),
        version: "dev".to_string(),
        installed: true,
    }
}

/// A streaming device on Wolf's defaults: automatic controller, default mouse and scroll speed.
pub fn device() -> crate::domain::device::DeviceState {
    use crate::domain::device::{
        ControllerSetting, ControllerType, DeviceValues, Speed, SpeedPreset,
    };
    let defaults = DeviceValues {
        controller: ControllerSetting::Uniform(ControllerType::Automatic),
        mouse: Speed::Preset(SpeedPreset::Default),
        scroll: Speed::Preset(SpeedPreset::Default),
    };
    crate::domain::device::DeviceState {
        client_id: "fixture-session-1".to_string(),
        saved: defaults,
        active: defaults,
        saving: None,
    }
}

/// Fill the whole domain: 4 profiles (one with a PIN), a ready stress profile with 12 mixed
/// apps, a running lobby, an image pull in progress, and the update screen data.
pub fn fill(s: &mut State) {
    fill_profiles(s);
    for profile_id in [STRESS_PROFILE_ID, PIN_PROFILE_ID, ALICE_PROFILE_ID] {
        fill_apps(s, profile_id);
    }
    fill_pull(s);
    s.domain.wolf_ui_image.data.set_ready(wolf_ui_image());
    s.domain
        .device
        .data
        .set_ready(crate::domain::device::Device::Streaming(device()));
    s.domain.session_id = Ok("fixture-session-1".to_string());
    s.domain.pairing.requests.data.set_ready(pair_requests());
    s.domain.permissions = crate::permissions::Permissions::all();
    s.domain.auto_update_enabled = false;
}

/// One Moonlight client waiting to pair (settings page).
pub fn pair_requests() -> Vec<crate::domain::pairing::PairRequest> {
    vec![crate::domain::pairing::PairRequest {
        secret: "fixture-pair-secret".to_string(),
        client_ip: "192.168.1.42".to_string(),
    }]
}

/// Profiles screen data only.
pub fn fill_profiles(s: &mut State) {
    s.domain.profiles.data.set_ready(ProfilesData {
        profiles: profiles().profiles,
    });
    s.domain.lobbies = multi_user_lobbies(lobbies());
}

/// One profile's apps screen data.
pub fn fill_apps(s: &mut State, profile_id: &str) {
    s.domain.profile_apps.insert(
        profile_id.to_string(),
        Loadable::Ready(apps_data(profile_id)).into(),
    );
}

/// Image pulls: one download in progress, one finished update.
pub fn fill_pull(s: &mut State) {
    let mut pulls = ImagePullsState::default();
    pulls.start(STEAM_IMAGE, PullKind::Download);
    pulls.set_progress(STEAM_IMAGE, 42);
    pulls.finish(WOLF_UI_IMAGE, PullOutcome::UpToDate);
    s.domain.pulls = pulls;
}

fn replace_runner(apps: &mut [App], title: &str, runner: Runner) {
    if let Some(app) = apps.iter_mut().find(|app| app.title == title) {
        app.runner = runner;
    }
}

fn docker_runner(name: &str, image: &str) -> Runner {
    Runner::Docker(AppDocker {
        base_create_json: None,
        devices: Vec::new(),
        env: Vec::new(),
        image: image.to_string(),
        mounts: Vec::new(),
        name: name.to_string(),
        ports: Vec::new(),
        type_: AppDockerType::Docker,
    })
}

/// Cards for a ready apps dataset, sorted by `filter`, as the apps screen builds them.
pub fn app_cards(data: &AppsData, profile_id: &str, filter: AppFilter) -> Vec<AppCardData> {
    sorted_apps(
        profile_id,
        data.apps.clone(),
        &data.lobbies,
        &data.images,
        filter,
    )
}

/// `dev/wolf/icons/`: the icons the dev Wolf is seeded with, plus a copy of the remote
/// `test_ball_icon.png` its config links to. Compiled-in path, so it also works from tests and any
/// working directory.
pub fn image_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dev/wolf/icons")
}

/// The fixture image drawn for an icon path: `dev/wolf/icons/<file name of the path>`.
pub fn image_file(path: &str) -> Option<PathBuf> {
    let file = image_dir().join(crate::images::icon_file_name(path)?);
    file.is_file().then_some(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captured_profiles_fixture_has_the_dev_profiles() {
        let profiles = profiles().profiles;

        assert!(
            profiles
                .iter()
                .any(|profile| profile.id == PIN_PROFILE_ID && profile.pin.is_some())
        );
        assert!(
            profiles
                .iter()
                .any(|profile| profile.id == EMPTY_PROFILE_ID && profile.apps.is_empty())
        );
        assert!(
            profiles
                .iter()
                .any(|profile| profile.id == STRESS_PROFILE_ID && profile.apps.len() >= 12)
        );
    }

    #[test]
    fn stress_fixture_has_mixed_runners_and_12_apps() {
        let data = apps_data(STRESS_PROFILE_ID);
        let cards = app_cards(&data, STRESS_PROFILE_ID, AppFilter::Alphabetical);

        assert_eq!(cards.len(), 12);
        assert!(cards.iter().any(|card| card.runner == "Docker"));
        assert!(cards.iter().any(|card| card.runner == "Process"));
        assert_eq!(data.images.get(MISSING_IMAGE), Some(&false));
        assert_eq!(data.images.get(STEAM_IMAGE), Some(&true));
    }

    #[test]
    fn fixture_lobby_marks_a_game_as_playing() {
        let data = apps_data(STRESS_PROFILE_ID);
        let cards = app_cards(&data, STRESS_PROFILE_ID, AppFilter::Alphabetical);
        let arcade = cards
            .iter()
            .find(|card| card.title == "Arcade 02")
            .expect("arcade 02 is in the fixture");

        assert_eq!(
            arcade.status.kind,
            crate::domain::apps::AppStatusKind::Playing,
            "the fixture lobby is for Arcade 02"
        );
    }

    #[test]
    fn fill_populates_every_domain_section() {
        let mut s = State::default();
        fill(&mut s);

        assert!(s.domain.profiles.data.is_ready());
        assert_eq!(
            s.domain.lobbies.len(),
            1,
            "only the multi-user lobby is listed"
        );
        assert_eq!(s.domain.lobbies[0].name, "Alice's lobby");
        assert!(s.domain.profiles_ready().is_some());
        assert!(s.domain.apps_ready(STRESS_PROFILE_ID).is_some());
        assert_eq!(s.domain.pull_progress(STEAM_IMAGE), 42);
        assert!(s.domain.is_pulling(STEAM_IMAGE));
        assert_eq!(
            s.domain.pull_outcome(WOLF_UI_IMAGE),
            Some(PullOutcome::UpToDate)
        );
        assert!(s.domain.wolf_ui_image.data.is_ready());
        assert_eq!(s.domain.profile_pin(PIN_PROFILE_ID), Some(vec![1, 2, 3, 4]));
    }
}
