//! Fixture data for scenes and tests (no network). OWNER: domain agent.
//!
//! The JSON under `crates/wolf-ui-rune/fixtures/` was captured from the dev Wolf API over
//! `/tmp/sockets/wolf.sock` (`/api/v1/profiles`, `/apps`, `/lobbies`, `/sessions`) and is
//! deserialized through the generated `wolf_api::types` — so the fixtures exercise the real
//! response shapes, not hand-written ones. Lobby and session fixtures are synthesized on top
//! because the dev Wolf had no active stream while they were captured.

use std::collections::HashMap;

use wolf_api::lobbies::Lobby;
use wolf_api::profiles::{App, AppListResponse, ProfileListResponse};
use wolf_api::types::{AppCmd, AppCmdType, AppDocker, AppDockerType, Runner};

use crate::domain::Loadable;
use crate::domain::apps::{AppFilter, AppsData, app_cards};
use crate::domain::image_pulls::{ImagePullsState, PullKind, PullOutcome};
use crate::domain::profiles::{ProfilesData, multi_user_lobbies};
use crate::domain::settings::WolfUiImageState;
use crate::state::{Screen, State};

pub const PROFILES_JSON: &str = include_str!("../fixtures/profiles.json");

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

/// Lobbies the dev Wolf did not have: one running multi-user lobby with a PIN and two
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
    s.domain.profiles.set_ready(ProfilesData {
        response: profiles(),
    });
    s.domain.lobbies = multi_user_lobbies(lobbies());
}

