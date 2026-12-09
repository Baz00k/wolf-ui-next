//! Settings: one centred, scrolling column of sections, built for a controller at TV distance.
//! OWNER: settings agent. Design and rationale: `docs/settings-design.md`.
//!
//! Every section exists only with the admin's grant for it ([`crate::permissions`]); with none,
//! the profiles screen has no cog and this page can't be reached.
//!
//! * **This device** (`device`): controller type, mouse speed and scroll speed, Wolf's settings
//!   for this Moonlight client. Each opens a picker ([`crate::dialogs::Dialog::DeviceSetting`]).
//! * **Sound** (`sounds`): interface sounds on/off ([`crate::preferences`]).
//! * **Pair a device** (`pairing`): Moonlight clients waiting to pair; each opens the PIN pad
//!   ([`crate::dialogs::Dialog::PairDevice`]).
//! * **Updates** (`update`): update the launcher image ([`crate::screens::image_updates`]).
//!
//! Focus is the shared geometric system over one column: Up/Down walk the rows, Up from the
//! first row reaches the header Back button, Left/Right do nothing, Back leaves for Profiles.
//! Entering focuses the first row that can act, every visit.

use rune::{Cx, El, ScrollSpec, Tx, col};

use crate::dialogs::Dialog;
use crate::domain::Loadable;
use crate::domain::device::{Device, DeviceSetting, DeviceState};
use crate::domain::pairing::PairRequest;
use crate::permissions::{DeviceGrant, PairingGrant, SoundsGrant};
use crate::state::{Screen, State};
use crate::theme::{bp, palette, space};
use crate::ui;
use crate::ui::interactive::Confirm;
use crate::ui::list::{ListRow, Tone, Trailing};

/// The scroll viewport (shared scroll-into-view margin is registered on it).
pub const SCROLL_KEY: &str = "settings/scroll";
/// Interface sounds toggle.
pub const SOUNDS_KEY: &str = "settings/sound/ui-sounds";
/// Retry after this device's settings failed to load.
pub const DEVICE_RETRY_KEY: &str = "settings/device/retry";
/// "No devices waiting" (pressing checks again) or retry after the pending list failed.
pub const PAIRING_REFRESH_KEY: &str = "settings/pairing/refresh";

const NEXT_SESSION_NOTE: &str = "Applies the next time you connect";
const NOT_STREAMING: &str = "Device settings are available while streaming from Moonlight.";

/// Focus key of a device setting row.
pub fn device_key(setting: DeviceSetting) -> String {
    format!("settings/device/{}", setting.id())
}

/// Focus key of a pending pair request's row.
pub fn pair_key(request: &PairRequest) -> String {
    format!("settings/pairing/{}", request.secret)
}

/// Screen-local state kept on `State::settings`.
#[derive(Default)]
pub struct SettingsState {
    /// Focus to resolve on the next layout (the page's entry row). `None` falls back to the shared
    /// remembered/first-focusable rule.
    pub entry_focus: Option<String>,
    /// The entry focus above was already resolved for this visit.
    pub focus_resolved: bool,
}

impl SettingsState {
    /// Ask for `key` (or the shared fallback) to take focus once this screen has a laid-out frame.
    pub fn focus_on_entry(&mut self, key: Option<String>) {
        self.entry_focus = key;
        self.focus_resolved = false;
    }

    /// Scenes resolve focus themselves (`focus.seed` + `rune::scene_focus`).
    pub fn focus_handled(&mut self) {
        self.entry_focus = None;
        self.focus_resolved = true;
    }
}

/// The row entering settings focuses: the first one that can act right now, in page order.
pub fn entry_key(s: &State) -> Option<String> {
    let permissions = s.domain.permissions;
    if permissions.device.is_some() && s.domain.device.streaming().is_some() {
        return Some(device_key(DeviceSetting::Controller));
    }
    if permissions.sounds.is_some() {
        return Some(SOUNDS_KEY.to_string());
    }
    if permissions.pairing.is_some() {
        match &s.domain.pairing.requests.data {
            Loadable::Ready(requests) => {
                return Some(
                    requests
                        .first()
                        .map_or(PAIRING_REFRESH_KEY.to_string(), pair_key),
                );
            }
            Loadable::Failed(_) => return Some(PAIRING_REFRESH_KEY.to_string()),
            Loadable::NotLoaded | Loadable::Loading => {}
        }
    }
    if permissions.update.is_some() {
        match &s.domain.wolf_ui_image.data {
            Loadable::Ready(_) => return Some(super::image_updates::UPDATE_KEY.to_string()),
            Loadable::Failed(_) => return Some(super::image_updates::RETRY_KEY.to_string()),
            Loadable::NotLoaded | Loadable::Loading => {}
        }
    }
    None
}

/// Entering settings (from `screens::navigate`): load what the granted sections show (a refresh
/// keeps rows that are already on screen) and focus the entry row once the page has laid out.
pub fn on_enter(s: &mut State, _tx: &mut Tx) {
    crate::focus::set_scroll_margin(s, SCROLL_KEY, space::S4);
    let permissions = s.domain.permissions;
    if let Some(grant) = permissions.device {
        crate::domain::device::load_device(s, grant);
    }
    if let Some(grant) = permissions.pairing {
        crate::domain::pairing::load_requests(s, grant);
    }
    if let Some(grant) = permissions.update {
        crate::domain::load_wolf_ui_image(s, grant);
    }
    let key = entry_key(s);
    s.settings.focus_on_entry(key);
}

/// The page's side padding: the column never comes closer to the window edge than this.
fn side_pad(width: f32) -> f32 {
    bp::at(width, 24.0, 48.0, 48.0, 48.0)
}

