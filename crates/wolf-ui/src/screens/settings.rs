//! Settings: one centred, scrolling column of sections, built for a controller at TV distance.
//!
//! A section is drawn only with the admin's grant for it ([`crate::permissions`]); with none,
//! the profiles header has no cog and this page can't be reached. Focus is the shared geometric
//! system over the column: every visit enters on the first row that can act ([`entry_key`]), Up
//! from it reaches the header Back button, and Left/Right have no target.

use std::borrow::Cow;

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
const PAIRING_HELP: &str = "In Moonlight on the new device, pick this server to get a PIN.";
const NOT_STREAMING: &str = "Device settings are available while streaming from Moonlight.";

/// Focus key of a device setting row.
pub fn device_key(setting: DeviceSetting) -> String {
    format!("settings/device/{}", setting.id())
}

/// Focus key of a pending pair request's row.
pub fn pair_key(request: &PairRequest) -> String {
    format!("settings/pairing/{}", request.secret)
}

/// The row entering settings focuses: the first one that can act right now, in page order.
pub fn entry_key(s: &State) -> Option<String> {
    let permissions = s.domain.permissions;
    if permissions.device.is_some() {
        match &s.domain.device.data {
            Loadable::Ready(Device::Streaming(_)) => {
                return Some(device_key(DeviceSetting::Controller));
            }
            Loadable::Failed(_) => return Some(DEVICE_RETRY_KEY.to_string()),
            Loadable::Ready(Device::NotStreaming) | Loadable::NotLoaded | Loadable::Loading => {}
        }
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

/// Whether a granted section that could hold the entry row is still loading.
pub fn entry_loading(s: &State) -> bool {
    let permissions = s.domain.permissions;
    (permissions.device.is_some() && s.domain.device.data.is_pending())
        || (permissions.pairing.is_some() && s.domain.pairing.requests.data.is_pending())
        || (permissions.update.is_some() && s.domain.wolf_ui_image.data.is_pending())
}

/// Entering settings (from `screens::navigate`): load what the granted sections show, keeping
/// rows that are already on screen. Every visit opens on its entry row ([`entry_key`]), never on
/// the row of the previous visit.
pub fn on_enter(s: &mut State) {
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
    crate::focus::forget_screen(s);
}

/// The page's side padding: the column never comes closer to the window edge.
fn side_pad(width: f32) -> f32 {
    bp::at(width, 24.0, 48.0, 48.0, 48.0)
}

/// Where the centred column starts. The shell header uses it too, so Back and the title sit on
/// the column's edge: Down from Back then lands on the first row below it rather than on
/// whatever row the geometric search finds first.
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
        .on_layout_tx(|s: &mut State, rect: [f32; 4], tx: &mut Tx| {
            // A layout report can arrive after this route was left.
            if s.screen == Screen::Settings {
                crate::focus::refresh_on_layout(s, rect, tx);
            }
        })
        .child(scroll)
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
                .trailing(Trailing::Action("Try again".into()))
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
/// this session started with, when the change takes effect: shown only while it is true, in the
/// help line's place so the row doesn't grow.
fn device_row(state: &DeviceState, setting: DeviceSetting, width: f32) -> El {
    let value: Cow<'static, str> = match setting {
        DeviceSetting::Controller => state.saved.controller.label().into(),
        DeviceSetting::Mouse => state.saved.mouse.label().into(),
        DeviceSetting::Scroll => state.saved.scroll.label().into(),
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

/// Open the picker, unless a save for this device is still in flight.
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
                // Usually nobody is waiting: hold that row's height so the section below doesn't
                // move when the answer lands.
                ListRow::new("settings/pairing/loading", "Devices waiting to pair", width)
                    .description(PAIRING_HELP)
                    .trailing(Trailing::Action("Check again".into()))
                    .loading(),
            ]
        }
        Loadable::Failed(message) => vec![
            ListRow::new(PAIRING_REFRESH_KEY, "Devices waiting to pair", width)
                .note(message.clone(), Tone::Error)
                .action_label("Try again")
                .trailing(Trailing::Action("Try again".into()))
                .on_press_tx(refresh),
        ],
        Loadable::Ready(requests) if requests.is_empty() => vec![
            ListRow::new(PAIRING_REFRESH_KEY, "No devices waiting", width)
                .description(PAIRING_HELP)
                .action_label("Check again")
                .trailing(Trailing::Action("Check again".into()))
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
        Trailing::Busy("Pairing…".into())
    } else {
        Trailing::Action("Enter PIN".into())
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

#[cfg(test)]
mod tests;