/// One profile's apps screen data.
pub fn fill_apps(s: &mut State, profile_id: &str) {
    s.domain.profile_apps.insert(
        profile_id.to_string(),
        Loadable::Ready(apps_data(profile_id)),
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

/// Scene setter for `fixtures-dump`: fill everything and route the dump view.
pub fn scene_fixtures_dump(s: &mut State) {
    fill(s);
    s.screen = Screen::FixturesDump;
}

/// The fixture profiles screen.
pub fn scene_profiles(s: &mut State) {
    fill(s);
    s.screen = Screen::Profiles;
}

/// The fixture apps screen for the stress profile.
pub fn scene_apps(s: &mut State) {
    fill(s);
    s.screen = Screen::ProfileApps {
        profile_id: STRESS_PROFILE_ID.to_string(),
    };
}

/// Plain-text lines proving what the fixtures loaded. Rendered by the `fixtures-dump` scene.
/// The `fixtures-dump` scene: a full-screen text dump of the domain data. The snapshot proves the
/// fixtures (and so the domain models) parse; it doubles as a quick state inspector.
pub fn dump_view(s: &State, cx: &mut rune::Cx<State>) -> rune::El {
    use rune::tok::{self, type_};
    use rune::{col, text};

    let theme = tok::theme(cx.system_dark());
    col()
        .w_full()
        .h_full()
        .px(20.0)
        .py(14.0)
        .gap(1.0)
        .fill(theme.bg)
        .children(dump_lines(s).into_iter().map(|line| {
            let secondary = line.starts_with("  ");
            text(line).font(type_::BODY.mono()).color(if secondary {
                theme.text_secondary
            } else {
                theme.text
            })
        }))
}

pub fn dump_lines(s: &State) -> Vec<String> {
    let mut lines = Vec::new();
    lines.push(format!(
        "wolf-ui-rune fixtures  profiles={}  settings={}  autoupdate={}",
        loadable_state(&s.domain.profiles),
        s.domain.permissions.names(),
        if s.domain.auto_update_enabled {
            "on"
        } else {
            "off"
        },
    ));

    match s.domain.profiles.ready() {
        Some(data) => {
            lines.push(format!(
                "profiles ready: {} profiles",
                data.profiles().len()
            ));
            for profile in data.profiles() {
                let pin = profile
                    .pin
                    .as_ref()
                    .map(|pin| format!(" pin={pin:?}"))
                    .unwrap_or_default();
                lines.push(format!(
                    "  {} ({}) apps={} icon={}{}",
                    profile.name,
                    profile.id,
                    profile.apps.len(),
                    profile.icon_png_path,
                    pin
                ));
            }
        }
        None => lines.push(format!("profiles: {}", loadable_state(&s.domain.profiles))),
    }

    let multi_user = s
        .domain
        .lobbies
        .iter()
        .filter(|lobby| lobby.multi_user)
        .count();
    lines.push(format!(
        "lobbies: {} listed, {} multi-user",
        s.domain.lobbies.len(),
        multi_user
    ));
    for lobby in &s.domain.lobbies {
        lines.push(format!(
            "  {} [{}] owner={} sessions={} pin={} runner={}",
            lobby.name,
            if lobby.multi_user { "multi" } else { "solo" },
            lobby.started_by_profile_id,
            lobby.connected_sessions.len(),
            lobby.pin_required,
            runner_label(&lobby.runner),
        ));
    }

    for (profile_id, loadable) in sorted_app_profiles(&s.domain.profile_apps) {
        let Some(data) = loadable.ready() else {
            lines.push(format!("apps {profile_id}: {}", loadable_state(loadable)));
            continue;
        };
        let cards = app_cards(data, profile_id, AppFilter::Alphabetical);
        let docker = cards.iter().filter(|card| card.runner == "Docker").count();
        let playing = cards
            .iter()
            .filter(|card| card.status.kind == crate::domain::AppStatusKind::Playing)
            .count();
        let missing = cards
            .iter()
            .filter(|card| card.status.kind == crate::domain::AppStatusKind::MissingImage)
            .count();
        lines.push(format!(
            "apps {profile_id}: ready {} apps (docker {}, process {}, playing {}, missing image {})",
            cards.len(),
            docker,
            cards.len() - docker,
            playing,
            missing
        ));
        for card in &cards {
            let actions = crate::domain::apps::app_actions(card)
                .into_iter()
                .map(|action| action.label())
                .collect::<Vec<_>>()
                .join(", ");
            lines.push(format!(
                "  {} [{}] {} / {}",
                card.title, card.runner, card.status.label, actions
            ));
        }
    }

    let mut active = s.domain.pulls.active().collect::<Vec<_>>();
    let mut outcomes = s.domain.pulls.outcomes().collect::<Vec<_>>();
    lines.push(format!(
        "image pulls: {} active, {} outcomes",
        active.len(),
        outcomes.len()
    ));
    active.sort_by_key(|(image, _, _)| *image);
    for (image, kind, progress) in active {
        lines.push(format!(
            "  {} {} {}%",
            image,
            kind.progress_label(),
            progress
        ));
    }
    outcomes.sort_by_key(|(image, _)| *image);
    for (image, outcome) in outcomes {
        lines.push(format!("  {} outcome={outcome:?}", image));
    }

    lines.push(format!(
        "session: {}",
        match &s.domain.session_id {
            Ok(session_id) => session_id.clone(),
            Err(error) => error.clone(),
        }
    ));
    if let Some(image) = s.domain.wolf_ui_image.data.ready() {
        lines.push(format!(
            "wolf ui image: {} (version {}) installed={}",
            image.source, image.version, image.installed
        ));
    }

    lines
}

fn loadable_state<T>(loadable: &Loadable<T>) -> &'static str {
    match loadable {
        Loadable::NotLoaded => "not loaded",
        Loadable::Loading => "loading",
        Loadable::Ready(_) => "ready",
        Loadable::Failed(_) => "failed",
    }
}

fn sorted_app_profiles(
    apps: &HashMap<String, Loadable<AppsData>>,
) -> Vec<(&String, &Loadable<AppsData>)> {
    let mut entries = apps.iter().collect::<Vec<_>>();
    entries.sort_by_key(|(profile_id, _)| profile_id.as_str());
    entries
}

fn runner_label(runner: &Runner) -> &'static str {
    match runner {
        Runner::Docker(_) => "docker",
        Runner::Cmd(_) => "process",
    }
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
            crate::domain::AppStatusKind::Playing,
            "the fixture lobby is for Arcade 02"
        );
    }

    #[test]
    fn fill_populates_every_domain_section() {
        let mut s = State::default();
        fill(&mut s);

        assert!(s.domain.profiles.is_ready());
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

    #[test]
    fn dump_lines_prove_the_fixtures_loaded() {
        let mut s = State::default();
        fill(&mut s);
        let dump = dump_lines(&s).join("\n");

        assert!(dump.contains("profiles ready: 4 profiles"), "{dump}");
        assert!(dump.contains("Bob (bob) apps=2"), "{dump}");
        assert!(dump.contains("pin=[1, 2, 3, 4]"), "{dump}");
        assert!(dump.contains("apps stress: ready 12 apps"), "{dump}");
        assert!(dump.contains("docker 3, process 9"), "{dump}");
        assert!(dump.contains("playing 1, missing image 1"), "{dump}");
        assert!(dump.contains("Alice's lobby"), "{dump}");
        assert!(dump.contains("image pulls: 1 active"), "{dump}");
        assert!(dump.contains("42%"), "{dump}");
        assert!(dump.contains("session: fixture-session-1"), "{dump}");
    }

    #[test]
    fn dump_lines_render_loading_and_failed_states() {
        let mut s = State::default();
        s.domain.profiles = Loadable::Loading;
        let dump = dump_lines(&s).join("\n");
        assert!(dump.contains("profiles=loading"), "{dump}");
        assert!(dump.contains("profiles: loading"), "{dump}");

        let mut s = State::default();
        s.domain.profiles = Loadable::Failed("Wolf is offline.".to_string());
        let dump = dump_lines(&s).join("\n");
        assert!(dump.contains("profiles=failed"), "{dump}");
    }
}