/// Where the centred column starts. The shell header uses it too, so Back and the title sit
/// on the column's edge: the page reads as one column, and Down from Back lands on the first
/// row straight below it instead of on whatever row the geometric search finds first.
pub fn column_left(width: f32) -> f32 {
    let pad = side_pad(width);
    match ui::list::column_max_width(width) {
        Some(max) => pad.max((width - max) / 2.0),
        None => pad,
    }
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let c = palette();
    let width = cx.window_size().0;
    let pad = side_pad(width);
    let permissions = s.domain.permissions;

    let mut list = col()
        .key("settings/list")
        .w_full()
        .gap(bp::at(width, 32.0, 40.0, 40.0, 40.0));
    if let Some(grant) = permissions.device {
        list = list.child(device_section(s, grant, width));
    }
    if let Some(grant) = permissions.sounds {
        list = list.child(sound_section(s, grant, width));
    }
    if let Some(grant) = permissions.pairing {
        list = list.child(pairing_section(s, grant, width));
    }
    if let Some(grant) = permissions.update {
        list = list.child(crate::screens::image_updates::section(s, grant, width));
    }
    if let Some(max) = ui::list::column_max_width(width) {
        list = list.max_w(max);
    }

    // The column is centred: on a wide screen a left-aligned list leaves the right half empty
    // and pulls the eye off the middle of the TV.
    let scroll = col()
        .key(SCROLL_KEY)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .scroll(ScrollSpec::default())
        .scroll_margin(space::S4)
        .px(pad)
        .pt(space::S2)
        .pb(space::S12)
        .child(list);

    col()
        .key("settings/screen")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(c.background)
        .on_layout_tx(boot)
        .child(scroll)
}

/// First laid-out frame: focus the entry row, else the shared resolved focus.
fn boot(s: &mut State, rect: [f32; 4], tx: &mut Tx) {
    // A layout report can arrive after this route was left; a stale boot must not move the next
    // screen's focus.
    if s.screen != Screen::Settings || s.settings.focus_resolved {
        return;
    }
    s.settings.focus_resolved = true;
    match s.settings.entry_focus.take() {
        Some(key) => crate::focus::focus_key(s, tx, key),
        None => crate::focus::on_screen_changed(s, tx),
    }
    crate::focus::refresh_on_layout(s, rect, tx);
}

fn device_section(s: &State, grant: DeviceGrant, width: f32) -> El {
    let rows = match &s.domain.device.data {
        Loadable::NotLoaded | Loadable::Loading => DeviceSetting::ALL
            .into_iter()
            .map(|setting| {
                ListRow::new(
                    format!("settings/device/{}/loading", setting.id()),
                    setting.title(),
                    width,
                )
                .description(setting.description())
                .loading()
            })
            .collect(),
        Loadable::Failed(message) => vec![
            ListRow::new(DEVICE_RETRY_KEY, message.clone(), width)
                .description("Check that Wolf is running, then try again.")
                .action_label("Try again")
                .trailing(Trailing::Action("Try again".to_string()))
                .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                    crate::domain::device::load_device(s, grant);
                    tx.instant();
                }),
        ],
        Loadable::Ready(Device::NotStreaming) => vec![ui::list::notice_row(
            "settings/device/unavailable",
            NOT_STREAMING,
            Tone::Muted,
            width,
        )],
        Loadable::Ready(Device::Streaming(state)) => DeviceSetting::ALL
            .into_iter()
            .map(|setting| device_row(state, setting, width))
            .collect(),
    };
    ui::list::section("settings/device", "This device", rows, width)
}

/// A device row. Its second line is the help text, or, once a saved value differs from what
/// this session started with, when the change takes effect: the one place that fact matters,
/// shown only while it is true.
fn device_row(state: &DeviceState, setting: DeviceSetting, width: f32) -> El {
    let value = match setting {
        DeviceSetting::Controller => state.saved.controller.label().to_string(),
        DeviceSetting::Mouse => state.saved.mouse.label(),
        DeviceSetting::Scroll => state.saved.scroll.label(),
    };
    let trailing = if state.saving == Some(setting) {
        Trailing::Busy(value)
    } else {
        Trailing::Choice(value)
    };
    let row = ListRow::new(device_key(setting), setting.title(), width)
        .action_label(format!("Change {}", setting.title().to_lowercase()))
        .confirm(Confirm::Verb("Change"))
        .trailing(trailing);
    let row = if state.applies_next_session(setting) {
        row.note(NEXT_SESSION_NOTE, Tone::Normal)
    } else {
        row.description(setting.description())
    };
    row.on_press_tx(move |s: &mut State, tx: &mut Tx| open_picker(s, tx, setting))
}

/// Open the picker for `setting`, unless a save for this device is still in flight.
fn open_picker(s: &mut State, tx: &mut Tx, setting: DeviceSetting) {
    let Some(state) = s.domain.device.streaming() else {
        return;
    };
    if state.saving.is_some() {
        return;
    }
    crate::dialogs::open(s, tx, Dialog::DeviceSetting { setting });
}

fn sound_section(s: &State, grant: SoundsGrant, width: f32) -> El {
    let on = s.preferences.values.ui_sounds;
    let row = ListRow::new(SOUNDS_KEY, "Interface sounds", width)
        .description("Short sounds when you move, select and go back")
        .action_label(if on {
            "Turn off interface sounds"
        } else {
            "Turn on interface sounds"
        })
        .confirm(Confirm::Verb(if on { "Turn off" } else { "Turn on" }))
        .trailing(Trailing::Toggle(on))
        .on_press_tx(move |s: &mut State, _tx: &mut Tx| {
            let on = !s.preferences.values.ui_sounds;
            crate::preferences::set_ui_sounds(s, grant, on);
            if on {
                // The press that turned sounds on had none; confirm with one.
                crate::audio::play(s, crate::audio::Sound::Select);
            }
        });
    ui::list::section("settings/sound", "Sound", vec![row], width)
}

