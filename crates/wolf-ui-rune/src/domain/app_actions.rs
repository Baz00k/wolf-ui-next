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
use crate::state::State;
use crate::ui::toast::ToastKind;

pub const INCORRECT_PIN_MESSAGE: &str = "Incorrect PIN. Try again.";

/// Why a lobby action failed, as far as the player's message is concerned. Built once from
/// [`ApiError`] ([`From`]) so every action words the same failure the same way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionError {
    /// The request (or Wolf's own wait on the lobby) ran out of time.
    Timeout,
    /// Wolf rejected the lobby PIN.
    InvalidPin,
    /// Wolf no longer knows the lobby or this session.
    NotFound,
    /// No `WOLF_SESSION_ID`: this UI is not running for a Moonlight session.
    NoSession,
    /// Connect/Stop found no lobby running the app.
    NoRunningLobby,
    /// Anything else: Wolf's message, or the transport failure for the log.
    Other(String),
}

impl From<ApiError> for ActionError {
    fn from(error: ApiError) -> Self {
        match error {
            ApiError::Timeout => Self::Timeout,
            ApiError::Wolf { message, .. } | ApiError::Status { body: message, .. } => {
                Self::from_wolf(message)
            }
            error => Self::Other(error.to_string()),
        }
    }
}

impl ActionError {
    /// Wolf answers lobby failures with a fixed message (`lobbies.cpp`, `endpoints.cpp`).
    fn from_wolf(message: String) -> Self {
        if message.eq_ignore_ascii_case("Invalid PIN") {
            Self::InvalidPin
        } else if message.eq_ignore_ascii_case("Lobby or session not found") {
            Self::NotFound
        } else {
            Self::Other(message)
        }
    }
}

