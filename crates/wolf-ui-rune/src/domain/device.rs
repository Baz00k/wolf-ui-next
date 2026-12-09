//! This device's Wolf client settings (controller type, mouse and scroll speed) and a summary of
//! the stream it is receiving. OWNER: settings agent.
//!
//! Wolf identifies the Moonlight client behind this Wolf UI by `WOLF_SESSION_ID` (the same id
//! `app_actions` uses to find this session). Two values exist per setting:
//!
//! * **saved**: the paired client's entry in Wolf's config (`GET /api/v1/clients`). Changes go
//!   here (`POST /api/v1/clients/settings`).
//! * **active**: the copy this stream session started with (`GET /api/v1/sessions`). Wolf's input
//!   handler and joypad creation read only this one, so a saved change applies the next time the
//!   device connects. When the two differ the settings page says so.

use wolf_api::clients::{ClientSettings, ControllerType as WireController, PartialClientSettings};
use wolf_api::types::ClientSettingsControllersOverrideItem as SessionController;

use crate::domain::Loadable;
use crate::state::State;
use crate::ui::toast::ToastKind;

/// Moonlight reports up to 16 controllers; one type is written for every slot.
pub const MAX_CONTROLLERS: usize = 16;

/// The controller type games see. `Automatic` lets Wolf use what Moonlight reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControllerType {
    Automatic,
    Xbox,
    PlayStation,
    Nintendo,
}

impl ControllerType {
    pub const ALL: [Self; 4] = [
        Self::Automatic,
        Self::Xbox,
        Self::PlayStation,
        Self::Nintendo,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Automatic",
            Self::Xbox => "Xbox",
            Self::PlayStation => "PlayStation",
            Self::Nintendo => "Nintendo",
        }
    }

    fn from_session(value: SessionController) -> Self {
        match value {
            SessionController::Auto => Self::Automatic,
            SessionController::Xbox => Self::Xbox,
            SessionController::Ps => Self::PlayStation,
            SessionController::Nintendo => Self::Nintendo,
        }
    }

    fn wire(self) -> WireController {
        match self {
            Self::Automatic => WireController::Auto,
            Self::Xbox => WireController::Xbox,
            Self::PlayStation => WireController::Ps,
            Self::Nintendo => WireController::Nintendo,
        }
    }
}

/// The controller row: one type for every slot, or a per-slot mix set in Wolf's config.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControllerSetting {
    Uniform(ControllerType),
    Mixed,
}

impl ControllerSetting {
    /// Slots missing from the list are automatic; a list whose entries all agree is that type
    /// (a one-pad device configured as `["PS"]` reads "PlayStation", which is what was meant).
    fn from_overrides(overrides: &[SessionController]) -> Self {
        let mut types = overrides
            .iter()
            .map(|value| ControllerType::from_session(*value));
        let Some(first) = types.next() else {
            return Self::Uniform(ControllerType::Automatic);
        };
        if types.all(|other| other == first) {
            Self::Uniform(first)
        } else {
            Self::Mixed
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Uniform(value) => value.label(),
            Self::Mixed => "Custom",
        }
    }
}

/// Speed presets for the mouse and scroll rows (Wolf's acceleration factor).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeedPreset {
    Slower,
    Default,
    Faster,
    Fastest,
}

impl SpeedPreset {
    pub const ALL: [Self; 4] = [Self::Slower, Self::Default, Self::Faster, Self::Fastest];

    pub fn factor(self) -> f64 {
        match self {
            Self::Slower => 0.5,
            Self::Default => 1.0,
            Self::Faster => 1.5,
            Self::Fastest => 2.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Slower => "Slower",
            Self::Default => "Default",
            Self::Faster => "Faster",
            Self::Fastest => "Fastest",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Self::Slower => "0.5×",
            Self::Default => "1×",
            Self::Faster => "1.5×",
            Self::Fastest => "2×",
        }
    }
}

/// A speed row: a preset, or a factor set outside the presets (`None` when vertical and
/// horizontal scroll differ).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Speed {
    Preset(SpeedPreset),
    Custom(Option<f64>),
}

impl Speed {
    fn from_factor(factor: f64) -> Self {
        SpeedPreset::ALL
            .into_iter()
            .find(|preset| (preset.factor() - factor).abs() < 1e-3)
            .map_or(Self::Custom(Some(factor)), Self::Preset)
    }

