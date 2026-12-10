//! The `WOLF_UI_AUTOUPDATE` flag and the Wolf UI image update.

use wolf_api::apps::App;
use wolf_api::types::{AppDocker, Runner};

use crate::api::Update;
use crate::domain::image_pulls::{PullKind, start_image_pull};
use crate::permissions::UpdateGrant;
use crate::state::State;

pub const AUTO_UPDATE_ENV: &str = "WOLF_UI_AUTOUPDATE";
/// How update toasts name the Wolf UI image.
pub const WOLF_UI_IMAGE_TITLE: &str = "Wolf UI image";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WolfUiImageState {
    pub source: String,
    pub repository: String,
    pub version: String,
    pub installed: bool,
}

pub fn auto_update_enabled() -> bool {
    crate::env::flag(AUTO_UPDATE_ENV, false)
}

/// Find the Wolf UI app in Wolf, work out its image, and check whether that image is present.
pub async fn load_wolf_ui_image_state(api: &wolf_api::WolfApi) -> Result<WolfUiImageState, String> {
    let response = api.apps().list().await.map_err(|error| {
        tracing::warn!(%error, "failed to load Moonlight apps for Wolf UI update settings");
        "Update settings could not load Moonlight apps from Wolf. Check that Wolf is running, then try again."
            .to_string()
    })?;

    if !response.success {
        return Err(
            "Wolf returned an unsuccessful apps response. Try again once the service is ready."
                .to_string(),
        );
    }

    let app = response
        .apps
        .iter()
        .find(|app| is_wolf_ui_app(app))
        .ok_or_else(|| detection_error(&response.apps))?;
    let image = docker_runner(app)
        .map(|runner| runner.image.clone())
        .ok_or_else(|| "The Wolf UI launcher app is not backed by a Docker image.".to_string())?;
    let installed = api.docker().image_exists(&image).await.map_err(|error| {
        tracing::warn!(image, %error, "failed to inspect configured Wolf UI image");
        "Update settings could not inspect the configured Wolf UI Docker image.".to_string()
    })?;

    let (repository, version) = split_image(&image);
    let repository = repository.to_string();
    Ok(WolfUiImageState {
        version,
        repository,
        source: image,
        installed,
    })
}

/// Load the update section's data into state (`NotLoaded -> Loading -> Ready/Failed`).
///
/// Refreshing data that is already ready keeps it on screen (no placeholder flash, the focused
/// row stays focusable); a failed refresh keeps the last good data. Never stacks requests.
pub fn load_wolf_ui_image(s: &mut State, _grant: UpdateGrant) {
    if s.domain.wolf_ui_image.in_flight() {
        return;
    }
    let Some(api) = s.api.clone() else {
        return;
    };

    s.domain.wolf_ui_image.start();
    api.run(
        |client| async move { load_wolf_ui_image_state(&client).await },
        |s, _tx, result| {
            if let Err(message) = &result {
                tracing::warn!(%message, "Wolf UI image lookup failed");
            }
            s.domain.wolf_ui_image.land(result);
            Update::Changed
        },
    );
}

/// "Update Image" on the update screen.
pub fn update_wolf_ui_image(s: &mut State, _grant: UpdateGrant) {
    let Some(image) = s
        .domain
        .wolf_ui_image
        .data
        .ready()
        .map(|state| state.source.clone())
    else {
        return;
    };
    start_image_pull(s, image, PullKind::Update, WOLF_UI_IMAGE_TITLE.to_string());
}

/// Startup check for `WOLF_UI_AUTOUPDATE`: only a new image is worth interrupting the user for.
pub fn startup_auto_update(s: &mut State) {
    let Some(api) = s.api.clone() else {
        return;
    };

    api.run(
        |client| async move { load_wolf_ui_image_state(&client).await },
        |s, _tx, result| match result {
            Ok(image) => {
                start_image_pull(
                    s,
                    image.source,
                    PullKind::StartupUpdate,
                    WOLF_UI_IMAGE_TITLE.to_string(),
                );
                Update::Changed
            }
            Err(error) => {
                tracing::warn!(%error, "startup auto-update failed");
                Update::Unchanged
            }
        },
    );
}

fn is_wolf_ui_app(app: &App) -> bool {
    let Some(runner) = docker_runner(app) else {
        return false;
    };

    let haystack =
        format!("{} {} {} {}", app.title, app.id, runner.name, runner.image).to_ascii_lowercase();

    haystack.contains("wolf-ui")
        || haystack.contains("wolf ui")
        || runner.image.to_ascii_lowercase().ends_with("/wolf-ui")
        || runner.image.to_ascii_lowercase().contains("/wolf-ui:")
}

