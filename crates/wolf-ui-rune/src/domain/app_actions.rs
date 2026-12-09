//! Lobby actions behind the app and lobby dialogs: start / connect / stop an app, join or stop a
//! lobby with an optional PIN, create co-op lobbies. Ported from
//! `crates/wolf-ui/src/domain/app_actions.rs` without Dioxus.
//!
//! Every operation sets `pending_*` in state, runs the request off the UI thread, then clears it
//! and pushes a toast on failure. Success reloads the affected data instead of polling.

use rune::Tx;
use wolf_api::ApiError;
use wolf_api::types::{
    AudioSettings, ClientSettings, ClientSettingsControllersOverrideItem,
    ClientSettingsMotionControllerOverride, CreateLobbyRequest, Lobby, PartialClientSettings,
    PartialClientSettingsControllersOverrideItem, PartialClientSettingsMotionControllerOverride,
    Runner, VideoSettings,
};

use crate::domain::apps::{AppAction, AppCardData, docker_image, is_app_lobby};
use crate::domain::image_pulls::start_image_pull;
use crate::domain::session::current_session_id;
use crate::state::State;
use crate::ui::toast::ToastKind;

pub const INCORRECT_PIN_MESSAGE: &str = "Incorrect PIN. Try again.";

/// A lobby action from the lobby dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LobbyAction {
    Join,
    Stop,
}