    fn from_scroll(vertical: f64, horizontal: f64) -> Self {
        if (vertical - horizontal).abs() < 1e-3 {
            Self::from_factor(vertical)
        } else {
            Self::Custom(None)
        }
    }

    pub fn label(self) -> String {
        match self {
            Self::Preset(preset) => preset.label().to_string(),
            Self::Custom(Some(factor)) => format!("Custom ({}×)", trim_factor(factor)),
            Self::Custom(None) => "Custom".to_string(),
        }
    }
}

fn trim_factor(factor: f64) -> String {
    let text = format!("{factor:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The three device rows, as saved or as active in this session.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeviceValues {
    pub controller: ControllerSetting,
    pub mouse: Speed,
    pub scroll: Speed,
}

impl DeviceValues {
    fn from_settings(settings: &ClientSettings) -> Self {
        Self {
            controller: ControllerSetting::from_overrides(&settings.controllers_override),
            mouse: Speed::from_factor(settings.mouse_acceleration),
            scroll: Speed::from_scroll(
                settings.v_scroll_acceleration,
                settings.h_scroll_acceleration,
            ),
        }
    }

    /// Whether `setting` differs between `self` and `other`.
    pub fn differs(&self, other: &Self, setting: DeviceSetting) -> bool {
        match setting {
            DeviceSetting::Controller => self.controller != other.controller,
            DeviceSetting::Mouse => self.mouse != other.mouse,
            DeviceSetting::Scroll => self.scroll != other.scroll,
        }
    }
}

/// One of the three device rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceSetting {
    Controller,
    Mouse,
    Scroll,
}

impl DeviceSetting {
    pub const ALL: [Self; 3] = [Self::Controller, Self::Mouse, Self::Scroll];

    pub fn title(self) -> &'static str {
        match self {
            Self::Controller => "Controller type",
            Self::Mouse => "Mouse speed",
            Self::Scroll => "Scroll speed",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Controller => "The controller games see when you connect a pad",
            Self::Mouse => "Pointer speed for a mouse or trackpad",
            Self::Scroll => "Scroll wheel and trackpad scrolling speed",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Controller => "controller",
            Self::Mouse => "mouse",
            Self::Scroll => "scroll",
        }
    }

    /// The choices the picker lists, in order.
    pub fn choices(self) -> Vec<DeviceChoice> {
        match self {
            Self::Controller => ControllerType::ALL
                .into_iter()
                .map(DeviceChoice::Controller)
                .collect(),
            Self::Mouse => SpeedPreset::ALL
                .into_iter()
                .map(DeviceChoice::Mouse)
                .collect(),
            Self::Scroll => SpeedPreset::ALL
                .into_iter()
                .map(DeviceChoice::Scroll)
                .collect(),
        }
    }
}

/// A value picked in a device setting's picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceChoice {
    Controller(ControllerType),
    Mouse(SpeedPreset),
    Scroll(SpeedPreset),
}

impl DeviceChoice {
    pub fn setting(self) -> DeviceSetting {
        match self {
            Self::Controller(_) => DeviceSetting::Controller,
            Self::Mouse(_) => DeviceSetting::Mouse,
            Self::Scroll(_) => DeviceSetting::Scroll,
        }
    }

    /// The picker row: "PlayStation", "Faster (1.5×)".
    pub fn picker_label(self) -> String {
        match self {
            Self::Controller(value) => value.label().to_string(),
            Self::Mouse(preset) | Self::Scroll(preset) => {
                format!("{} ({})", preset.label(), preset.detail())
            }
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Controller(ControllerType::Automatic) => "automatic",
            Self::Controller(ControllerType::Xbox) => "xbox",
            Self::Controller(ControllerType::PlayStation) => "playstation",
            Self::Controller(ControllerType::Nintendo) => "nintendo",
            Self::Mouse(preset) | Self::Scroll(preset) => match preset {
                SpeedPreset::Slower => "slower",
                SpeedPreset::Default => "default",
                SpeedPreset::Faster => "faster",
                SpeedPreset::Fastest => "fastest",
            },
        }
    }

    /// Whether this choice is what `values` holds.
    pub fn is_current(self, values: &DeviceValues) -> bool {
        match self {
            Self::Controller(value) => values.controller == ControllerSetting::Uniform(value),
            Self::Mouse(preset) => values.mouse == Speed::Preset(preset),
            Self::Scroll(preset) => values.scroll == Speed::Preset(preset),
        }
    }