fn pairing_section(s: &State, grant: PairingGrant, width: f32) -> El {
    let refresh = move |s: &mut State, tx: &mut Tx| {
        crate::domain::pairing::load_requests(s, grant);
        tx.instant();
    };
    let rows = match &s.domain.pairing.requests.data {
        Loadable::NotLoaded | Loadable::Loading => {
            vec![
                ListRow::new("settings/pairing/loading", "Devices waiting to pair", width)
                    .loading(),
            ]
        }
        Loadable::Failed(message) => vec![
            ListRow::new(PAIRING_REFRESH_KEY, "Devices waiting to pair", width)
                .note(message.clone(), Tone::Error)
                .action_label("Try again")
                .trailing(Trailing::Action("Try again".to_string()))
                .on_press_tx(refresh),
        ],
        Loadable::Ready(requests) if requests.is_empty() => vec![
            ListRow::new(PAIRING_REFRESH_KEY, "No devices waiting", width)
                .description("In Moonlight on the new device, pick this server to get a PIN.")
                .action_label("Check again")
                .trailing(Trailing::Action("Check again".to_string()))
                .on_press_tx(refresh),
        ],
        Loadable::Ready(requests) => requests
            .iter()
            .map(|request| pair_row(s, request, width))
            .collect(),
    };
    ui::list::section("settings/pairing", "Pair a device", rows, width)
}

fn pair_row(s: &State, request: &PairRequest, width: f32) -> El {
    let submitting = s.domain.pairing.submitting.as_deref() == Some(request.secret.as_str());
    let trailing = if submitting {
        Trailing::Busy("Pairing…".to_string())
    } else {
        Trailing::Action("Enter PIN".to_string())
    };
    let opened = request.clone();
    ListRow::new(pair_key(request), request.client_ip.clone(), width)
        .action_label(format!("Enter PIN for {}", request.client_ip))
        .confirm(Confirm::Verb("Enter PIN"))
        .trailing(trailing)
        .on_press_tx(move |s: &mut State, tx: &mut Tx| {
            if s.domain.pairing.is_submitting() {
                return;
            }
            let request = opened.clone();
            crate::dialogs::open(s, tx, Dialog::pair_device(request));
        })
}

// --- Scenes ---

/// The page with fixtures (every capability granted) and nothing in flight, as entering it
/// shows it. Focus is set by the caller ([`scene_focus`]).
pub fn scene_page(s: &mut State) {
    crate::fixtures::fill(s);
    s.screen = Screen::Settings;
    s.domain.pulls = crate::domain::ImagePullsState::default();
    s.settings.focus_handled();
    s.shell.focus_pending = false;
}

/// Seed `key` as the focused control in a headless scene.
pub fn scene_focus(s: &mut State, key: impl Into<String>) {
    let key = key.into();
    s.focus.seed(key.clone());
    rune::scene_focus(key, true);
}

/// `--scene settings`: what entering from the cog shows with every capability granted.
pub fn scene_settings(s: &mut State) {
    scene_page(s);
    if let Some(key) = entry_key(s) {
        scene_focus(s, key);
    }
}

/// `--scene settings-off`: the default config. The profiles header has no cog at all.
pub fn scene_off(s: &mut State) {
    crate::fixtures::fill(s);
    s.domain.permissions = crate::permissions::Permissions::none();
    s.screen = Screen::Profiles;
    scene_focus(s, "profiles/card/alice");
}

/// `--scene settings-pairing-only`: `WOLF_UI_SETTINGS=pairing`. One section, nothing else.
pub fn scene_pairing_only(s: &mut State) {
    scene_page(s);
    s.domain.permissions =
        crate::permissions::Permissions::only(&[crate::permissions::Capability::Pairing]);
    if let Some(key) = entry_key(s) {
        scene_focus(s, key);
    }
}

/// `--scene settings-pairing-empty`: pairing allowed, nobody waiting.
pub fn scene_pairing_empty(s: &mut State) {
    scene_page(s);
    s.domain.pairing.requests.data.set_ready(Vec::new());
    scene_focus(s, PAIRING_REFRESH_KEY);
}

/// `--scene settings-pair-dialog`: the PIN pad for the waiting device, two digits typed.
pub fn scene_pair_dialog(s: &mut State) {
    open_pair_dialog(s, &[4, 7]);
    let key = format!("{}-{}", crate::dialogs::pin_prefix(), 1);
    rune::scene_focus(key, true);
}

/// `--scene settings-pair-dialog-busy`: all four digits sent; Wolf is checking them.
pub fn scene_pair_dialog_busy(s: &mut State) {
    open_pair_dialog(s, &[4, 7, 1, 9]);
    let request = crate::fixtures::pair_requests().remove(0);
    s.domain.pairing.submitting = Some(request.secret);
    // Pair keeps focus while Wolf answers, as it does after the press.
    s.dialogs.focus_pending = Some("dialog-pin-submit".to_string());
    rune::scene_focus("dialog-pin-submit", true);
}

fn open_pair_dialog(s: &mut State, digits: &[i64]) {
    scene_page(s);
    let request = crate::fixtures::pair_requests().remove(0);
    scene_focus(s, pair_key(&request));
    let pin = digits.to_vec();
    crate::dialogs::open(s, &mut Tx::default(), Dialog::PairDevice { request, pin });
}

/// `--scene settings-loading`: every lookup in flight; the sounds row is the entry focus.
pub fn scene_loading(s: &mut State) {
    scene_page(s);
    s.domain.device.data.set_loading();
    s.domain.pairing.requests.data.set_loading();
    s.domain.wolf_ui_image.data.set_loading();
    if let Some(key) = entry_key(s) {
        scene_focus(s, key);
    }
}

/// `--scene settings-device-error`: this device's settings failed to load; Retry is focused.
pub fn scene_device_error(s: &mut State) {
    scene_page(s);
    s.domain
        .device
        .data
        .set_failed(crate::domain::device::LOAD_ERROR);
    scene_focus(s, DEVICE_RETRY_KEY);
}