impl LobbyAction {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Join => "Lobby join",
            Self::Stop => "Lobby stop",
        }
    }

    pub const fn pin_description(self) -> &'static str {
        match self {
            Self::Join => "Enter the lobby PIN to join",
            Self::Stop => "Enter the lobby PIN to stop it",
        }
    }

    pub const fn submit_label(self) -> &'static str {
        match self {
            Self::Join => "Join",
            Self::Stop => "Stop",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PendingAppAction {
    pub profile_id: String,
    pub app_id: String,
    pub action: AppAction,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PendingLobbyAction {
    pub lobby_id: String,
    pub action: LobbyAction,
}

/// Runs an app dialog action. Pull actions start an image pull and return.
pub fn run_app_action(
    s: &mut State,
    profile_id: String,
    app: AppCardData,
    action: AppAction,
    pin: Option<Vec<i64>>,
) {
    if action.is_pull() {
        if let (Some(image), Some(kind)) = (docker_image(&app.source), action.pull_kind()) {
            start_image_pull(s, image.to_string(), kind, app.title.clone());
        }
        return;
    }
    if s.domain.pending_app_action.is_some() {
        return;
    }
    let Some(api) = s.api.clone() else {
        return;
    };

    let app_id = app.id.clone();
    s.domain.pending_app_action = Some(PendingAppAction {
        profile_id: profile_id.clone(),
        app_id: app_id.clone(),
        action,
    });

    api.run(
        {
            let profile_id = profile_id.clone();
            let app = app.clone();
            move |client| async move {
                let result = app_action(&client, &profile_id, &app, action, pin).await;
                (profile_id, result)
            }
        },
        move |s, tx, (profile_id, result)| {
            finish_app_action(s, tx, action, &profile_id, &app_id, result);
            tx.instant();
        },
    );
}

/// The UI half of a finished app action: clear the busy state, reload the library (success), show
/// the error toast (failure), and dismiss the action menu like Dioxus does either way.
fn finish_app_action(
    s: &mut State,
    tx: &mut Tx,
    action: AppAction,
    profile_id: &str,
    app_id: &str,
    result: Result<(), String>,
) {
    s.domain.pending_app_action = None;
    match result {
        Ok(()) => {
            crate::domain::apps::refresh_apps(s, profile_id);
        }
        Err(error) => {
            s.toasts
                .push(tx, ToastKind::Error, error_message(action, &error), None);
        }
    }
    crate::dialogs::app_action_complete(s, tx, profile_id, app_id);
}

/// Joins an existing lobby (PIN optional).
pub fn join_lobby(s: &mut State, lobby_id: String, pin: Option<Vec<i64>>) {
    if s.domain.pending_lobby_action.is_some() {
        return;
    }
    let Some(api) = s.api.clone() else {
        return;
    };

    s.domain.pending_lobby_action = Some(PendingLobbyAction {
        lobby_id: lobby_id.clone(),
        action: LobbyAction::Join,
    });

    api.run(
        move |client| {
            let lobby_id = lobby_id.clone();
            async move {
                let result = match current_session_id() {
                    Ok(session_id) => client
                        .lobbies()
                        .join(lobby_id.clone(), session_id, pin)
                        .await
                        .map_err(api_error_message)
                        .map(|_| ()),
                    Err(error) => Err(error),
                };
                (lobby_id, result)
            }
        },
        move |s, tx, (lobby_id, result)| {
            s.domain.pending_lobby_action = None;
            if let Err(error) = result {
                s.toasts.push(
                    tx,
                    ToastKind::Error,
                    lobby_error_message(LobbyAction::Join, Some(error.as_str())),
                    None,
                );
            }
            crate::dialogs::lobby_action_complete(s, tx, &lobby_id);
            tx.instant();
        },
    );
}

/// Stops a lobby (PIN optional). On success the lobby disappears from state immediately.
pub fn stop_lobby(s: &mut State, lobby_id: String, pin: Option<Vec<i64>>) {
    if s.domain.pending_lobby_action.is_some() {
        return;
    }
    let Some(api) = s.api.clone() else {
        return;
    };

    s.domain.pending_lobby_action = Some(PendingLobbyAction {
        lobby_id: lobby_id.clone(),
        action: LobbyAction::Stop,
    });

    api.run(
        {
            let lobby_id = lobby_id.clone();
            move |client| {
                let lobby_id = lobby_id.clone();
                async move {
                    let result = client
                        .lobbies()
                        .stop(lobby_id.clone(), pin)
                        .await
                        .map_err(api_error_message);
                    (lobby_id, result.map(|_| ()))
                }
            }
        },
        move |s, tx, (lobby_id, result)| {
            s.domain.pending_lobby_action = None;
            match result {
                Ok(()) => {
                    remove_lobby(s, &lobby_id);
                    s.toasts
                        .push(tx, ToastKind::Success, "Lobby stopped.", None);
                }
                Err(error) => {
                    s.toasts.push(
                        tx,
                        ToastKind::Error,
                        lobby_error_message(LobbyAction::Stop, Some(&error)),
                        None,
                    );
                }
            }
            crate::dialogs::lobby_action_complete(s, tx, &lobby_id);
            tx.instant();
        },
    );
}

/// Removes a lobby from every place it is listed after it stopped.
fn remove_lobby(s: &mut State, lobby_id: &str) {
    s.domain.lobbies.retain(|lobby| lobby.id != lobby_id);
    for data in s
        .domain
        .profile_apps
        .values_mut()
        .filter_map(crate::domain::Loadable::ready_mut)
    {
        data.lobbies.retain(|lobby| lobby.id != lobby_id);
    }
}

/// The lobby dialog's local PIN check before stopping a profile's lobby.
pub fn profile_pin_matches(expected: Option<&Vec<i64>>, entered: &[i64]) -> bool {
    expected.is_some_and(|pin| pin.as_slice() == entered)
}

/// Runs the actual app action. Blocking network work happens here, off the UI thread.
async fn app_action(
    api: &wolf_api::WolfApi,
    profile_id: &str,
    app: &AppCardData,
    action: AppAction,
    pin: Option<Vec<i64>>,
) -> Result<(), String> {
    match action {
        AppAction::Start => start_app(api, profile_id, app, false, None).await,
        AppAction::Connect => connect_app(api, profile_id, app).await,
        AppAction::StartCoop => start_app(api, profile_id, app, true, pin).await,
        AppAction::Stop => stop_app(api, profile_id, app).await,
        AppAction::CheckUpdate | AppAction::Download => {
            Err("Image pulls run in the background.".to_string())
        }
    }
}

async fn start_app(
    api: &wolf_api::WolfApi,
    profile_id: &str,
    app: &AppCardData,
    multi_user: bool,
    pin: Option<Vec<i64>>,
) -> Result<(), String> {
    let session_id = current_session_id()?;
    let session = api
        .sessions()
        .by_client_id(&session_id)
        .await
        .map_err(api_error_message)?
        .unwrap_or_else(fallback_session);
    let lobby_id = if multi_user {
        None
    } else {
        running_lobby(api, profile_id, app, false)
            .await?
            .map(|lobby| lobby.id)
    };
    let lobby_id = match lobby_id {
        Some(lobby_id) => lobby_id,
        None => {
            let lobby_name = if multi_user {
                creator_lobby_name(api, profile_id)
                    .await
                    .unwrap_or_else(|_| app.title.clone())
            } else {
                app.title.clone()
            };
            let lobby = build_lobby(
                profile_id,
                app,
                &session,
                multi_user,
                lobby_name,
                pin.clone(),
            );
            api.lobbies()
                .create(&lobby)
                .await
                .map_err(api_error_message)?
                .lobby_id
        }
    };

    api.lobbies()
        .join(lobby_id, session_id, pin)
        .await
        .map_err(api_error_message)?;
    Ok(())
}

async fn connect_app(
    api: &wolf_api::WolfApi,
    profile_id: &str,
    app: &AppCardData,
) -> Result<(), String> {
    let session_id = current_session_id()?;
    let lobby = running_lobby(api, profile_id, app, false)
        .await?
        .ok_or_else(|| "No running lobby found for this app.".to_string())?;
    api.lobbies()
        .join(lobby.id, session_id, None)
        .await
        .map_err(|error| error.to_string())?;
    Ok(())
}

async fn stop_app(
    api: &wolf_api::WolfApi,
    profile_id: &str,
    app: &AppCardData,
) -> Result<(), String> {
    let lobby = running_lobby(api, profile_id, app, false)
        .await?
        .ok_or_else(|| "No running lobby found for this app.".to_string())?;
    api.lobbies()
        .stop(lobby.id, None)
        .await
        .map_err(|error| error.to_string())?;
    Ok(())
}

async fn running_lobby(
    api: &wolf_api::WolfApi,
    profile_id: &str,
    app: &AppCardData,
    multi_user: bool,
) -> Result<Option<Lobby>, String> {
    let lobbies = api
        .lobbies()
        .list()
        .await
        .map_err(|error| error.to_string())?;
    Ok(lobbies
        .lobbies
        .into_iter()
        .find(|lobby| is_app_lobby(profile_id, &app.source, lobby, multi_user)))
}

fn build_lobby(
    profile_id: &str,
    app: &AppCardData,
    session: &wolf_api::sessions::Session,
    multi_user: bool,
    name: String,
    pin: Option<Vec<i64>>,
) -> CreateLobbyRequest {
    let runner_name = match &app.source.runner {
        Runner::Docker(runner) => &runner.name,
        Runner::Cmd(_) => &app.source.id,
    };

    CreateLobbyRequest {
        audio_settings: AudioSettings {
            channel_count: session.audio_channel_count,
        },
        client_settings: session
            .client_settings
            .as_ref()
            .map(partial_client_settings),
        icon_png_path: app.source.icon_png_path.clone(),
        multi_user,
        name,
        pin,
        profile_id: profile_id.to_string(),
        runner: app.source.runner.clone(),
        runner_state_folder: format!("profile-data/{profile_id}/{runner_name}"),
        stop_when_everyone_leaves: false,
        video_settings: VideoSettings {
            height: session.video_height,
            refresh_rate: session.video_refresh_rate,
            runner_render_node: app.source.render_node.clone(),
            video_producer_buffer_caps: std::env::var("WOLF_VIDEO_BUFFER_CAPS").unwrap_or_default(),
            wayland_render_node: app.source.render_node.clone(),
            width: session.video_width,
        },
    }
}

async fn creator_lobby_name(api: &wolf_api::WolfApi, profile_id: &str) -> Result<String, String> {
    let profile = api
        .profiles()
        .list()
        .await
        .map_err(|error| error.to_string())?
        .profiles
        .into_iter()
        .find(|profile| profile.id == profile_id)
        .ok_or_else(|| "Profile not found.".to_string())?;

    Ok(format!("{}'s lobby", profile.name))
}

fn partial_client_settings(settings: &ClientSettings) -> PartialClientSettings {
    PartialClientSettings {
        controllers_override: Some(
            settings
                .controllers_override
                .iter()
                .copied()
                .map(partial_controller_override)
                .collect(),
        ),
        h_scroll_acceleration: Some(settings.h_scroll_acceleration),
        motion_controller_override: Some(partial_motion_controller_override(
            settings.motion_controller_override,
        )),
        mouse_acceleration: Some(settings.mouse_acceleration),
        run_gid: Some(settings.run_gid),
        run_uid: Some(settings.run_uid),
        v_scroll_acceleration: Some(settings.v_scroll_acceleration),
    }
}

fn partial_motion_controller_override(
    controller: ClientSettingsMotionControllerOverride,
) -> PartialClientSettingsMotionControllerOverride {
    match controller {
        ClientSettingsMotionControllerOverride::Xbox => {
            PartialClientSettingsMotionControllerOverride::Xbox
        }
        ClientSettingsMotionControllerOverride::Ps => {
            PartialClientSettingsMotionControllerOverride::Ps
        }
        ClientSettingsMotionControllerOverride::Nintendo => {
            PartialClientSettingsMotionControllerOverride::Nintendo
        }
        ClientSettingsMotionControllerOverride::Auto => {
            PartialClientSettingsMotionControllerOverride::Auto
        }
    }
}

fn partial_controller_override(
    controller: ClientSettingsControllersOverrideItem,
) -> PartialClientSettingsControllersOverrideItem {
    match controller {
        ClientSettingsControllersOverrideItem::Xbox => {
            PartialClientSettingsControllersOverrideItem::Xbox
        }
        ClientSettingsControllersOverrideItem::Ps => {
            PartialClientSettingsControllersOverrideItem::Ps
        }
        ClientSettingsControllersOverrideItem::Nintendo => {
            PartialClientSettingsControllersOverrideItem::Nintendo
        }
        ClientSettingsControllersOverrideItem::Auto => {
            PartialClientSettingsControllersOverrideItem::Auto
        }
    }
}

fn fallback_session() -> wolf_api::sessions::Session {
    wolf_api::sessions::Session {
        aes_iv: String::new(),
        aes_key: String::new(),
        app_id: None,
        audio_channel_count: 2,
        client_id: None,
        client_ip: String::new(),
        client_settings: None,
        rtsp_fake_ip: String::new(),
        video_height: 1080,
        video_refresh_rate: 60,
        video_width: 1920,
    }
}

pub fn api_error_message(error: ApiError) -> String {
    match error {
        ApiError::Timeout => "Request timed out".to_string(),
        ApiError::Wolf { message, .. } => message,
        ApiError::Status { body, .. } => body,
        error => error.to_string(),
    }
}

/// App dialog error text, matching the Dioxus app.
pub fn error_message(action: AppAction, error: &str) -> String {
    if error.eq_ignore_ascii_case("Request timed out") {
        return format!("{} timed out. Try again.", action.label());
    }

    if matches!(action, AppAction::StartCoop)
        && error.eq_ignore_ascii_case("Lobby or session not found")
    {
        return "Lobby or session not found. Refresh and try again.".to_string();
    }

    format!("{} failed. Try again.", action.label())
}

/// Lobby dialog error text, matching the Dioxus app.
pub fn lobby_error_message(action: LobbyAction, error: Option<&str>) -> String {
    let Some(error) = error else {
        return format!("{} did not complete. Try again.", action.label());
    };

    if error.eq_ignore_ascii_case("Invalid PIN") {
        return INCORRECT_PIN_MESSAGE.to_string();
    }

    if error.eq_ignore_ascii_case("Request timed out") {
        return format!("{} timed out. Try again.", action.label());
    }

    if error.eq_ignore_ascii_case("Lobby or session not found") {
        return "Lobby or session not found. Refresh and try again.".to_string();
    }

    format!("{} failed: {error}", action.label())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_client_settings_preserve_motion_controller_override() {
        let cases = [
            (
                ClientSettingsMotionControllerOverride::Xbox,
                PartialClientSettingsMotionControllerOverride::Xbox,
            ),
            (
                ClientSettingsMotionControllerOverride::Ps,
                PartialClientSettingsMotionControllerOverride::Ps,
            ),
            (
                ClientSettingsMotionControllerOverride::Nintendo,
                PartialClientSettingsMotionControllerOverride::Nintendo,
            ),
            (
                ClientSettingsMotionControllerOverride::Auto,
                PartialClientSettingsMotionControllerOverride::Auto,
            ),
        ];

        for (source, expected) in cases {
            let settings = ClientSettings {
                controllers_override: Vec::new(),
                h_scroll_acceleration: 1.0,
                motion_controller_override: source,
                mouse_acceleration: 2.0,
                run_gid: 1000,
                run_uid: 1000,
                v_scroll_acceleration: 3.0,
            };

            assert_eq!(
                partial_client_settings(&settings).motion_controller_override,
                Some(expected)
            );
        }
    }

    #[test]
    fn controller_overrides_are_mapped_without_loss() {
        let cases = [
            (
                ClientSettingsControllersOverrideItem::Xbox,
                PartialClientSettingsControllersOverrideItem::Xbox,
            ),
            (
                ClientSettingsControllersOverrideItem::Ps,
                PartialClientSettingsControllersOverrideItem::Ps,
            ),
            (
                ClientSettingsControllersOverrideItem::Nintendo,
                PartialClientSettingsControllersOverrideItem::Nintendo,
            ),
            (
                ClientSettingsControllersOverrideItem::Auto,
                PartialClientSettingsControllersOverrideItem::Auto,
            ),
        ];

        for (source, expected) in cases {
            assert_eq!(partial_controller_override(source), expected);
        }
    }

    #[test]
    fn app_errors_use_dioxus_wording() {
        assert_eq!(
            error_message(AppAction::Start, "Request timed out"),
            "Start timed out. Try again."
        );
        assert_eq!(
            error_message(AppAction::StartCoop, "Lobby or session not found"),
            "Lobby or session not found. Refresh and try again."
        );
        assert_eq!(
            error_message(AppAction::Start, "boom"),
            "Start failed. Try again."
        );
    }

    #[test]
    fn lobby_errors_use_dioxus_wording() {
        assert_eq!(
            lobby_error_message(LobbyAction::Join, Some("Invalid PIN")),
            INCORRECT_PIN_MESSAGE
        );
        assert_eq!(
            lobby_error_message(LobbyAction::Stop, Some("Request timed out")),
            "Lobby stop timed out. Try again."
        );
        assert_eq!(
            lobby_error_message(LobbyAction::Join, Some("Lobby or session not found")),
            "Lobby or session not found. Refresh and try again."
        );
        assert_eq!(
            lobby_error_message(LobbyAction::Join, Some("boom")),
            "Lobby join failed: boom"
        );
        assert_eq!(
            lobby_error_message(LobbyAction::Stop, None),
            "Lobby stop did not complete. Try again."
        );
    }

    #[test]
    fn profile_pin_must_match_exactly() {
        let pin = vec![1, 2, 3, 4];
        assert!(profile_pin_matches(Some(&pin), &[1, 2, 3, 4]));
        assert!(!profile_pin_matches(Some(&pin), &[1, 2, 3]));
        assert!(!profile_pin_matches(None, &[1, 2, 3, 4]));
    }

    #[test]
    fn a_finished_app_action_dismisses_its_dialog_like_dioxus() {
        use crate::dialogs::Dialog;

        let mut s = crate::state::State::default();
        crate::fixtures::fill(&mut s);
        s.screen = crate::state::Screen::ProfileApps {
            profile_id: crate::fixtures::ALICE_PROFILE_ID.to_owned(),
        };
        let mut tx = Tx::default();
        crate::dialogs::open(
            &mut s,
            &mut tx,
            Dialog::AppActions {
                profile_id: crate::fixtures::ALICE_PROFILE_ID.to_owned(),
                app_id: "254488297".to_owned(),
            },
        );
        s.domain.pending_app_action = Some(PendingAppAction {
            profile_id: crate::fixtures::ALICE_PROFILE_ID.to_owned(),
            app_id: "254488297".to_owned(),
            action: AppAction::Start,
        });

        finish_app_action(
            &mut s,
            &mut tx,
            AppAction::Start,
            crate::fixtures::ALICE_PROFILE_ID,
            "254488297",
            Err("Wolf did not start the game.".to_owned()),
        );

        assert!(
            s.dialogs.open.is_none(),
            "a failed action still dismisses the menu"
        );
        assert!(s.domain.pending_app_action.is_none());
        assert_eq!(
            s.toasts.messages().len(),
            1,
            "the failure is reported as one toast"
        );
    }

    #[test]
    fn removing_a_stopped_lobby_clears_it_from_every_list() {
        let mut s = crate::state::State::default();
        crate::fixtures::fill(&mut s);
        assert!(
            s.domain
                .lobbies
                .iter()
                .any(|lobby| lobby.id == "fixture-lobby-coop")
        );
        assert!(
            s.domain
                .apps_ready(crate::fixtures::STRESS_PROFILE_ID)
                .is_some_and(|data| data
                    .lobbies
                    .iter()
                    .any(|lobby| lobby.id == "fixture-lobby-arcade"))
        );

        remove_lobby(&mut s, "fixture-lobby-coop");
        remove_lobby(&mut s, "fixture-lobby-arcade");

        assert!(s.domain.lobbies.is_empty());
        for data in s
            .domain
            .profile_apps
            .values()
            .filter_map(crate::domain::Loadable::ready)
        {
            assert!(data.lobbies.is_empty());
        }
    }
}