    fn apply(self, values: &mut DeviceValues) {
        match self {
            Self::Controller(value) => values.controller = ControllerSetting::Uniform(value),
            Self::Mouse(preset) => values.mouse = Speed::Preset(preset),
            Self::Scroll(preset) => values.scroll = Speed::Preset(preset),
        }
    }

    /// The partial update Wolf merges into the client's saved settings.
    fn request(self) -> PartialClientSettings {
        match self {
            // An empty list is Wolf's "every slot automatic".
            Self::Controller(ControllerType::Automatic) => PartialClientSettings {
                controllers_override: Some(Vec::new()),
                ..PartialClientSettings::default()
            },
            Self::Controller(value) => PartialClientSettings {
                controllers_override: Some(vec![value.wire(); MAX_CONTROLLERS]),
                ..PartialClientSettings::default()
            },
            Self::Mouse(preset) => PartialClientSettings {
                mouse_acceleration: Some(preset.factor()),
                ..PartialClientSettings::default()
            },
            Self::Scroll(preset) => PartialClientSettings {
                v_scroll_acceleration: Some(preset.factor()),
                h_scroll_acceleration: Some(preset.factor()),
                ..PartialClientSettings::default()
            },
        }
    }
}

/// What this stream session is receiving, for the section's summary line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamSummary {
    pub width: i64,
    pub height: i64,
    pub refresh_hz: i64,
    pub audio_channels: i64,
    pub client_ip: String,
}

impl StreamSummary {
    /// `1920 × 1080 at 60 Hz · Stereo · 192.168.1.20`.
    pub fn line(&self) -> String {
        let mut parts = Vec::with_capacity(3);
        if self.width > 0 && self.height > 0 {
            let mut video = format!("{} × {}", self.width, self.height);
            if self.refresh_hz > 0 {
                video.push_str(&format!(" at {} Hz", self.refresh_hz));
            }
            parts.push(video);
        }
        if let Some(audio) = audio_label(self.audio_channels) {
            parts.push(audio);
        }
        if !self.client_ip.is_empty() {
            parts.push(self.client_ip.clone());
        }
        parts.join(" · ")
    }
}

fn audio_label(channels: i64) -> Option<String> {
    match channels {
        n if n <= 0 => None,
        1 => Some("Mono".to_string()),
        2 => Some("Stereo".to_string()),
        6 => Some("5.1 surround".to_string()),
        8 => Some("7.1 surround".to_string()),
        n => Some(format!("{n} audio channels")),
    }
}

/// This device inside a Moonlight session.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceState {
    pub client_id: String,
    pub stream: StreamSummary,
    /// In Wolf's config: what the next session will use. The rows show these.
    pub saved: DeviceValues,
    /// What this session started with.
    pub active: DeviceValues,
    /// A save is in flight for this row; its value is already the new one.
    pub saving: Option<DeviceSetting>,
}

impl DeviceState {
    /// Saved but not in effect yet: applies the next time the device connects.
    pub fn applies_next_session(&self, setting: DeviceSetting) -> bool {
        self.saved.differs(&self.active, setting)
    }
}

/// Whether Wolf UI is running for a Moonlight client at all.
#[derive(Debug, Clone, PartialEq)]
pub enum Device {
    Streaming(DeviceState),
    /// No `WOLF_SESSION_ID`, or Wolf has no session for it (a dev run, a headless scene).
    NotStreaming,
}

/// Device section data plus whether a refresh is in flight. A refresh keeps the rows on screen
/// so a re-entered page never loses the focused row to placeholders.
#[derive(Debug, Default)]
pub struct DeviceData {
    pub state: Loadable<Device>,
    pub requesting: bool,
}

impl DeviceData {
    pub fn streaming(&self) -> Option<&DeviceState> {
        match self.state.ready() {
            Some(Device::Streaming(state)) => Some(state),
            _ => None,
        }
    }

    fn streaming_mut(&mut self) -> Option<&mut DeviceState> {
        match self.state.ready_mut() {
            Some(Device::Streaming(state)) => Some(state),
            _ => None,
        }
    }
}

pub const LOAD_ERROR: &str = "Couldn't load this device's settings from Wolf.";