/// `--scene settings-not-streaming`: no Moonlight session (a dev run): the device rows explain.
pub fn scene_not_streaming(s: &mut State) {
    scene_page(s);
    s.domain.device.data.set_ready(Device::NotStreaming);
    s.preferences.values.ui_sounds = false;
    if let Some(key) = entry_key(s) {
        scene_focus(s, key);
    }
}

/// `--scene settings-picker`: the Controller type picker over the page.
pub fn scene_picker(s: &mut State) {
    scene_page(s);
    scene_focus(s, device_key(DeviceSetting::Controller));
    crate::dialogs::open(
        s,
        &mut Tx::default(),
        Dialog::DeviceSetting {
            setting: DeviceSetting::Controller,
        },
    );
    let key = crate::dialogs::device_setting::first_focus_key(s, DeviceSetting::Controller);
    rune::scene_focus(key, true);
}

/// `--scene settings-changed`: Controller type saved as PlayStation (applies next connect) and a
/// Mouse speed save in flight.
pub fn scene_changed(s: &mut State) {
    use crate::domain::device::{ControllerSetting, ControllerType, Speed, SpeedPreset};
    scene_page(s);
    if let Some(Device::Streaming(state)) = s.domain.device.data.ready_mut() {
        state.saved.controller = ControllerSetting::Uniform(ControllerType::PlayStation);
        state.saved.mouse = Speed::Preset(SpeedPreset::Faster);
        state.saving = Some(DeviceSetting::Mouse);
    }
    scene_focus(s, device_key(DeviceSetting::Mouse));
}

