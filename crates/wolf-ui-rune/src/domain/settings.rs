//! The `WOLF_UI_AUTOUPDATE` flag and the Wolf UI image update.
//! Ported from `crates/wolf-ui/src/domain/settings.rs` without Dioxus.

use wolf_api::apps::App;
use wolf_api::types::{AppDocker, Runner};

use crate::domain::Loadable;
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
    env_flag(AUTO_UPDATE_ENV, false)
}

fn env_flag(key: &str, default: bool) -> bool {
    std::env::var(key)
        .map(|value| parse_env_flag(&value))
        .unwrap_or(default)
}

/// `1`, `true`, `yes` and `on` (any case) are true; anything else is false.
pub(crate) fn parse_env_flag(value: &str) -> bool {
    matches!(
        value.to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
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

    Ok(WolfUiImageState {
        version: image_version(&image),
        repository: image_repository(&image),
        source: image,
        installed,
    })
}

/// Load the update section's data into state (`NotLoaded -> Loading -> Ready/Failed`).
///
/// Refreshing data that is already ready keeps it on screen (no placeholder flash, the focused
/// row stays focusable); a failed refresh keeps the last good data. Never stacks requests.
pub fn load_wolf_ui_image(s: &mut State, _grant: UpdateGrant) {
    if s.domain.wolf_ui_image_requesting {
        return;
    }
    let Some(api) = s.api.clone() else {
        return;
    };

    if !matches!(s.domain.wolf_ui_image, Loadable::Ready(_)) {
        s.domain.wolf_ui_image.set_loading();
    }
    s.domain.wolf_ui_image_requesting = true;
    api.run(
        |client| async move { load_wolf_ui_image_state(&client).await },
        |s, tx, result| {
            s.domain.wolf_ui_image_requesting = false;
            match result {
                Ok(image) => s.domain.wolf_ui_image.set_ready(image),
                Err(message) => {
                    tracing::warn!(%message, "Wolf UI image lookup failed");
                    if !matches!(s.domain.wolf_ui_image, Loadable::Ready(_)) {
                        s.domain.wolf_ui_image.set_failed(message);
                    }
                }
            }
            tx.instant();
        },
    );
}

/// "Update Image" on the update screen.
pub fn update_wolf_ui_image(s: &mut State, _grant: UpdateGrant) {
    let Some(image) = s
        .domain
        .wolf_ui_image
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
        |s, tx, result| {
            match result {
                Ok(image) => start_image_pull(
                    s,
                    image.source,
                    PullKind::StartupUpdate,
                    WOLF_UI_IMAGE_TITLE.to_string(),
                ),
                Err(error) => tracing::warn!(%error, "startup auto-update failed"),
            }
            tx.instant();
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

fn image_version(image: &str) -> String {
    let tag_index = image.rfind(':');
    let slash_index = image.rfind('/');

    match tag_index {
        Some(tag_index) if slash_index.is_none_or(|slash_index| tag_index > slash_index) => {
            image[tag_index + 1..].to_string()
        }
        _ => "latest".to_string(),
    }
}

fn image_repository(image: &str) -> String {
    let tag_index = image.rfind(':');
    let slash_index = image.rfind('/');

    match tag_index {
        Some(tag_index) if slash_index.is_none_or(|slash_index| tag_index > slash_index) => {
            image[..tag_index].to_string()
        }
        _ => image.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use wolf_api::types::{AppCmd, AppCmdType, AppDockerType};

    use super::*;

    #[test]
    fn env_flag_uses_default_when_unset() {
        assert!(!env_flag("WOLF_UI_TEST_FLAG_MISSING", false));
        assert!(env_flag("WOLF_UI_TEST_FLAG_MISSING", true));
    }

    #[test]
    fn env_flag_parses_truthy_values() {
        for value in ["1", "true", "TRUE", "Yes", "on"] {
            assert!(parse_env_flag(value), "{value} should be true");
        }
    }

    #[test]
    fn env_flag_parses_other_values_as_false() {
        for value in ["0", "false", "off", ""] {
            assert!(!parse_env_flag(value), "{value} should be false");
        }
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
    fn extracts_tag_without_treating_registry_port_as_version() {
        assert_eq!(
            image_version("ghcr.io/games-on-whales/wolf-ui:main"),
            "main"
        );
        assert_eq!(image_version("localhost:5000/wolf-ui"), "latest");
        assert_eq!(image_version("localhost:5000/wolf-ui:dev"), "dev");
    }

    #[test]
    fn extracts_repository_without_treating_registry_port_as_tag() {
        assert_eq!(
            image_repository("ghcr.io/games-on-whales/wolf-ui:main"),
            "ghcr.io/games-on-whales/wolf-ui"
        );
        assert_eq!(
            image_repository("localhost:5000/wolf-ui"),
            "localhost:5000/wolf-ui"
        );
        assert_eq!(
            image_repository("localhost:5000/wolf-ui:dev"),
            "localhost:5000/wolf-ui"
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
