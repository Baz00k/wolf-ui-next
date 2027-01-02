//! Headless scenes: `mise run scene -- --snap out.png --scene <name>`. Each scene fills `State`
//! with fixture data (no network).

pub mod apps;
mod dialogs;
pub mod profiles;
pub mod settings;

use crate::input::{GamepadFamily, InputMode};
use crate::state::State;

/// One headless scene: a name and the setup that fills `State` with fixture data.
pub type Scene = (&'static str, fn(&mut State));

pub const SCENES: &[Scene] = &[
    // The `apps` footer (Navigate / Back / Sort / Actions) with each gamepad family's glyphs.
    ("footer-xbox", |s| footer_apps(s, GamepadFamily::Xbox)),
    ("footer-playstation", |s| {
        footer_apps(s, GamepadFamily::PlayStation)
    }),
    ("footer-nintendo", |s| footer_apps(s, GamepadFamily::Switch)),
    ("session-dialog", |s| end_session(s, false)),
    ("session-failed", |s| end_session(s, true)),
    // Its stop request is in flight: both buttons are disabled (no focus look) and only the
    // spinner says something is happening.
    ("session-pending", |s| {
        end_session(s, false);
        s.domain.stopping_session = true;
    }),
    ("profiles", profiles::profiles),
    ("profiles-loading", profiles::loading),
    ("profiles-error", profiles::error),
    ("profiles-empty", profiles::empty),
    ("profiles-lobby", profiles::lobby),
    ("toasts", profiles::toasts),
    // `settings` is what the cog opens; the rest are its states.
    ("settings", settings::settings),
    // Permissions: the default (no cog on profiles) and one capability on its own.
    ("settings-off", settings::off),
    ("settings-pairing-only", settings::pairing_only),
    ("settings-pairing-empty", settings::pairing_empty),
    ("settings-pair-dialog", settings::pair_dialog),
    ("settings-pair-dialog-busy", settings::pair_dialog_busy),
    ("settings-loading", settings::loading),
    ("settings-device-error", settings::device_error),
    ("settings-not-streaming", settings::not_streaming),
    ("settings-picker", settings::picker),
    ("settings-changed", settings::changed),
    ("settings-update-current", settings::update_current),
    ("settings-update-pull-failed", settings::update_pull_failed),
    ("settings-update-pulling", settings::update_pulling),
    ("settings-update-downloaded", settings::update_downloaded),
    ("settings-update-failed", settings::update_lookup_failed),
    ("apps", apps::stress),
    ("apps-loading", apps::loading),
    ("apps-error", apps::error),
    ("apps-empty", apps::empty),
    ("apps-pulling", apps::pulling),
    ("apps-scrolled", apps::scrolled),
    ("apps-covers", apps::covers),
    ("dialog-app", dialogs::app),
    ("dialog-app-playing", dialogs::app_playing),
    ("dialog-app-missing", dialogs::app_missing),
    ("dialog-app-busy", dialogs::app_busy),
    ("dialog-app-protect", dialogs::app_protect),
    ("dialog-app-coop-pin", dialogs::app_coop_pin),
    ("dialog-lobby", dialogs::lobby),
    ("dialog-lobby-busy", dialogs::lobby_busy),
    ("dialog-lobby-pin", dialogs::lobby_pin),
    ("dialog-profile-pin", dialogs::profile_pin),
];

/// The apps library with its first card focused and the footer in `family`'s glyphs.
fn footer_apps(s: &mut State, family: GamepadFamily) {
    apps::stress(s);
    crate::input::set_input_mode(s, InputMode::Gamepad(family));
}

/// The End session confirmation over the apps library, opened the way its header control does:
/// focus starts on Cancel.
fn end_session(s: &mut State, failed: bool) {
    apps::covers(s);
    s.focus.seed("shell/session");
    let dialog = crate::dialogs::Dialog::EndSession { failed };
    crate::dialogs::open(s, &mut rune::Tx::default(), dialog);
    s.focus.seed(crate::dialogs::end_session::CANCEL_KEY);
}