#[cfg(test)]
mod tests {
    use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};

    use super::*;
    use crate::domain::device::{
        ControllerSetting, ControllerType, DeviceChoice, Speed, SpeedPreset,
    };
    use crate::focus::NavDirection;
    use crate::screens::image_updates::UPDATE_KEY;

    fn profiles_state() -> State {
        let mut s = State::default();
        crate::fixtures::fill(&mut s);
        s.domain.pulls = crate::domain::ImagePullsState::default();
        s
    }

    /// The real app wiring (key capture → input → focus), sized like a 1080p TV.
    fn app_runtime(size: (f32, f32), init: fn() -> State) -> Runtime<State> {
        let app = App::new(AppSpec::new("settings-test", size, init, crate::root_view))
            .on_key_capture(crate::input::on_key_capture)
            .on_key_up_capture(crate::input::on_key_up_capture);
        let mut rt = app.headless_runtime(size, Env::new(true, 1.0));
        settle(&mut rt);
        rt
    }

    /// Long enough for the 200 ms state springs and the 220 ms scroll glide to land.
    fn settle(rt: &mut Runtime<State>) {
        for _ in 0..30 {
            rt.frame(0.016);
        }
    }

    fn press(rt: &mut Runtime<State>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(rt);
    }

    fn focused(rt: &Runtime<State>) -> Option<String> {
        rt.elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key)
    }

    fn element(rt: &Runtime<State>, key: &str) -> Option<rune::ElementInfo> {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
    }

    fn open_settings(rt: &mut Runtime<State>) {
        rt.update(|s, tx| crate::screens::navigate(s, tx, Screen::Settings));
        settle(rt);
        assert_eq!(rt.state.screen, Screen::Settings);
    }

    fn controller() -> String {
        device_key(DeviceSetting::Controller)
    }

    fn fixture_pair_key() -> String {
        pair_key(&crate::fixtures::pair_requests()[0])
    }

    #[test]
    fn entering_from_the_cog_focuses_controller_type() {
        let mut rt = app_runtime((1920.0, 1080.0), profiles_state);
        rt.update(|s, tx| crate::focus::focus_key(s, tx, "shell/settings"));
        settle(&mut rt);
        press(&mut rt, Key::Enter);
        assert_eq!(rt.state.screen, Screen::Settings, "the cog opens settings");
        assert_eq!(focused(&rt), Some(controller()));

        // Every visit re-runs the entry focus, even after focus was spent further down.
        rt.update(|s, tx| crate::focus::focus_key(s, tx, SOUNDS_KEY));
        settle(&mut rt);
        press(&mut rt, Key::Escape);
        assert_eq!(rt.state.screen, Screen::Profiles);
        assert_eq!(
            focused(&rt).as_deref(),
            Some("shell/settings"),
            "Back returns focus to the cog"
        );
        press(&mut rt, Key::Enter);
        assert_eq!(focused(&rt), Some(controller()));
    }

    #[test]
    fn entering_without_device_settings_focuses_interface_sounds() {
        let mut rt = app_runtime((1920.0, 1080.0), || {
            let mut s = profiles_state();
            s.domain.session_id = Err("WOLF_SESSION_ID is not set.".into());
            s.domain.device = Default::default();
            s
        });
        open_settings(&mut rt);
        assert_eq!(
            rt.state.domain.device.data,
            Loadable::Ready(Device::NotStreaming),
            "no session id: the page knows at once, no request"
        );
        assert_eq!(focused(&rt).as_deref(), Some(SOUNDS_KEY));
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some(NOT_STREAMING)),
            "the device section says why it is empty"
        );
    }

    #[test]
    fn dpad_walks_one_column_without_traps_or_wrapping() {
        let mut rt = app_runtime((1920.0, 1080.0), profiles_state);
        open_settings(&mut rt);
        let order = [
            controller(),
            device_key(DeviceSetting::Mouse),
            device_key(DeviceSetting::Scroll),
            SOUNDS_KEY.to_string(),
            fixture_pair_key(),
            UPDATE_KEY.to_string(),
        ];
        assert_eq!(focused(&rt).as_deref(), Some(order[0].as_str()));
        for next in &order[1..] {
            press(&mut rt, Key::Down);
            assert_eq!(focused(&rt).as_deref(), Some(next.as_str()), "Down");
        }
        press(&mut rt, Key::Down);
        assert_eq!(
            focused(&rt).as_deref(),
            Some(UPDATE_KEY),
            "Down on the last row stays put (no wrap)"
        );
        press(&mut rt, Key::Right);
        assert_eq!(
            focused(&rt).as_deref(),
            Some(UPDATE_KEY),
            "Right has no target in a single column"
        );
        for prev in order[..order.len() - 1].iter().rev() {
            press(&mut rt, Key::Up);
            assert_eq!(focused(&rt).as_deref(), Some(prev.as_str()), "Up");
        }
        press(&mut rt, Key::Up);
        assert_eq!(
            focused(&rt).as_deref(),
            Some("shell/back"),
            "Up from the first row reaches the header Back button"
        );
        press(&mut rt, Key::Down);
        assert_eq!(focused(&rt), Some(controller()), "and Down comes back");
        // Left has no row to go to; the shared engine's region fallback takes it to the header
        // Back button, as on every other screen. Never anywhere else, never a trap.
        press(&mut rt, Key::Left);
        assert_eq!(focused(&rt).as_deref(), Some("shell/back"));
    }

    #[test]
    fn back_leaves_settings_in_one_step_from_any_row() {
        for key in [controller(), SOUNDS_KEY.to_string(), UPDATE_KEY.to_string()] {
            let mut rt = app_runtime((1280.0, 720.0), profiles_state);
            open_settings(&mut rt);
            let target = key.clone();
            rt.update(move |s, tx| crate::focus::focus_key(s, tx, target.clone()));
            settle(&mut rt);
            press(&mut rt, Key::Escape);
            assert_eq!(rt.state.screen, Screen::Profiles, "Back from {key}");
        }
    }

    #[test]
    fn a_device_row_opens_its_picker_and_back_closes_only_the_picker() {
        let mut rt = app_runtime((1920.0, 1080.0), profiles_state);
        open_settings(&mut rt);
        press(&mut rt, Key::Enter);
        assert_eq!(
            rt.state.dialogs.open,
            Some(Dialog::DeviceSetting {
                setting: DeviceSetting::Controller
            })
        );
        assert_eq!(
            focused(&rt).as_deref(),
            Some("dialog/device/controller/automatic"),
            "the picker opens on the current value"
        );
        let current = element(&rt, "dialog/device/controller/automatic").unwrap();
        assert_eq!(current.label.as_deref(), Some("Automatic"));

        press(&mut rt, Key::Down);
        assert_eq!(
            focused(&rt).as_deref(),
            Some("dialog/device/controller/xbox")
        );
        press(&mut rt, Key::Escape);
        assert!(rt.state.dialogs.open.is_none(), "Back closes the picker");
        assert_eq!(rt.state.screen, Screen::Settings, "and only the picker");
        assert_eq!(
            focused(&rt),
            Some(controller()),
            "focus returns to the row that opened it"
        );
        assert_eq!(
            rt.state.domain.device.streaming().unwrap().saved.controller,
            ControllerSetting::Uniform(ControllerType::Automatic),
            "cancelling saves nothing"
        );
    }

    #[test]
    fn picking_a_value_saves_it_and_a_failed_save_puts_it_back() {
        let spec = AppSpec::new(
            "settings-save",
            (1920.0, 1080.0),
            || {
                let mut s = profiles_state();
                s.screen = Screen::Settings;
                s
            },
            crate::root_view,
        );
        let app = App::new(spec).on_key_capture(crate::input::on_key_capture);
        let handle = app.handle();
        // A real API with no Wolf behind it: the save request fails like an unreachable Wolf.
        let mut rt = app
            .on_ready(move |_| {
                let api = crate::api::Api::start(handle.clone());
                handle.update(move |s, _| s.api = Some(api));
            })
            .headless_runtime_with_on_ready((1920.0, 1080.0), Env::new(true, 1.0));
        settle(&mut rt);
        rt.update(|s, tx| crate::focus::focus_key(s, tx, device_key(DeviceSetting::Controller)));
        settle(&mut rt);

        press(&mut rt, Key::Enter);
        rt.update(|s, tx| {
            crate::focus::focus_key(s, tx, "dialog/device/controller/playstation");
        });
        settle(&mut rt);
        assert_eq!(
            focused(&rt).as_deref(),
            Some("dialog/device/controller/playstation")
        );
        press(&mut rt, Key::Enter);
        assert!(rt.state.dialogs.open.is_none(), "picking closes the picker");
        assert_eq!(
            focused(&rt),
            Some(controller()),
            "focus is back on the row that opened the picker"
        );

        // No Wolf: the request fails, the old value comes back with a toast.
        wait_for_save(&mut rt);
        let state = rt.state.domain.device.streaming().unwrap();
        assert_eq!(
            state.saved.controller,
            ControllerSetting::Uniform(ControllerType::Automatic),
            "a failed save restores the old value"
        );
        assert!(
            rt.state
                .toasts
                .messages()
                .iter()
                .any(|toast| toast.title == "Couldn't save controller type. Try again."),
            "and says so"
        );

        // The optimistic half, checked synchronously (the reply cannot land mid-update).
        rt.update(|s, tx| {
            let grant = s.domain.permissions.device.unwrap();
            crate::domain::device::save_device_choice(
                s,
                grant,
                DeviceChoice::Mouse(SpeedPreset::Faster),
            );
            let state = s.domain.device.streaming().unwrap();
            assert_eq!(
                state.saved.mouse,
                Speed::Preset(SpeedPreset::Faster),
                "the row shows the new value at once"
            );
            assert_eq!(state.saving, Some(DeviceSetting::Mouse));
            open_picker(s, tx, DeviceSetting::Scroll);
            assert!(
                s.dialogs.open.is_none(),
                "no picker opens while a save for this device is in flight"
            );
        });
        wait_for_save(&mut rt);
        assert_eq!(
            rt.state.domain.device.streaming().unwrap().saved.mouse,
            Speed::Preset(SpeedPreset::Default)
        );
    }

    fn wait_for_save(rt: &mut Runtime<State>) {
        for _ in 0..600 {
            rt.frame(0.016);
            if rt.state.domain.device.streaming().unwrap().saving.is_none() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the save never finished");
    }

    #[test]
    fn a_saved_value_this_session_is_not_using_says_when_it_applies() {
        let mut s = State::default();
        scene_changed(&mut s);
        let mut rt = Runtime::new(s, crate::root_view, (1920.0, 1080.0), Env::new(true, 1.0));
        settle(&mut rt);
        let notes = rt
            .elements()
            .iter()
            .filter(|e| e.text.as_deref() == Some(NEXT_SESSION_NOTE))
            .count();
        assert_eq!(
            notes, 2,
            "controller and mouse differ from this session; scroll does not"
        );
        let texts: Vec<_> = rt.elements().into_iter().filter_map(|e| e.text).collect();
        assert!(
            !texts.iter().any(|t| t.contains("Saved in Wolf")),
            "the page says it once, on the rows it applies to: {texts:?}"
        );
        assert!(
            !texts
                .iter()
                .any(|t| t == DeviceSetting::Controller.description()),
            "the note takes the help line's place, so the row doesn't grow"
        );
        assert!(
            texts
                .iter()
                .any(|t| t == DeviceSetting::Scroll.description())
        );
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some("PlayStation")),
            "the row shows the saved value"
        );
    }

    #[test]
    fn interface_sounds_toggle_flips_in_place() {
        let mut rt = app_runtime((1920.0, 1080.0), profiles_state);
        open_settings(&mut rt);
        rt.update(|s, tx| crate::focus::focus_key(s, tx, SOUNDS_KEY));
        settle(&mut rt);
        assert!(rt.state.preferences.values.ui_sounds);
        let row = element(&rt, SOUNDS_KEY).unwrap();
        assert_eq!(row.role, "switch");
        assert_eq!(row.label.as_deref(), Some("Turn off interface sounds"));

        press(&mut rt, Key::Enter);
        assert!(!rt.state.preferences.values.ui_sounds, "A turns it off");
        assert_eq!(focused(&rt).as_deref(), Some(SOUNDS_KEY), "focus stays");
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some("Off")),
            "the state is spelled out, not only coloured"
        );

        rt.click(SOUNDS_KEY);
        settle(&mut rt);
        assert!(
            rt.state.preferences.values.ui_sounds,
            "a tap turns it back on"
        );
    }

    #[test]
    fn loading_rows_are_placeholders_and_a_late_load_keeps_focus() {
        let mut rt = app_runtime((1920.0, 1080.0), || {
            let mut s = profiles_state();
            s.domain.device.data.set_loading();
            s.domain.wolf_ui_image.data.set_loading();
            s
        });
        open_settings(&mut rt);
        assert_eq!(
            focused(&rt).as_deref(),
            Some(SOUNDS_KEY),
            "while the device loads, the first row that can act is focused"
        );
        assert!(element(&rt, &controller()).is_none());
        let loading = element(&rt, "settings/device/controller/loading").unwrap();
        assert!(!loading.focusable, "placeholders never take focus");
        let before = element(&rt, SOUNDS_KEY).unwrap().rect;

        rt.update(|s, _| {
            s.domain
                .device
                .data
                .set_ready(Device::Streaming(crate::fixtures::device()));
        });
        settle(&mut rt);
        assert_eq!(
            focused(&rt).as_deref(),
            Some(SOUNDS_KEY),
            "a late load never steals focus"
        );
        let after = element(&rt, SOUNDS_KEY).unwrap().rect;
        assert_eq!(
            before[1], after[1],
            "placeholders hold the rows' height, so nothing below moves"
        );
    }

    #[test]
    fn device_error_offers_retry_in_the_focus_order() {
        let mut rt = app_runtime((1920.0, 1080.0), || {
            let mut s = profiles_state();
            s.domain
                .device
                .data
                .set_failed(crate::domain::device::LOAD_ERROR);
            s
        });
        open_settings(&mut rt);
        rt.update(|s, tx| crate::focus::focus_key(s, tx, SOUNDS_KEY));
        settle(&mut rt);
        press(&mut rt, Key::Up);
        assert_eq!(focused(&rt).as_deref(), Some(DEVICE_RETRY_KEY));
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some(crate::domain::device::LOAD_ERROR))
        );
    }

    #[test]
    fn phone_sized_window_keeps_every_row_reachable_and_on_screen() {
        let mut rt = app_runtime((412.0, 915.0), profiles_state);
        open_settings(&mut rt);
        for _ in 0..5 {
            press(&mut rt, Key::Down);
        }
        assert_eq!(focused(&rt).as_deref(), Some(UPDATE_KEY));
        let row = element(&rt, UPDATE_KEY).unwrap();
        assert!(
            row.rect[0] >= 0.0 && row.rect[0] + row.rect[2] <= 412.0,
            "{row:?}"
        );
        assert!(
            row.rect[1] + row.rect[3] <= 915.0 - 56.0,
            "the focused row scrolls above the footer: {:?}",
            row.rect
        );
    }

    #[test]
    fn rows_keep_their_1080p_share_of_a_4k_tv() {
        // The global UI scale draws the 1080p layout at 2x: the same rects in design points.
        let row_at = |size| {
            let mut rt = app_runtime(size, profiles_state);
            open_settings(&mut rt);
            (element(&rt, &controller()).unwrap().rect, rt.zoom())
        };
        let (hd, hd_zoom) = row_at((1920.0, 1080.0));
        let (uhd, uhd_zoom) = row_at((3840.0, 2160.0));
        assert_eq!((hd_zoom, uhd_zoom), (1.0, 2.0));
        assert_eq!(hd, uhd);
        assert!(uhd[3] >= 88.0 && uhd[2] <= 1040.0, "{uhd:?}");
    }

    #[test]
    fn move_focus_matches_the_key_path() {
        // The gamepad path goes through `focus::move_focus` directly; same order as the keys.
        let mut rt = app_runtime((1920.0, 1080.0), profiles_state);
        open_settings(&mut rt);
        rt.update(|s, tx| assert!(crate::focus::move_focus(s, tx, NavDirection::Down)));
        settle(&mut rt);
        assert_eq!(focused(&rt), Some(device_key(DeviceSetting::Mouse)));
    }

    // --- Permissions ---

    use crate::input::Action;
    use crate::permissions::{Capability, Permissions};

    const SECTIONS: [(Capability, &str); 4] = [
        (Capability::Device, "settings/device"),
        (Capability::Sounds, "settings/sound"),
        (Capability::Pairing, "settings/pairing"),
        (Capability::Update, "settings/updates"),
    ];

    fn with_permissions(permissions: Permissions) -> State {
        let mut s = profiles_state();
        s.domain.permissions = permissions;
        s
    }

    fn gamepad(rt: &mut Runtime<State>, action: Action) {
        rt.update(move |s, tx| {
            crate::input::dispatch(s, tx, action);
        });
        settle(rt);
    }

    #[test]
    fn by_default_there_is_no_cog_and_no_settings_page() {
        let mut rt = app_runtime((1920.0, 1080.0), || {
            let mut s = profiles_state();
            s.domain.permissions = Permissions::default();
            s
        });
        assert!(
            element(&rt, "shell/settings").is_none(),
            "no cog on the profiles header"
        );
        rt.update(|s, tx| crate::screens::navigate(s, tx, Screen::Settings));
        settle(&mut rt);
        assert_eq!(
            rt.state.screen,
            Screen::Profiles,
            "the page can't be reached any other way either"
        );
    }

    #[test]
    fn each_capability_alone_shows_only_its_own_section() {
        for (capability, section) in SECTIONS {
            let mut rt = app_runtime(
                (1920.0, 1080.0),
                match capability {
                    Capability::Device => {
                        || with_permissions(Permissions::only(&[Capability::Device]))
                    }
                    Capability::Sounds => {
                        || with_permissions(Permissions::only(&[Capability::Sounds]))
                    }
                    Capability::Pairing => {
                        || with_permissions(Permissions::only(&[Capability::Pairing]))
                    }
                    Capability::Update => {
                        || with_permissions(Permissions::only(&[Capability::Update]))
                    }
                },
            );
            assert!(
                element(&rt, "shell/settings").is_some(),
                "{section}: one capability is enough for the cog"
            );
            open_settings(&mut rt);
            for (_, other) in SECTIONS {
                assert_eq!(
                    element(&rt, other).is_some(),
                    other == section,
                    "with only {} granted, {other} is {}",
                    capability.name(),
                    if other == section { "shown" } else { "absent" }
                );
            }
            let focus = focused(&rt).unwrap_or_default();
            assert!(
                focus.starts_with(&format!("{section}/")),
                "{section}: entering focuses its first row, got {focus}"
            );
        }
    }

    #[test]
    fn hidden_capabilities_leave_no_trace_on_the_page() {
        let mut rt = app_runtime((1920.0, 1080.0), || {
            with_permissions(Permissions::only(&[Capability::Sounds]))
        });
        open_settings(&mut rt);
        let texts: Vec<_> = rt.elements().into_iter().filter_map(|e| e.text).collect();
        for hidden in [
            "This device",
            "Controller type",
            "Pair a device",
            "192.168.1.42",
            "Updates",
            "Wolf UI",
        ] {
            assert!(
                !texts.iter().any(|t| t == hidden),
                "{hidden} must not be drawn, greyed or otherwise: {texts:?}"
            );
        }
        let focusable: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| e.focusable)
            .filter_map(|e| e.key)
            .filter(|key| key.starts_with("settings/"))
            .collect();
        assert_eq!(focusable, vec![SOUNDS_KEY.to_string()]);
    }

    // --- Pairing ---

    fn pairing_runtime() -> Runtime<State> {
        let mut rt = app_runtime((1920.0, 1080.0), || {
            with_permissions(Permissions::only(&[Capability::Pairing]))
        });
        open_settings(&mut rt);
        assert_eq!(focused(&rt), Some(fixture_pair_key()));
        rt
    }

    /// Type 2-5-8-0 on the on-screen pad with the D-pad and A, from digit 1, then move to Pair.
    fn type_pin_with_the_dpad(rt: &mut Runtime<State>) {
        let digit = |n: i64| format!("dialog-pin-{n}");
        assert_eq!(focused(rt), Some(digit(1)), "the pad opens on 1");
        gamepad(rt, Action::Right);
        gamepad(rt, Action::Confirm);
        for n in [5, 8, 0] {
            gamepad(rt, Action::Down);
            assert_eq!(focused(rt), Some(digit(n)));
            gamepad(rt, Action::Confirm);
        }
        assert_eq!(rt.state.dialogs.pin(), vec![2, 5, 8, 0]);
        gamepad(rt, Action::Down);
        if focused(rt).as_deref() != Some("dialog-pin-submit") {
            gamepad(rt, Action::Right);
        }
        assert_eq!(focused(rt).as_deref(), Some("dialog-pin-submit"));
    }

    fn open_pin_pad(rt: &mut Runtime<State>) -> crate::domain::pairing::PairRequest {
        gamepad(rt, Action::Confirm);
        let request = crate::fixtures::pair_requests().remove(0);
        assert_eq!(
            rt.state.dialogs.open,
            Some(Dialog::pair_device(request.clone()))
        );
        request
    }

    #[test]
    fn pairing_cancel_sends_nothing_and_returns_to_the_request() {
        let mut rt = pairing_runtime();
        open_pin_pad(&mut rt);
        gamepad(&mut rt, Action::Confirm);
        assert_eq!(rt.state.dialogs.pin(), vec![1]);
        gamepad(&mut rt, Action::Back);
        assert!(rt.state.dialogs.open.is_none(), "B closes the pad");
        assert_eq!(rt.state.screen, Screen::Settings, "and only the pad");
        assert_eq!(focused(&rt), Some(fixture_pair_key()));
        assert!(!rt.state.domain.pairing.is_submitting());
        assert!(rt.state.toasts.messages().is_empty(), "nothing to report");
    }

    #[test]
    fn pair_waits_for_four_digits_and_ignores_a_fifth() {
        let mut rt = pairing_runtime();
        open_pin_pad(&mut rt);
        for _ in 0..3 {
            gamepad(&mut rt, Action::Confirm);
        }
        assert!(
            !element(&rt, "dialog-pin-submit").unwrap().focusable,
            "Pair is disabled until the whole PIN is in"
        );
        gamepad(&mut rt, Action::Confirm);
        gamepad(&mut rt, Action::Confirm);
        assert_eq!(
            rt.state.dialogs.pin(),
            vec![1, 1, 1, 1],
            "Moonlight PINs are 4"
        );
        assert!(element(&rt, "dialog-pin-submit").unwrap().focusable);
        assert!(
            rt.elements()
                .iter()
                .filter(|e| e.text.as_deref() == Some("1"))
                .count()
                >= 5,
            "the digits are shown, not masked (four slots plus the key)"
        );
    }

    #[test]
    fn a_confirmed_pairing_closes_the_pad_and_says_the_device_can_stream() {
        let mut rt = pairing_runtime();
        let request = open_pin_pad(&mut rt);
        type_pin_with_the_dpad(&mut rt);
        // No API in this runtime, so Pair can't reach Wolf: stand in for the request it sends.
        let secret = request.secret.clone();
        rt.update(move |s, _| s.domain.pairing.submitting = Some(secret.clone()));
        settle(&mut rt);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some("Pairing…")),
            "the button says what is happening"
        );
        gamepad(&mut rt, Action::Back);
        assert!(
            rt.state.dialogs.open.is_some(),
            "B can't drop the result while Wolf is answering"
        );
        gamepad(&mut rt, Action::Confirm);
        assert_eq!(
            rt.state.dialogs.pin(),
            vec![2, 5, 8, 0],
            "presses change nothing"
        );

        rt.update(move |s, tx| {
            let outcome = crate::domain::pairing::finish(
                s,
                request,
                crate::domain::pairing::PairOutcome::Paired,
            );
            crate::api::commit(s, tx, crate::api::Update::Done(outcome));
        });
        settle(&mut rt);
        assert!(rt.state.dialogs.open.is_none());
        assert_eq!(focused(&rt), Some(fixture_pair_key()));
        let toast = &rt.state.toasts.messages()[0];
        assert_eq!(toast.kind, crate::ui::toast::ToastKind::Success);
        assert_eq!(toast.title, "Device paired");
        assert_eq!(
            toast.description.as_deref(),
            Some("192.168.1.42 can start streaming now.")
        );
    }

    #[test]
    fn a_wrong_pin_or_an_expired_request_is_reported_as_a_failure() {
        use crate::domain::pairing::PairOutcome;
        for (outcome, title) in [
            (PairOutcome::NotConfirmed, "Pairing didn't finish"),
            (PairOutcome::Expired, "That request has expired"),
        ] {
            let mut rt = pairing_runtime();
            let request = open_pin_pad(&mut rt);
            type_pin_with_the_dpad(&mut rt);
            rt.update(move |s, tx| {
                let outcome = crate::domain::pairing::finish(s, request, outcome);
                crate::api::commit(s, tx, crate::api::Update::Done(outcome));
            });
            settle(&mut rt);
            assert!(rt.state.dialogs.open.is_none());
            let toast = &rt.state.toasts.messages()[0];
            assert_eq!(toast.kind, crate::ui::toast::ToastKind::Error);
            assert_eq!(toast.title, title);
        }
    }

    #[test]
    fn pairing_with_wolf_unreachable_goes_through_the_real_request_and_fails_cleanly() {
        let spec = AppSpec::new(
            "settings-pair",
            (1920.0, 1080.0),
            || {
                let mut s = with_permissions(Permissions::only(&[Capability::Pairing]));
                s.screen = Screen::Settings;
                s
            },
            crate::root_view,
        );
        let app = App::new(spec).on_key_capture(crate::input::on_key_capture);
        let handle = app.handle();
        // A real API with no Wolf behind it.
        let mut rt = app
            .on_ready(move |_| {
                let api = crate::api::Api::start(handle.clone());
                handle.update(move |s, _| s.api = Some(api));
            })
            .headless_runtime_with_on_ready((1920.0, 1080.0), Env::new(true, 1.0));
        settle(&mut rt);
        rt.update(|s, tx| crate::focus::focus_key(s, tx, fixture_pair_key()));
        settle(&mut rt);
        open_pin_pad(&mut rt);
        type_pin_with_the_dpad(&mut rt);
        gamepad(&mut rt, Action::Confirm);
        assert!(
            rt.state.dialogs.open.is_some() && rt.state.domain.pairing.is_submitting()
                || !rt.state.toasts.messages().is_empty(),
            "Pair sent the PIN"
        );
        for _ in 0..600 {
            rt.frame(0.016);
            if !rt.state.domain.pairing.is_submitting() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        settle(&mut rt);
        assert!(rt.state.dialogs.open.is_none(), "the pad closes");
        let toast = &rt.state.toasts.messages()[0];
        assert_eq!(toast.title, "Couldn't reach Wolf");
        assert_eq!(
            toast.description.as_deref(),
            Some("Nothing was paired. Try again.")
        );
    }
}
