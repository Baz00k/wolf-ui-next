//! Settings scenes (`settings*`): the page as the cog opens it, each capability on its own,
//! every load state, the pairing dialog, the device-setting picker and the Wolf UI update row.

use rune::Tx;

use crate::dev::fixtures;
use crate::dialogs::Dialog;
use crate::domain::PullOutcome;
use crate::domain::device::{Device, DeviceSetting};
use crate::screens::image_updates;
use crate::screens::settings::{
    DEVICE_RETRY_KEY, PAIRING_REFRESH_KEY, device_key, entry_key, pair_key,
};
use crate::state::{Screen, State};

/// The page with fixtures (every capability granted) and nothing in flight, as entering it
/// shows it. Focus is set by the caller ([`focus`]).
pub fn page(s: &mut State) {
    fixtures::fill(s);
    s.screen = Screen::Settings;
    s.domain.pulls = crate::domain::ImagePullsState::default();
}

/// Seed `key` as the focused control in a headless scene.
pub fn focus(s: &mut State, key: impl Into<String>) {
    let key = key.into();
    s.focus.seed(key.clone());
    rune::scene_focus(key, true);
}

/// `--scene settings`: what entering from the cog shows with every capability granted.
pub fn settings(s: &mut State) {
    page(s);
    if let Some(key) = entry_key(s) {
        focus(s, key);
    }
}

/// `--scene settings-off`: the default config. The profiles header has no cog at all.
pub fn off(s: &mut State) {
    fixtures::fill(s);
    s.domain.permissions = crate::permissions::Permissions::none();
    s.screen = Screen::Profiles;
    focus(s, "profiles/card/alice");
}

/// `--scene settings-pairing-only`: `WOLF_UI_SETTINGS=pairing`. One section, nothing else.
pub fn pairing_only(s: &mut State) {
    page(s);
    s.domain.permissions =
        crate::permissions::Permissions::only(&[crate::permissions::Capability::Pairing]);
    if let Some(key) = entry_key(s) {
        focus(s, key);
    }
}

/// `--scene settings-pairing-empty`: pairing allowed, nobody waiting.
pub fn pairing_empty(s: &mut State) {
    page(s);
    s.domain.pairing.requests.data.set_ready(Vec::new());
    focus(s, PAIRING_REFRESH_KEY);
}

/// `--scene settings-pair-dialog`: the PIN pad for the waiting device, two digits typed.
pub fn pair_dialog(s: &mut State) {
    open_pair_dialog(s, &[4, 7]);
    let key = crate::dialogs::pin::digit_key(1);
    rune::scene_focus(key, true);
}

/// `--scene settings-pair-dialog-busy`: all four digits sent; Wolf is checking them.
pub fn pair_dialog_busy(s: &mut State) {
    open_pair_dialog(s, &[4, 7, 1, 9]);
    let request = fixtures::pair_requests().remove(0);
    s.domain.pairing.submitting = Some(request.secret);
    // Pair keeps focus while Wolf answers, as it does after the press.
    s.focus.seed("dialog-pin-submit");
    rune::scene_focus("dialog-pin-submit", true);
}

fn open_pair_dialog(s: &mut State, digits: &[i64]) {
    page(s);
    let request = fixtures::pair_requests().remove(0);
    focus(s, pair_key(&request));
    let pin = digits.to_vec();
    crate::dialogs::open(s, &mut Tx::default(), Dialog::PairDevice { request, pin });
}

/// `--scene settings-loading`: every lookup in flight; the sounds row is the entry focus.
pub fn loading(s: &mut State) {
    page(s);
    s.domain.device.data.set_loading();
    s.domain.pairing.requests.data.set_loading();
    s.domain.wolf_ui_image.data.set_loading();
    if let Some(key) = entry_key(s) {
        focus(s, key);
    }
}

/// `--scene settings-device-error`: this device's settings failed to load; Retry is focused.
pub fn device_error(s: &mut State) {
    page(s);
    s.domain
        .device
        .data
        .set_failed(crate::domain::device::LOAD_ERROR);
    focus(s, DEVICE_RETRY_KEY);
}

/// `--scene settings-not-streaming`: no Moonlight session (a dev run): the device rows explain.
pub fn not_streaming(s: &mut State) {
    page(s);
    s.domain.device.data.set_ready(Device::NotStreaming);
    s.preferences.values.ui_sounds = false;
    if let Some(key) = entry_key(s) {
        focus(s, key);
    }
}

/// `--scene settings-picker`: the Controller type picker over the page.
pub fn picker(s: &mut State) {
    page(s);
    focus(s, device_key(DeviceSetting::Controller));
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
pub fn changed(s: &mut State) {
    use crate::domain::device::{ControllerSetting, ControllerType, Speed, SpeedPreset};
    page(s);
    if let Some(Device::Streaming(state)) = s.domain.device.data.ready_mut() {
        state.saved.controller = ControllerSetting::Uniform(ControllerType::PlayStation);
        state.saved.mouse = Speed::Preset(SpeedPreset::Faster);
        state.saving = Some(DeviceSetting::Mouse);
    }
    focus(s, device_key(DeviceSetting::Mouse));
}

// --- The Wolf UI update row ---

fn update_row(s: &mut State, outcome: Option<PullOutcome>) {
    page(s);
    s.domain.pulls = crate::domain::ImagePullsState::default();
    if let Some(outcome) = outcome {
        s.domain.pulls.finish(fixtures::WOLF_UI_IMAGE, outcome);
    }
    focus(s, image_updates::UPDATE_KEY);
}

/// `--scene settings-update`: nothing tried yet; the row offers "Check for updates".
pub fn update_unchecked(s: &mut State) {
    update_row(s, None);
}

/// `--scene settings-update-pulling`: a Wolf UI update 63 % done, the row focused.
pub fn update_pulling(s: &mut State) {
    update_row(s, None);
    let source = fixtures::WOLF_UI_IMAGE;
    s.domain
        .pulls
        .start(source, crate::domain::PullKind::Update);
    s.domain.pulls.set_progress(source, 63);
}

/// `--scene settings-update-current`: the check found nothing newer.
pub fn update_current(s: &mut State) {
    update_row(s, Some(PullOutcome::UpToDate));
}

/// `--scene settings-update-downloaded`: a new image is on disk, used from the next session.
pub fn update_downloaded(s: &mut State) {
    update_row(s, Some(PullOutcome::Downloaded));
}

/// `--scene settings-update-pull-failed`: the download failed; the row offers to try again.
pub fn update_pull_failed(s: &mut State) {
    update_row(s, Some(PullOutcome::Failed));
}

/// `--scene settings-update-failed`: the image lookup failed; the row checks again.
pub fn update_lookup_failed(s: &mut State) {
    page(s);
    s.domain
        .wolf_ui_image
        .data
        .set_failed("Wolf returned no Moonlight apps.");
    focus(s, image_updates::RETRY_KEY);
}