/// Load (or refresh) this device's settings. Never stacks requests.
pub fn load_device(s: &mut State) {
    if s.domain.device.requesting {
        return;
    }
    let Ok(session_id) = crate::domain::session::session_id(s).map(str::to_string) else {
        s.domain.device.state.set_ready(Device::NotStreaming);
        return;
    };
    let Some(api) = s.api.clone() else {
        return;
    };
    if !matches!(s.domain.device.state, Loadable::Ready(_)) {
        s.domain.device.state.set_loading();
    }
    s.domain.device.requesting = true;
    api.run(
        move |client| async move { fetch_device(&client, &session_id).await },
        |s, tx, result| {
            s.domain.device.requesting = false;
            match result {
                Ok(device) => {
                    // A save that started while this was in flight wins over the fetched value.
                    let saving = s
                        .domain
                        .device
                        .streaming()
                        .and_then(|state| state.saving.map(|setting| (setting, state.saved)));
                    s.domain.device.state.set_ready(device);
                    if let (Some((setting, saved)), Some(state)) =
                        (saving, s.domain.device.streaming_mut())
                    {
                        state.saving = Some(setting);
                        state.saved = saved;
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "failed to load device settings");
                    // Keep rows that are already on screen; only an empty section shows the error.
                    if !matches!(s.domain.device.state, Loadable::Ready(_)) {
                        s.domain.device.state.set_failed(LOAD_ERROR);
                    }
                }
            }
            tx.instant();
        },
    );
}

async fn fetch_device(api: &wolf_api::WolfApi, session_id: &str) -> Result<Device, String> {
    let (sessions_api, clients_api) = (api.sessions(), api.clients());
    let (sessions, clients) = tokio::join!(sessions_api.list(), clients_api.list());
    let sessions = sessions.map_err(|error| error.to_string())?;
    let Some(session) = sessions
        .sessions
        .into_iter()
        .find(|session| session.client_id.as_deref() == Some(session_id))
    else {
        return Ok(Device::NotStreaming);
    };
    let clients = clients.map_err(|error| error.to_string())?;
    let client_id = session
        .client_id
        .clone()
        .unwrap_or_else(|| session_id.to_string());
    let saved = clients
        .clients
        .into_iter()
        .find(|client| client.client_id == client_id)
        .map(|client| client.settings);
    let (saved, active) = match (saved, session.client_settings) {
        (Some(saved), Some(active)) => (saved, active),
        (Some(both), None) | (None, Some(both)) => (both.clone(), both),
        (None, None) => return Err("Wolf has no settings for this device.".to_string()),
    };
    Ok(Device::Streaming(DeviceState {
        client_id,
        stream: StreamSummary {
            width: session.video_width,
            height: session.video_height,
            refresh_hz: session.video_refresh_rate,
            audio_channels: session.audio_channel_count,
            client_ip: session.client_ip,
        },
        saved: DeviceValues::from_settings(&saved),
        active: DeviceValues::from_settings(&active),
        saving: None,
    }))
}

/// Save a picked value. The row shows it at once and stays disabled until Wolf answers; a
/// failure puts the old value back and says so.
pub fn save_device_choice(s: &mut State, choice: DeviceChoice) {
    let Some(api) = s.api.clone() else {
        return;
    };
    let Some(state) = s.domain.device.streaming_mut() else {
        return;
    };
    if state.saving.is_some() || choice.is_current(&state.saved) {
        return;
    }
    let setting = choice.setting();
    let previous = state.saved;
    choice.apply(&mut state.saved);
    state.saving = Some(setting);
    let client_id = state.client_id.clone();
    let request = choice.request();

    api.run(
        move |client| async move {
            let response = client
                .clients()
                .update_settings(&client_id, request)
                .await
                .map_err(|error| error.to_string())?;
            if response.success {
                Ok(())
            } else {
                Err("Wolf did not save the setting.".to_string())
            }
        },
        move |s, tx, result| {
            let Some(state) = s.domain.device.streaming_mut() else {
                return;
            };
            state.saving = None;
            if let Err(error) = result {
                tracing::warn!(%error, setting = setting.id(), "failed to save device setting");
                restore(&mut state.saved, &previous, setting);
                s.toasts.push(
                    tx,
                    ToastKind::Error,
                    format!(
                        "Couldn't save {}. Try again.",
                        setting.title().to_lowercase()
                    ),
                    None,
                );
            }
            tx.instant();
        },
    );
}

