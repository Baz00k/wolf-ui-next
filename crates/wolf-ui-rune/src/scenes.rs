//! Headless scenes: `target/debug/wolf-ui-rune --snap out.png --scene <name>`.
//! Each scene fills `State` with fixture data (no network). Add one row per screen/state you build.

use crate::fixtures;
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
    // Apps route with the keyboard footer (Enter / Esc / Arrows).
    ("shell-apps-keyboard", |s| {
        fixtures::fill(s);
        s.screen = Screen::ProfileApps {
            profile_id: fixtures::STRESS_PROFILE_ID.to_string(),
        };
        s.focus.seed("apps/filter/available");
    }),
    // Touch mode: same keyboard chips as Dioxus (`MouseKeyboard`); the browser footer is
    // pointer-events-none, so the header Back button is the touch back path.
    ("shell-touch", |s| {
        fixtures::fill(s);
        s.screen = Screen::ProfileApps {
            profile_id: fixtures::STRESS_PROFILE_ID.to_string(),
        };
        crate::input::set_input_mode(s, InputMode::Touch);
        s.focus.seed("apps/filter/available");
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
    // The End session confirmation (shell-owned dialog), for a static proof of the dialog.
    ("shell-session-dialog", |s| {
        fixtures::fill(s);
        s.screen = Screen::ProfileApps {
            profile_id: fixtures::STRESS_PROFILE_ID.to_string(),
        };
        s.shell.session_dialog = true;
        // Same focus path as opening it: the dialog starts on Cancel, as its Dioxus twin does.
        s.shell.session_opener = Some("shell/session".to_owned());
        s.shell.session_focus_pending = true;
        s.focus.seed("shell/session/cancel");
    }),
    // The same confirmation after a failed stop: inline alert, confirm reads Retry.
    ("shell-session-failed", |s| {
        fixtures::fill(s);
        s.screen = Screen::ProfileApps {
            profile_id: fixtures::STRESS_PROFILE_ID.to_string(),
        };
        s.shell.session_dialog = true;
        s.shell.session_failed = true;
        s.shell.session_opener = Some("shell/session".to_owned());
        s.shell.session_focus_pending = true;
        s.focus.seed("shell/session/cancel");
    }),
    // Interaction proof (hover = focus, pending dialogs). The End session confirmation while
    // its stop request is in flight: both buttons are disabled (no focus look) and only the
    // spinner says something is happening.
    ("interaction-session-pending", |s| {
        fixtures::fill(s);
        s.screen = Screen::ProfileApps {
            profile_id: fixtures::ALICE_PROFILE_ID.to_string(),
        };
        s.shell.session_dialog = true;
        s.shell.session_opener = Some("shell/session".to_owned());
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
    ("fixtures-dump", fixtures::scene_fixtures_dump),
    ("fixtures-profiles", fixtures::scene_profiles),
    ("fixtures-apps", fixtures::scene_apps),
    ("images", crate::images::demo_scene),
    // Profiles screen (agent: profiles): every load state plus the live lobby list.
    ("profiles", crate::screens::profiles::scene_profiles),
    (
        "profiles-loading",
        crate::screens::profiles::scene_profiles_loading,
    ),
    (
        "profiles-error",
        crate::screens::profiles::scene_profiles_error,
    ),
    (
        "profiles-empty",
        crate::screens::profiles::scene_profiles_empty,
    ),
    (
        "profiles-lobby",
        crate::screens::profiles::scene_profiles_lobby,
    ),
    // Spatial focus proof (focus agent): header buttons over a wrapped, scrolling card grid.
    // No seed: boot focuses the screen's first focusable, exactly like the app's first frame.
    ("focus-grid", |s| {
        s.screen = Screen::FocusGrid;
    }),
    // Same screen with the modal dialog open: focus must stay inside it.
    ("focus-grid-modal", |s| {
        s.screen = Screen::FocusGrid;
        s.focus.demo.dialog = true;
        s.focus.seed("dialog/quit");
    }),
    // The grid scrolled to its last row, as arriving there by D-pad would leave it.
    ("focus-grid-end", |s| {
        s.screen = Screen::FocusGrid;
        s.focus.seed("grid/card-12");
    }),
    // Icon set (icon agent): every `ui::icon::Icon` at 32 and 64 pt on the app background.
    ("icons", |s| {
        s.screen = Screen::Icons;
    }),
    ("primitives", crate::ui::scene::showcase),
    ("primitives-plain", crate::ui::scene::showcase_plain),
    ("primitives-button", crate::ui::scene::showcase_button),
    // Feedback/loading family stills (feedback agent): toast corner + order, both alert
    // severities, the Dioxus skeleton grid, determinate progress + spinners.
    ("primitives-toasts", crate::ui::scene::showcase_toasts),
    ("primitives-status", crate::ui::scene::showcase_status),
    ("primitives-skeletons", crate::ui::scene::showcase_skeletons),
    ("primitives-progress", crate::ui::scene::showcase_progress),
    // Settings (settings agent): one column of sections (`docs/settings-design.md`). `settings`
    // is what the cog opens (Controller type focused); the rest are its states.
    ("settings", crate::screens::settings::scene_settings),
    // Permissions: the default (no cog on profiles) and one capability on its own.
    ("settings-off", crate::screens::settings::scene_off),
    (
        "settings-pairing-only",
        crate::screens::settings::scene_pairing_only,
    ),
    (
        "settings-pairing-empty",
        crate::screens::settings::scene_pairing_empty,
    ),
    (
        "settings-pair-dialog",
        crate::screens::settings::scene_pair_dialog,
    ),
    (
        "settings-pair-dialog-busy",
        crate::screens::settings::scene_pair_dialog_busy,
    ),
    ("settings-loading", crate::screens::settings::scene_loading),
    (
        "settings-device-error",
        crate::screens::settings::scene_device_error,
    ),
    (
        "settings-not-streaming",
        crate::screens::settings::scene_not_streaming,
    ),
    ("settings-picker", crate::screens::settings::scene_picker),
    ("settings-changed", crate::screens::settings::scene_changed),
    (
        "settings-update",
        crate::screens::image_updates::scene_unchecked,
    ),
    (
        "settings-update-current",
        crate::screens::image_updates::scene_up_to_date,
    ),
    (
        "settings-update-pull-failed",
        crate::screens::image_updates::scene_pull_failed,
    ),
    (
        "settings-update-pulling",
        crate::screens::image_updates::scene_pulling,
    ),
    (
        "settings-update-downloaded",
        crate::screens::image_updates::scene_downloaded,
    ),
    (
        "settings-update-failed",
        crate::screens::image_updates::scene_lookup_failed,
    ),
    // Apps library (apps agent): the stress profile's 12 apps plus every loadable state and a
    // seeded scrolled grid. `apps-covers` proves the cover-image path with real fixture icons.
    ("apps", crate::screens::apps::scene_apps),
    ("apps-loading", crate::screens::apps::scene_loading),
    ("apps-error", crate::screens::apps::scene_error),
    ("apps-empty", crate::screens::apps::scene_empty),
    ("apps-pulling", crate::screens::apps::scene_pulling),
    ("apps-scrolled", crate::screens::apps::scene_scrolled),
    ("apps-covers", crate::screens::apps::scene_covers),
    ("apps-sort-scroll", crate::screens::apps::scene_sort_scroll),
    ("apps-sort-action", crate::screens::apps::scene_sort_action),
    // Dialogs agent: app actions (idle/running/busy), lobby PIN, profile PIN (right/wrong).
    ("dialog-app", crate::dialogs::scene::app),
    ("dialog-app-playing", crate::dialogs::scene::app_playing),
    ("dialog-app-missing", crate::dialogs::scene::app_missing),
    ("dialog-app-busy", crate::dialogs::scene::app_busy),
    ("dialog-app-protect", crate::dialogs::scene::app_protect),
    ("dialog-app-coop-pin", crate::dialogs::scene::app_coop_pin),
    ("dialog-lobby", crate::dialogs::scene::lobby),
    ("dialog-lobby-busy", crate::dialogs::scene::lobby_busy),
    ("dialog-lobby-pin", crate::dialogs::scene::lobby_pin),
    ("dialog-profile-pin", crate::dialogs::scene::profile_pin),
    (
        "dialog-profile-pin-wrong",
        crate::dialogs::scene::profile_pin_wrong,
    ),
];

/// The apps library with its first card focused and the footer in `mode`.
fn footer_apps(s: &mut State, mode: InputMode) {
    crate::screens::apps::scene_apps(s);
    crate::input::set_input_mode(s, mode);
    let first = s
        .domain
        .apps_ready(fixtures::STRESS_PROFILE_ID)
        .and_then(|data| {
            crate::domain::apps::app_cards(data, fixtures::STRESS_PROFILE_ID, s.apps.filter)
                .first()
                .map(|card| format!("apps/card/{}", card.id))
        });
    if let Some(key) = first {
        s.focus.seed(key.clone());
        rune::scene_focus(key, true);
    }
}
