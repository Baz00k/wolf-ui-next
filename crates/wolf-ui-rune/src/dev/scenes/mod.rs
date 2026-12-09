//! Headless scenes: `scripts/run.sh --snap out.png --scene <name>`.
//! Each scene fills `State` with fixture data (no network). Add one row per screen/state you build.

pub mod apps;
mod dialogs;
pub mod profiles;
pub mod settings;

use super::{DevScreen, show};
use crate::dev::fixtures;
use crate::input::{GamepadFamily, InputMode};
use crate::state::{Screen, State};

/// One headless scene: a name and the setup that fills `State` with fixture data.
pub type Scene = (&'static str, fn(&mut State));

pub const SCENES: &[Scene] = &[
    ("empty", |_| {}),
    // Shell-owned rows: the app frame around the real routes.
    // Profiles with fixture data, Xbox glyphs in the footer.
    ("shell-profiles", |s| {
        fixtures::fill(s);
        s.screen = Screen::Profiles;
        crate::input::set_input_mode(s, InputMode::Gamepad(GamepadFamily::Xbox));
        // No screen body yet on this branch; seed a focus origin so the Select hint shows.
        s.focus.seed("profiles/card/alice");
    }),
    // Apps route with the keyboard footer (Enter / Esc / Arrows), on its entry card.
    ("shell-apps-keyboard", |s| {
        fixtures::fill(s);
        s.screen = Screen::ProfileApps {
            profile_id: fixtures::STRESS_PROFILE_ID.to_string(),
        };
    }),
    // Touch mode: same keyboard chips as Dioxus (`MouseKeyboard`); the browser footer is
    // pointer-events-none, so the header Back button is the touch back path.
    ("shell-touch", |s| {
        fixtures::fill(s);
        s.screen = Screen::ProfileApps {
            profile_id: fixtures::STRESS_PROFILE_ID.to_string(),
        };
        crate::input::set_input_mode(s, InputMode::Touch);
    }),
    // Footer proof per input mode: apps with an app card focused, so the bar shows all four
    // hints (Navigate / Back / Sort / Actions) with the glyphs of that device family.
    ("footer-keyboard", |s| footer_apps(s, InputMode::Keyboard)),
    ("footer-xbox", |s| {
        footer_apps(s, InputMode::Gamepad(GamepadFamily::Xbox))
    }),
    ("footer-playstation", |s| {
        footer_apps(s, InputMode::Gamepad(GamepadFamily::PlayStation))
    }),
    ("footer-nintendo", |s| {
        footer_apps(s, InputMode::Gamepad(GamepadFamily::Switch))
    }),
    // The End session confirmation, for a static proof of the dialog.
    ("shell-session-dialog", |s| {
        fixtures::fill(s);
        s.screen = Screen::ProfileApps {
            profile_id: fixtures::STRESS_PROFILE_ID.to_string(),
        };
        open_end_session(s, false);
    }),
    // The same confirmation after a failed stop: inline alert, confirm reads Retry.
    ("shell-session-failed", |s| {
        fixtures::fill(s);
        s.screen = Screen::ProfileApps {
            profile_id: fixtures::STRESS_PROFILE_ID.to_string(),
        };
        open_end_session(s, true);
    }),
    // Interaction proof (hover = focus, pending dialogs). The End session confirmation while
    // its stop request is in flight: both buttons are disabled (no focus look) and only the
    // spinner says something is happening.
    ("interaction-session-pending", |s| {
        fixtures::fill(s);
        s.screen = Screen::ProfileApps {
            profile_id: fixtures::ALICE_PROFILE_ID.to_string(),
        };
        open_end_session(s, false);
        s.domain.stopping_session = true;
    }),
    // Alice's library. Replay `ArrowUp` (keyboard focus on the header Back button) or a pointer
    // move onto `shell/back` over this scene to compare the focused look with the hovered one.
    ("interaction-header", |s| {
        fixtures::fill(s);
        s.screen = Screen::ProfileApps {
            profile_id: fixtures::ALICE_PROFILE_ID.to_string(),
        };
    }),
    // Domain-owned rows: fixtures as plain text, and the screens they feed.
    ("fixtures-dump", super::fixtures_dump::scene),
    ("fixtures-profiles", |s| {
        fixtures::fill(s);
        s.screen = Screen::Profiles;
    }),
    ("fixtures-apps", |s| {
        fixtures::fill(s);
        s.screen = Screen::ProfileApps {
            profile_id: fixtures::STRESS_PROFILE_ID.to_string(),
        };
    }),
    ("images", super::images::scene),
    // Profiles screen (agent: profiles): every load state plus the live lobby list.
    ("profiles", profiles::profiles),
    ("profiles-loading", profiles::loading),
    ("profiles-error", profiles::error),
    ("profiles-empty", profiles::empty),
    ("profiles-lobby", profiles::lobby),
    // Spatial focus proof (focus agent): header buttons over a wrapped, scrolling card grid.
    // No seed: boot focuses the screen's first focusable, exactly like the app's first frame.
    ("focus-grid", |s| show(s, DevScreen::FocusGrid)),
    // Same screen with the modal dialog open: focus must stay inside it.
    ("focus-grid-modal", |s| {
        show(s, DevScreen::FocusGrid);
        s.dev.focus_grid.dialog = true;
        s.focus.seed("dialog/quit");
    }),
    // The grid scrolled to its last row, as arriving there by D-pad would leave it.
    ("focus-grid-end", |s| {
        show(s, DevScreen::FocusGrid);
        s.focus.seed("grid/card-12");
    }),
    // Icon set (icon agent): every `ui::icon::Icon` at 32 and 64 pt on the app background.
    ("icons", |s| show(s, DevScreen::Icons)),
    ("primitives", super::primitives::showcase),
    ("primitives-plain", super::primitives::showcase_plain),
    ("primitives-button", super::primitives::showcase_button),
    // Feedback/loading family stills (feedback agent): toast corner + order, both alert
    // severities, the Dioxus skeleton grid, determinate progress + spinners.
    ("primitives-toasts", super::primitives::showcase_toasts),
    ("primitives-status", super::primitives::showcase_status),
    (
        "primitives-skeletons",
        super::primitives::showcase_skeletons,
    ),
    ("primitives-progress", super::primitives::showcase_progress),
    // Settings (settings agent): one column of sections (`docs/settings-design.md`). `settings`
    // is what the cog opens (Controller type focused); the rest are its states.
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
    ("settings-update", settings::update_unchecked),
    ("settings-update-current", settings::update_current),
    ("settings-update-pull-failed", settings::update_pull_failed),
    ("settings-update-pulling", settings::update_pulling),
    ("settings-update-downloaded", settings::update_downloaded),
    ("settings-update-failed", settings::update_lookup_failed),
    // Apps library (apps agent): the stress profile's 12 apps plus every loadable state and a
    // seeded scrolled grid. `apps-covers` proves the cover-image path with real fixture icons.
    ("apps", apps::stress),
    ("apps-loading", apps::loading),
    ("apps-error", apps::error),
    ("apps-empty", apps::empty),
    ("apps-pulling", apps::pulling),
    ("apps-scrolled", apps::scrolled),
    ("apps-covers", apps::covers),
    ("apps-sort-scroll", apps::sort_scroll),
    ("apps-sort-action", apps::sort_action),
    // Dialogs agent: app actions (idle/running/busy), lobby PIN, profile PIN (right/wrong).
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
    ("dialog-profile-pin-wrong", dialogs::profile_pin_wrong),
];

/// The apps library with its first card focused and the footer in `mode`.
fn footer_apps(s: &mut State, mode: InputMode) {
    apps::stress(s);
    crate::input::set_input_mode(s, mode);
    let first = s
        .domain
        .apps_ready(fixtures::STRESS_PROFILE_ID)
        .and_then(|data| {
            crate::dev::fixtures::app_cards(data, fixtures::STRESS_PROFILE_ID, s.apps.filter)
                .first()
                .map(|card| format!("apps/card/{}", card.id))
        });
    if let Some(key) = first {
        s.focus.seed(key.clone());
        rune::scene_focus(key, true);
    }
}

/// Open the End session confirmation the way its header control does, focus starting on Cancel.
fn open_end_session(s: &mut State, failed: bool) {
    s.focus.seed("shell/session");
    let dialog = crate::dialogs::Dialog::EndSession { failed };
    crate::dialogs::open(s, &mut rune::Tx::default(), dialog);
    s.focus.seed(crate::dialogs::end_session::CANCEL_KEY);
}
