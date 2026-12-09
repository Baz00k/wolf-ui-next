//! Settings: one scrolling column of sections, built for a controller at TV distance first.
//! OWNER: settings agent. Design and rationale: `docs/settings-design.md`.
//!
//! * **This device**: what this stream is (resolution, refresh, audio, address) and the three
//!   Wolf client settings a player can change from the couch: controller type, mouse speed and
//!   scroll speed. Each opens a picker ([`crate::dialogs::Dialog::DeviceSetting`]).
//! * **Sound**: interface sounds on/off ([`crate::preferences`]).
//! * **Wolf UI**: update the launcher image ([`crate::screens::image_updates`]).
//!
//! Focus is the shared geometric system over one column: Up/Down walk the rows, Up from the
//! first row reaches the header Back button, Left/Right do nothing, Back leaves for Profiles.
//! Entering focuses the first row that can act (Controller type, or Interface sounds while this
//! device's settings are unavailable), every visit.

use rune::{Cx, El, ScrollSpec, Tx, col};

use crate::dialogs::Dialog;
use crate::domain::Loadable;
use crate::domain::device::{Device, DeviceSetting, DeviceState};
use crate::state::{Screen, State};
use crate::theme::{bp, palette, space};
use crate::ui;
use crate::ui::list::{ListRow, Tone, Trailing};

/// The scroll viewport (shared scroll-into-view margin is registered on it).
pub const SCROLL_KEY: &str = "settings/scroll";
/// Interface sounds toggle.
pub const SOUNDS_KEY: &str = "settings/sound/ui-sounds";
/// Retry after this device's settings failed to load.
pub const DEVICE_RETRY_KEY: &str = "settings/device/retry";

const SAVED_NOTE: &str = "Saved in Wolf for this device. Changes apply the next time you connect.";
const NEXT_SESSION_NOTE: &str = "Applies the next time you connect";
const NOT_STREAMING: &str = "Device settings are available while streaming from Moonlight.";

/// Focus key of a device setting row.
pub fn device_key(setting: DeviceSetting) -> String {
    format!("settings/device/{}", setting.id())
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
    /// Ask for `key` to take focus once this screen has a laid-out frame.
    pub fn focus_on_entry(&mut self, key: impl Into<String>) {
        self.entry_focus = Some(key.into());
        self.focus_resolved = false;
    }

    /// Scenes resolve focus themselves (`focus.seed` + `rune::scene_focus`).
    pub fn focus_handled(&mut self) {
        self.entry_focus = None;
        self.focus_resolved = true;
    }
}

/// The row entering settings focuses: the first one that can act right now.
pub fn entry_key(s: &State) -> String {
    if s.domain.device.streaming().is_some() {
        device_key(DeviceSetting::Controller)
    } else {
        SOUNDS_KEY.to_string()
    }
}