impl std::fmt::Display for ActionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Timeout => f.write_str("Request timed out"),
            Self::InvalidPin => f.write_str("Invalid PIN"),
            Self::NotFound => f.write_str("Lobby or session not found"),
            Self::NoSession => f.write_str("WOLF_SESSION_ID is not set."),
            Self::NoRunningLobby => f.write_str("No running lobby found for this app."),
            Self::Other(message) => f.write_str(message),
        }
    }
}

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
    let session_id = session_id(s);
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
                let result = app_action(&client, &profile_id, &app, action, pin, session_id).await;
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
    result: Result<(), ActionError>,
) {
    s.domain.pending_app_action = None;
    match result {
        Ok(()) => {
            crate::domain::apps::refresh_apps(s, profile_id);
        }
        Err(error) => {
            s.toasts
                .push(tx, ToastKind::Error, error_message(action, &error), None);
            tracing::warn!(%error, action = action.label(), "app action failed");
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

    let session_id = session_id(s);
    s.domain.pending_lobby_action = Some(PendingLobbyAction {
        lobby_id: lobby_id.clone(),
        action: LobbyAction::Join,
    });

    api.run(
        move |client| {
            let lobby_id = lobby_id.clone();
            async move {
                let result = match session_id {
                    Ok(session_id) => client
                        .lobbies()
                        .join(lobby_id.clone(), session_id, pin)
                        .await
                        .map(|_| ())
                        .map_err(ActionError::from),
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
                    lobby_error_message(LobbyAction::Join, &error),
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
                        .map(|_| ())
                        .map_err(ActionError::from);
                    (lobby_id, result)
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
                        lobby_error_message(LobbyAction::Stop, &error),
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

/// This UI's Moonlight session, read from state on the UI thread (never from the environment on
/// a worker), ready to move into a request.
fn session_id(s: &State) -> Result<String, ActionError> {
    s.domain
        .session_id
        .clone()
        .map_err(|_| ActionError::NoSession)
}

/// Runs the actual app action. Blocking network work happens here, off the UI thread.
async fn app_action(
    api: &wolf_api::WolfApi,
    profile_id: &str,
    app: &AppCardData,
    action: AppAction,
    pin: Option<Vec<i64>>,
    session_id: Result<String, ActionError>,
) -> Result<(), ActionError> {
    match action {
        AppAction::Start => start_app(api, profile_id, app, false, None, session_id?).await,
        AppAction::Connect => connect_app(api, profile_id, app, session_id?).await,
        AppAction::StartCoop => start_app(api, profile_id, app, true, pin, session_id?).await,
        AppAction::Stop => stop_app(api, profile_id, app).await,
        // `run_app_action` starts pulls before it gets here.
        AppAction::CheckUpdate | AppAction::Download => Ok(()),
    }
}

async fn start_app(
    api: &wolf_api::WolfApi,
    profile_id: &str,
    app: &AppCardData,
    multi_user: bool,
    pin: Option<Vec<i64>>,
    session_id: String,
) -> Result<(), ActionError> {
    let session = api
        .sessions()
        .by_client_id(&session_id)
        .await?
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
                    .unwrap_or_else(|| app.title.clone())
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
            api.lobbies().create(&lobby).await?.lobby_id
        }
    };

    api.lobbies().join(lobby_id, session_id, pin).await?;
    Ok(())
}

async fn connect_app(
    api: &wolf_api::WolfApi,
    profile_id: &str,
    app: &AppCardData,
    session_id: String,
) -> Result<(), ActionError> {
    let lobby = running_lobby(api, profile_id, app, false)
        .await?
        .ok_or(ActionError::NoRunningLobby)?;
    api.lobbies().join(lobby.id, session_id, None).await?;
    Ok(())
}

async fn stop_app(
    api: &wolf_api::WolfApi,
    profile_id: &str,
    app: &AppCardData,
) -> Result<(), ActionError> {
    let lobby = running_lobby(api, profile_id, app, false)
        .await?
        .ok_or(ActionError::NoRunningLobby)?;
    api.lobbies().stop(lobby.id, None).await?;
    Ok(())
}

async fn running_lobby(
    api: &wolf_api::WolfApi,
    profile_id: &str,
    app: &AppCardData,
    multi_user: bool,
) -> Result<Option<Lobby>, ActionError> {
    let lobbies = api.lobbies().list().await?;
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

/// "Alice's lobby", or `None` when the profile can't be read (the caller names it after the app).
async fn creator_lobby_name(api: &wolf_api::WolfApi, profile_id: &str) -> Option<String> {
    let profile = api
        .profiles()
        .list()
        .await
        .ok()?
        .profiles
        .into_iter()
        .find(|profile| profile.id == profile_id)?;

    Some(format!("{}'s lobby", profile.name))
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

/// App dialog error text, matching the Dioxus app.
pub fn error_message(action: AppAction, error: &ActionError) -> String {
    match error {
        ActionError::Timeout => format!("{} timed out. Try again.", action.label()),
        ActionError::NotFound if action == AppAction::StartCoop => {
            "Lobby or session not found. Refresh and try again.".to_string()
        }
        _ => format!("{} failed. Try again.", action.label()),
    }
}

/// Lobby dialog error text, matching the Dioxus app.
pub fn lobby_error_message(action: LobbyAction, error: &ActionError) -> String {
    match error {
        ActionError::InvalidPin => INCORRECT_PIN_MESSAGE.to_string(),
        ActionError::Timeout => format!("{} timed out. Try again.", action.label()),
        ActionError::NotFound => "Lobby or session not found. Refresh and try again.".to_string(),
        error => format!("{} failed: {error}", action.label()),
    }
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
            error_message(AppAction::Start, &ActionError::Timeout),
            "Start timed out. Try again."
        );
        assert_eq!(
            error_message(AppAction::StartCoop, &ActionError::NotFound),
            "Lobby or session not found. Refresh and try again."
        );
        assert_eq!(
            error_message(AppAction::Start, &ActionError::Other("boom".into())),
            "Start failed. Try again."
        );
    }

    #[test]
    fn lobby_errors_use_dioxus_wording() {
        assert_eq!(
            lobby_error_message(LobbyAction::Join, &ActionError::InvalidPin),
            INCORRECT_PIN_MESSAGE
        );
        assert_eq!(
            lobby_error_message(LobbyAction::Stop, &ActionError::Timeout),
            "Lobby stop timed out. Try again."
        );
        assert_eq!(
            lobby_error_message(LobbyAction::Join, &ActionError::NotFound),
            "Lobby or session not found. Refresh and try again."
        );
        assert_eq!(
            lobby_error_message(LobbyAction::Join, &ActionError::Other("boom".into())),
            "Lobby join failed: boom"
        );
    }

    #[test]
    fn api_errors_convert_once_into_what_the_player_is_told() {
        assert_eq!(ActionError::from(ApiError::Timeout), ActionError::Timeout);
        let wolf = |message: &str| ActionError::from_wolf(message.to_string());
        assert_eq!(wolf("Invalid PIN"), ActionError::InvalidPin);
        assert_eq!(wolf("lobby or session NOT found"), ActionError::NotFound);
        assert_eq!(
            wolf("Lobby is full"),
            ActionError::Other("Lobby is full".to_string())
        );
    }

    /// Wolf accepts the connection and never answers. Connect and Stop used to stringify the
    /// timeout as "Wolf API request timed out", which the copy never matched, so they said
    /// "failed" where Start said "timed out".
    #[test]
    fn a_stop_that_times_out_says_it_timed_out() {
        let client = silent_wolf();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let data = crate::fixtures::apps_data(crate::fixtures::ALICE_PROFILE_ID);
        let app = crate::domain::apps::app_cards(
            &data,
            crate::fixtures::ALICE_PROFILE_ID,
            crate::domain::AppFilter::Available,
        )
        .remove(0);

        for action in [AppAction::Stop, AppAction::Connect, AppAction::Start] {
            let error = runtime
                .block_on(app_action(
                    &client,
                    crate::fixtures::ALICE_PROFILE_ID,
                    &app,
                    action,
                    None,
                    Ok("4242".to_string()),
                ))
                .expect_err("Wolf never answered");

            assert_eq!(
                error_message(action, &error),
                format!("{} timed out. Try again.", action.label())
            );
        }
    }

    /// A Wolf API client whose server accepts connections and never answers.
    fn silent_wolf() -> wolf_api::WolfApi {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let mut held = Vec::new();
            for stream in listener.incoming() {
                held.push(stream);
            }
        });
        wolf_api::client_with_config(
            wolf_api::ClientConfig::new()
                .transport(wolf_api::ApiTransport::Tcp)
                .base_url(format!("http://{addr}"))
                .request_timeout(std::time::Duration::from_millis(200)),
        )
        .unwrap()
    }

    #[test]
    fn actions_read_the_session_from_state() {
        let mut s = crate::state::State::default();
        s.domain.session_id = Ok("moonlight-7".to_string());
        assert_eq!(session_id(&s), Ok("moonlight-7".to_string()));
        s.domain.session_id = Err("WOLF_SESSION_ID is not set.".to_string());
        assert_eq!(session_id(&s), Err(ActionError::NoSession));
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
            Err(ActionError::Other(
                "Wolf did not start the game.".to_owned(),
            )),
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
