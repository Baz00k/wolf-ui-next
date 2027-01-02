//! The `WOLF_UI_AUTOUPDATE` flag and the Wolf UI image update.

use wolf_api::types::App;

use crate::api::Update;
use crate::domain::apps::docker_runner;
use crate::domain::image_pulls::{PullKind, start_image_pull};
use crate::permissions::UpdateGrant;
use crate::state::State;

const AUTO_UPDATE_ENV: &str = "WOLF_UI_AUTOUPDATE";
/// How update toasts name the Wolf UI image.
const WOLF_UI_IMAGE_TITLE: &str = "Wolf UI image";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WolfUiImageState {
    pub source: String,
    pub installed: bool,
}

pub fn auto_update_enabled() -> bool {
    crate::env::flag(AUTO_UPDATE_ENV, false)
}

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

    haystack.contains("wolf-ui") || haystack.contains("wolf ui")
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

#[cfg(test)]
mod tests {
    use crate::domain::apps::tests::{cmd_app, docker_app};

    use super::*;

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
            "Wolf UI Helper",
            ""
        )));
    }
}