/// Entering settings (from `screens::navigate`): refresh both data sources (a refresh keeps rows
/// that are already on screen) and focus the entry row once the page has laid out.
pub fn on_enter(s: &mut State, _tx: &mut Tx) {
    crate::focus::set_scroll_margin(s, SCROLL_KEY, space::S4);
    crate::domain::device::load_device(s);
    crate::domain::load_wolf_ui_image(s);
    let key = entry_key(s);
    s.settings.focus_on_entry(key);
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let c = palette();
    let width = cx.window_size().0;
    let pad = bp::at(width, 24.0, 48.0, 48.0, 48.0);

    let mut list = col()
        .key("settings/list")
        .w_full()
        .gap(bp::at(width, 32.0, 40.0, 40.0, 40.0))
        .child(device_section(s, width))
        .child(sound_section(s, width))
        .child(crate::screens::image_updates::section(s, width));
    if let Some(max) = ui::list::column_max_width(width) {
        list = list.max_w(max);
    }

    let scroll = col()
        .key(SCROLL_KEY)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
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

fn device_section(s: &State, width: f32) -> El {
    let (notes, rows) = match &s.domain.device.state {
        // Same line count as the loaded section, so a late load never shifts the rows below.
        Loadable::NotLoaded | Loadable::Loading => (
            vec![
                ("Checking this device…".to_string(), Tone::Muted),
                (SAVED_NOTE.to_string(), Tone::Muted),
            ],
            DeviceSetting::ALL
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
        ),
        Loadable::Failed(message) => (
            Vec::new(),
            vec![
                ListRow::new(DEVICE_RETRY_KEY, message.clone(), width)
                    .description("Check that Wolf is running, then try again.")
                    .action_label("Retry")
                    .trailing(Trailing::Status("Try again".to_string(), Tone::Normal))
                    .on_press_tx(|s: &mut State, tx: &mut Tx| {
                        crate::domain::device::load_device(s);
                        tx.instant();
                    }),
            ],
        ),
        Loadable::Ready(Device::NotStreaming) => (
            Vec::new(),
            vec![ui::list::notice_row(
                "settings/device/unavailable",
                NOT_STREAMING,
                Tone::Muted,
                width,
            )],
        ),
        Loadable::Ready(Device::Streaming(state)) => {
            let mut notes = Vec::with_capacity(2);
            let summary = state.stream.line();
            if !summary.is_empty() {
                notes.push((summary, Tone::Normal));
            }
            notes.push((SAVED_NOTE.to_string(), Tone::Muted));
            (
                notes,
                DeviceSetting::ALL
                    .into_iter()
                    .map(|setting| device_row(state, setting, width))
                    .collect(),
            )
        }
    };
    ui::list::section("settings/device", "This device", notes, rows, width)
}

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
    let mut row = ListRow::new(device_key(setting), setting.title(), width)
        .description(setting.description())
        .action_label(format!("Change {}", setting.title().to_lowercase()))
        .trailing(trailing);
    if state.applies_next_session(setting) {
        row = row.note(NEXT_SESSION_NOTE, Tone::Warning);
    }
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

fn sound_section(s: &State, width: f32) -> El {
    let on = s.preferences.values.ui_sounds;
    let row = ListRow::new(SOUNDS_KEY, "Interface sounds", width)
        .description("Short sounds when you move, select and go back")
        .action_label(if on {
            "Turn off interface sounds"
        } else {
            "Turn on interface sounds"
        })
        .trailing(Trailing::Toggle(on))
        .on_press_tx(|s: &mut State, _tx: &mut Tx| {
            let on = !s.preferences.values.ui_sounds;
            crate::preferences::set_ui_sounds(s, on);
            if on {
                // The press that turned sounds on had none; confirm with one.
                crate::audio::play(s, crate::audio::Sound::Select);
            }
        });
    ui::list::section("settings/sound", "Sound", Vec::new(), vec![row], width)
}

// --- Scenes ---

/// The page with fixtures and nothing in flight, as entering it shows it. Focus is set by the
/// caller ([`scene_focus`]).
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

/// `--scene settings`: what entering from the cog shows (Controller type focused).
pub fn scene_settings(s: &mut State) {
    scene_page(s);
    let key = entry_key(s);
    scene_focus(s, key);
}

/// `--scene settings-loading`: both lookups in flight; the sounds row is the entry focus.
pub fn scene_loading(s: &mut State) {
    scene_page(s);
    s.domain.device.state.set_loading();
    s.domain.wolf_ui_image.set_loading();
    let key = entry_key(s);
    scene_focus(s, key);
}

/// `--scene settings-device-error`: this device's settings failed to load; Retry is focused.
pub fn scene_device_error(s: &mut State) {
    scene_page(s);
    s.domain
        .device
        .state
        .set_failed(crate::domain::device::LOAD_ERROR);
    scene_focus(s, DEVICE_RETRY_KEY);
}

/// `--scene settings-not-streaming`: no Moonlight session (a dev run): the device rows explain.
pub fn scene_not_streaming(s: &mut State) {
    scene_page(s);
    s.domain.device.state.set_ready(Device::NotStreaming);
    s.preferences.values.ui_sounds = false;
    let key = entry_key(s);
    scene_focus(s, key);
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
    if let Some(Device::Streaming(state)) = s.domain.device.state.ready_mut() {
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
        let app = App::new(AppSpec::new(
            "settings-test",
            size,
            init,
            crate::screens::view,
        ))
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
            rt.state.domain.device.state,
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
            crate::screens::view,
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
            crate::domain::device::save_device_choice(s, DeviceChoice::Mouse(SpeedPreset::Faster));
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
        let mut rt = Runtime::new(
            s,
            crate::screens::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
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
            s.domain.device.state.set_loading();
            s.domain.wolf_ui_image.set_loading();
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
                .state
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
                .state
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
        for _ in 0..4 {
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
}