fn restore(saved: &mut DeviceValues, previous: &DeviceValues, setting: DeviceSetting) {
    match setting {
        DeviceSetting::Controller => saved.controller = previous.controller,
        DeviceSetting::Mouse => saved.mouse = previous.mouse,
        DeviceSetting::Scroll => saved.scroll = previous.scroll,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(overrides: Vec<SessionController>, mouse: f64, v: f64, h: f64) -> ClientSettings {
        ClientSettings {
            controllers_override: overrides,
            h_scroll_acceleration: h,
            motion_controller_override:
                wolf_api::types::ClientSettingsMotionControllerOverride::Auto,
            mouse_acceleration: mouse,
            run_gid: 1000,
            run_uid: 1000,
            v_scroll_acceleration: v,
        }
    }

    #[test]
    fn empty_or_automatic_overrides_read_as_automatic() {
        assert_eq!(
            ControllerSetting::from_overrides(&[]),
            ControllerSetting::Uniform(ControllerType::Automatic)
        );
        assert_eq!(
            ControllerSetting::from_overrides(&[SessionController::Auto; 3]),
            ControllerSetting::Uniform(ControllerType::Automatic)
        );
    }

    #[test]
    fn matching_overrides_read_as_one_type_and_a_mix_reads_custom() {
        assert_eq!(
            ControllerSetting::from_overrides(&[SessionController::Ps]),
            ControllerSetting::Uniform(ControllerType::PlayStation)
        );
        assert_eq!(
            ControllerSetting::from_overrides(&[SessionController::Ps, SessionController::Xbox]),
            ControllerSetting::Mixed
        );
        assert_eq!(ControllerSetting::Mixed.label(), "Custom");
    }

    #[test]
    fn speeds_snap_to_presets_and_keep_custom_factors() {
        assert_eq!(Speed::from_factor(1.0), Speed::Preset(SpeedPreset::Default));
        assert_eq!(Speed::from_factor(0.5), Speed::Preset(SpeedPreset::Slower));
        assert_eq!(Speed::from_factor(1.3).label(), "Custom (1.3×)");
        assert_eq!(
            Speed::from_scroll(1.5, 1.5),
            Speed::Preset(SpeedPreset::Faster)
        );
        assert_eq!(Speed::from_scroll(1.0, 2.0).label(), "Custom");
    }

    #[test]
    fn controller_choice_writes_every_slot_and_automatic_clears_them() {
        let xbox = DeviceChoice::Controller(ControllerType::Xbox).request();
        assert_eq!(
            xbox.controllers_override,
            Some(vec![WireController::Xbox; MAX_CONTROLLERS])
        );
        assert_eq!(
            xbox.mouse_acceleration, None,
            "only the picked field is sent"
        );

        let auto = DeviceChoice::Controller(ControllerType::Automatic).request();
        assert_eq!(auto.controllers_override, Some(Vec::new()));
    }

    #[test]
    fn scroll_choice_writes_both_axes() {
        let request = DeviceChoice::Scroll(SpeedPreset::Fastest).request();
        assert_eq!(request.v_scroll_acceleration, Some(2.0));
        assert_eq!(request.h_scroll_acceleration, Some(2.0));
        assert_eq!(request.controllers_override, None);
    }

    #[test]
    fn saved_values_differing_from_the_session_apply_next_time() {
        let active = DeviceValues::from_settings(&settings(Vec::new(), 1.0, 1.0, 1.0));
        let saved =
            DeviceValues::from_settings(&settings(vec![SessionController::Ps], 1.0, 1.0, 1.0));
        let state = DeviceState {
            client_id: "1".into(),
            stream: crate::fixtures::stream_summary(),
            saved,
            active,
            saving: None,
        };
        assert!(state.applies_next_session(DeviceSetting::Controller));
        assert!(!state.applies_next_session(DeviceSetting::Mouse));
    }

    #[test]
    fn stream_summary_reads_like_a_sentence() {
        assert_eq!(
            crate::fixtures::stream_summary().line(),
            "1920 × 1080 at 60 Hz · Stereo · 192.168.1.20"
        );
        let unknown = StreamSummary {
            width: 0,
            height: 0,
            refresh_hz: 0,
            audio_channels: 6,
            client_ip: String::new(),
        };
        assert_eq!(unknown.line(), "5.1 surround");
    }

    #[test]
    fn no_session_id_means_not_streaming_without_a_request() {
        let mut s = State::default();
        s.domain.session_id = Err("WOLF_SESSION_ID is not set.".into());
        load_device(&mut s);
        assert_eq!(s.domain.device.state, Loadable::Ready(Device::NotStreaming));
        assert!(!s.domain.device.requesting);
    }
}