fn detection_error(apps: &[App]) -> String {
    if apps.is_empty() {
        return "Update settings could not find the Wolf UI Docker app because Wolf returned no Moonlight apps."
            .to_string();
    }

    format!(
        "Update settings could not find the Wolf UI Docker app. Moonlight apps returned: {}.",
        apps.iter().map(app_summary).collect::<Vec<_>>().join(", ")
    )
}

fn app_summary(app: &App) -> String {
    match docker_runner(app) {
        Some(runner) => format!("{} ({})", app.title, runner.image),
        None => format!("{} (process)", app.title),
    }
}

fn docker_runner(app: &App) -> Option<&AppDocker> {
    match &app.runner {
        Runner::Docker(runner) => Some(runner),
        Runner::Cmd(_) => None,
    }
}

/// `repository[:tag][@digest]` split into the repository and what the settings page shows as the
/// version: the tag, else the digest shortened like Docker's short ids, else `latest`. A
/// registry port (`localhost:5000/...`) is not a tag: a tag comes after the last `/`.
fn split_image(image: &str) -> (&str, String) {
    let (name, digest) = match image.split_once('@') {
        Some((name, digest)) => (name, Some(digest)),
        None => (image, None),
    };
    let tag_at = name
        .rfind(':')
        .filter(|&colon| name.rfind('/').is_none_or(|slash| colon > slash));
    match (tag_at, digest) {
        (Some(colon), _) => (&name[..colon], name[colon + 1..].to_string()),
        (None, Some(digest)) => {
            let short = match digest.split_once(':') {
                Some((algorithm, hex)) => format!("{algorithm}:{}", hex.get(..12).unwrap_or(hex)),
                None => digest.to_string(),
            };
            (name, short)
        }
        (None, None) => (name, "latest".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use wolf_api::types::{AppCmd, AppCmdType, AppDockerType};

    use super::*;

    #[test]
    fn env_flag_uses_default_when_unset() {
        assert!(!crate::env::flag("WOLF_UI_TEST_FLAG_MISSING", false));
        assert!(crate::env::flag("WOLF_UI_TEST_FLAG_MISSING", true));
    }

    #[test]
    fn detects_wolf_ui_from_title_runner_name_or_image() {
        assert!(is_wolf_ui_app(&docker_app(
            "launcher",
            "Wolf UI",
            "custom-name",
            "registry.local/custom:main"
        )));
        assert!(is_wolf_ui_app(&docker_app(
            "launcher",
            "Launcher",
            "Wolf-UI",
            "registry.local/custom:main"
        )));
        assert!(is_wolf_ui_app(&docker_app(
            "launcher",
            "Launcher",
            "custom-name",
            "ghcr.io/games-on-whales/wolf-ui:main"
        )));
        assert!(!is_wolf_ui_app(&docker_app(
            "steam",
            "Steam",
            "WolfSteam",
            "ghcr.io/games-on-whales/steam:edge"
        )));
        assert!(!is_wolf_ui_app(&cmd_app(
            "wolf-ui-helper",
            "Wolf UI Helper"
        )));
    }

    #[test]
    fn splits_the_tag_without_treating_a_registry_port_as_one() {
        let split = |image| {
            let (repository, version) = split_image(image);
            (repository.to_string(), version)
        };
        let pair = |repository: &str, version: &str| (repository.to_string(), version.to_string());
        assert_eq!(
            split("ghcr.io/games-on-whales/wolf-ui:main"),
            pair("ghcr.io/games-on-whales/wolf-ui", "main")
        );
        assert_eq!(
            split("localhost:5000/wolf-ui"),
            pair("localhost:5000/wolf-ui", "latest")
        );
        assert_eq!(
            split("localhost:5000/wolf-ui:dev"),
            pair("localhost:5000/wolf-ui", "dev")
        );
    }

    #[test]
    fn digest_references_keep_their_repository_and_show_a_short_digest() {
        let digest = "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        assert_eq!(
            split_image(&format!("ghcr.io/games-on-whales/wolf-ui@{digest}")),
            (
                "ghcr.io/games-on-whales/wolf-ui",
                "sha256:0123456789ab".to_string()
            )
        );
        assert_eq!(
            split_image(&format!("localhost:5000/wolf-ui:main@{digest}")),
            ("localhost:5000/wolf-ui", "main".to_string())
        );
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

    fn cmd_app(id: &str, title: &str) -> App {
        App {
            av1_gst_pipeline: String::new(),
            h264_gst_pipeline: String::new(),
            hevc_gst_pipeline: String::new(),
            icon_png_path: None,
            id: id.to_string(),
            opus_gst_pipeline: String::new(),
            render_node: String::new(),
            runner: Runner::Cmd(AppCmd {
                run_cmd: String::new(),
                type_: AppCmdType::Process,
            }),
            start_audio_server: false,
            start_virtual_compositor: false,
            support_hdr: false,
            title: title.to_string(),
        }
    }
}
