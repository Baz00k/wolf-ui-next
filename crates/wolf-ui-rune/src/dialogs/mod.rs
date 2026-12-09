//! Modal dialogs: app actions, lobby actions, profile PIN. OWNER: wave-2 dialogs agent.
//! Signatures below are a contract other agents code against — keep them.
//!
//! Ported from `crates/wolf-ui/src/components/{app_action_dialog,lobby_action_dialog,pin_dialog}.rs`
//! and the primitive dialog/numpad. The shell draws [`view`] above the current screen; the modal
//! layer itself (scrim, focus trap, focus return, Escape) comes from `ui::dialog*`.
//!
//! Flow, matching the Dioxus app:
//!
//! * **App actions** — title + "Select action", one full-width row per action from
//!   [`crate::domain::apps::app_actions`]. Start Co-op first asks "Protect lobby?" (No PIN / Add
//!   PIN); Add PIN opens the keypad and creates the lobby with that PIN. Actions run through
//!   [`crate::domain::run_app_action`]; the menu stays open with the running row's spinner and
//!   every other row disabled until Wolf answers, then the completion closes it (the list
//!   refreshes to Connect/Stop on success, a toast reports failure).
//! * **Lobby actions** — Join / Stop. A PIN-protected lobby asks for the lobby PIN first; stopping
//!   a PIN-protected profile's lobby asks for the owner PIN and checks it locally before
//!   [`crate::domain::stop_lobby`] runs. The same busy-row rule applies: the request completion
//!   closes the menu, a failure toasts.
//! * **Profile PIN** — the keypad gate in front of a PIN-protected profile. Digits work from the
//!   on-screen pad and from keyboard number keys; a wrong PIN closes the prompt with an error
//!   toast (as `profiles_grid.rs` does) and a right one clears it and calls
//!   `screens::navigate(.., Screen::ProfileApps)`.
//! * **PIN prompts inside an action menu** — Cancel, Escape or a scrim press returns to where the
//!   prompt came from (the action list, or "Protect lobby?" for co-op), like Dioxus dismissing
//!   its nested `PinPrompt`.
//!
//! Everything interactive is a stable key, so one focus system drives gamepad, arrows, keyboard,
//! mouse and touch: `dialog/app/<action>`, `dialog/lobby/<action>`, `dialog-pin-1` … `-0`.

mod app_actions;
pub mod device_setting;
mod lobby_actions;
mod pin;
mod profile_pin;
pub mod scene;
#[cfg(test)]
mod tests;

use rune::{Cx, El, Tx};

use crate::domain::apps::{AppFilter, app_cards};
use crate::domain::{AppAction, AppCardData, LobbyAction};
use crate::state::{Screen, State};
use crate::theme::{palette, space, type_};
use crate::ui::dialog::cancel_button;
use wolf_api::lobbies::Lobby;

/// Dioxus icon colours from `app_action_dialog.rs` / `lobby_action_dialog.rs`
/// (`text-emerald-400`, `text-blue-400`, `text-red-400`, `text-yellow-300`). Rune's palette
/// stops at emerald-300 / yellow values, so these four Tailwind v4 colours live here with the
/// actions that use them.
pub(crate) fn icon_ready() -> rune::Color {
    rune::oklch(0.765, 0.177, 163.223)
}
pub(crate) fn icon_coop() -> rune::Color {
    rune::oklch(0.707, 0.165, 254.624)
}
pub(crate) fn icon_stop() -> rune::Color {
    rune::oklch(0.704, 0.191, 22.216)
}
pub(crate) fn icon_update() -> rune::Color {
    rune::oklch(0.905, 0.182, 98.111)
}

/// A filled Heroicons glyph on its own 20×20 view box, the shape Dioxus renders
/// (`hi_solid_icons`, `h-5 w-5`). Sub-paths share an even-odd fill so cut-outs (the play
/// wedge, the stop square) stay transparent instead of painting over the row.
///
/// Thin alias for [`crate::ui::glyph::heroicon`] at the dialog icon size.
pub(crate) fn icon_glyph(paths: &[&str], color: rune::Color) -> El {
    crate::ui::glyph::heroicon(paths, 20.0, color)
}

// Heroicons solid 20×20 paths, copied verbatim from `hi_solid_icons` so the dialog rows draw
// the same marks as Dioxus (`HiPlay`, `HiStop`, `HiUserGroup`, `HiRefresh`, `HiDownload`).
pub(crate) const PLAY: &[&str] = &[
    "M10 18C14.4183 18 18 14.4183 18 10C18 5.58172 14.4183 2 10 2C5.58172 2 2 5.58172 2 10C2 14.4183 5.58172 18 10 18ZM9.5547 7.16795C9.24784 6.96338 8.8533 6.94431 8.52814 7.11833C8.20298 7.29235 8 7.63121 8 8V12C8 12.3688 8.20298 12.7077 8.52814 12.8817C8.8533 13.0557 9.24784 13.0366 9.5547 12.8321L12.5547 10.8321C12.8329 10.6466 13 10.3344 13 10C13 9.66565 12.8329 9.35342 12.5547 9.16795L9.5547 7.16795Z",
];
pub(crate) const STOP: &[&str] = &[
    "M10 18C14.4183 18 18 14.4183 18 10C18 5.58172 14.4183 2 10 2C5.58172 2 2 5.58172 2 10C2 14.4183 5.58172 18 10 18ZM8 7C7.44772 7 7 7.44772 7 8V12C7 12.5523 7.44772 13 8 13H12C12.5523 13 13 12.5523 13 12V8C13 7.44772 12.5523 7 12 7H8Z",
];
pub(crate) const GROUP: &[&str] = &[
    "M13 6C13 7.65685 11.6569 9 10 9C8.34315 9 7 7.65685 7 6C7 4.34315 8.34315 3 10 3C11.6569 3 13 4.34315 13 6Z",
    "M18 8C18 9.10457 17.1046 10 16 10C14.8954 10 14 9.10457 14 8C14 6.89543 14.8954 6 16 6C17.1046 6 18 6.89543 18 8Z",
    "M14 15C14 12.7909 12.2091 11 10 11C7.79086 11 6 12.7909 6 15V18H14V15Z",
    "M6 8C6 9.10457 5.10457 10 4 10C2.89543 10 2 9.10457 2 8C2 6.89543 2.89543 6 4 6C5.10457 6 6 6.89543 6 8Z",
    "M16 18V15C16 13.9459 15.7282 12.9552 15.2507 12.0943C15.4902 12.0327 15.7413 12 16 12C17.6569 12 19 13.3431 19 15V18H16Z",
    "M4.74926 12.0943C4.27185 12.9552 4 13.9459 4 15V18H1V15C1 13.3431 2.34315 12 4 12C4.25871 12 4.50977 12.0327 4.74926 12.0943Z",
];
pub(crate) const REFRESH: &[&str] = &[
    "M4 2C4.55228 2 5 2.44772 5 3V5.10125C6.27009 3.80489 8.04052 3 10 3C13.0494 3 15.641 4.94932 16.6014 7.66675C16.7855 8.18747 16.5126 8.75879 15.9918 8.94284C15.4711 9.12689 14.8998 8.85396 14.7157 8.33325C14.0289 6.38991 12.1755 5 10 5C8.36507 5 6.91204 5.78502 5.99935 7H9C9.55228 7 10 7.44772 10 8C10 8.55228 9.55228 9 9 9H4C3.44772 9 3 8.55228 3 8V3C3 2.44772 3.44772 2 4 2ZM4.00817 11.0572C4.52888 10.8731 5.1002 11.146 5.28425 11.6668C5.97112 13.6101 7.82453 15 10 15C11.6349 15 13.088 14.215 14.0006 13L11 13C10.4477 13 10 12.5523 10 12C10 11.4477 10.4477 11 11 11H16C16.2652 11 16.5196 11.1054 16.7071 11.2929C16.8946 11.4804 17 11.7348 17 12V17C17 17.5523 16.5523 18 16 18C15.4477 18 15 17.5523 15 17V14.8987C13.7299 16.1951 11.9595 17 10 17C6.95059 17 4.35905 15.0507 3.39857 12.3332C3.21452 11.8125 3.48745 11.2412 4.00817 11.0572Z",
];
pub(crate) const DOWNLOAD: &[&str] = &[
    "M3 17C3 16.4477 3.44772 16 4 16H16C16.5523 16 17 16.4477 17 17C17 17.5523 16.5523 18 16 18H4C3.44772 18 3 17.5523 3 17ZM6.29289 9.29289C6.68342 8.90237 7.31658 8.90237 7.70711 9.29289L9 10.5858L9 3C9 2.44772 9.44771 2 10 2C10.5523 2 11 2.44771 11 3L11 10.5858L12.2929 9.29289C12.6834 8.90237 13.3166 8.90237 13.7071 9.29289C14.0976 9.68342 14.0976 10.3166 13.7071 10.7071L10.7071 13.7071C10.5196 13.8946 10.2652 14 10 14C9.73478 14 9.48043 13.8946 9.29289 13.7071L6.29289 10.7071C5.90237 10.3166 5.90237 9.68342 6.29289 9.29289Z",
];

/// Which dialog is open. Dialogs look up their data in `s.domain` by id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dialog {
    /// Opened from an app card on the Apps screen (start / connect / co-op / stop / download / update).
    AppActions { profile_id: String, app_id: String },
    /// Opened from a multi-user lobby on the Profiles screen (join with optional PIN / stop).
    LobbyActions { lobby_id: String },
    /// PIN gate before entering a PIN-protected profile; on success navigates to its apps.
    ProfilePin { profile_id: String },
    /// Settings: pick a value for one of this device's Wolf settings.
    DeviceSetting {
        setting: crate::domain::device::DeviceSetting,
    },
}

/// Which step inside an action dialog is showing. A PIN prompt replaces the action list in the
/// same modal, exactly like Dioxus's `PinPrompt` state.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum DialogStep {
    #[default]
    Actions,
    /// "Protect lobby?" asked before a co-op lobby is created.
    ProtectCoop,
    /// A keypad step.
    Pin(PinStep),
}

/// What a keypad step submits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PinStep {
    /// Build the co-op lobby with the entered PIN.
    Coop,
    /// Send the PIN to Wolf with the lobby action.
    Lobby(LobbyAction),
    /// Verify the profile owner's PIN locally before stopping.
    Owner,
}

#[derive(Default)]
pub struct DialogState {
    pub open: Option<Dialog>,
    /// Focus key that opened the dialog; restored when it closes.
    pub(crate) opener: Option<String>,
    /// Control `open` wants focused once the dialog has laid out.
    pub(crate) focus_pending: Option<String>,
    pub(crate) step: DialogStep,
    /// Digits entered in the current keypad step.
    pub(crate) pin: Vec<i64>,
}

impl DialogState {
    fn reset(&mut self) {
        self.step = DialogStep::Actions;
        self.pin.clear();
        self.focus_pending = None;
    }
}

/// Open a dialog (replaces any open one) and move focus into it.
///
/// The currently focused key is remembered as the opener and restored by [`close`] (Rune's modal
/// layer also restores it natively when the layer unmounts).
pub fn open(s: &mut State, tx: &mut Tx, dialog: Dialog) {
    if s.dialogs.open.is_none() {
        s.dialogs.opener = s.focus.current().map(str::to_owned);
    }
    s.dialogs.reset();
    s.dialogs.focus_pending = first_focus(s, &dialog);
    if let Some(key) = s.dialogs.focus_pending.clone() {
        // Post-commit focus (web `element.focus()`). The scene-only `focus_pending` above is the
        // same intent for setups that have no live `Tx` (a scene passes `Tx::default()`).
        crate::focus::request(s, tx, key);
    }
    s.dialogs.open = Some(dialog);
}

/// The domain finished (or failed) an app action. Dioxus closes the app-actions menu at that
/// point, success or failure, so the library is visible again with its toast. Pulls close
/// immediately instead (`app_actions::run`), before the request resolves.
pub fn app_action_complete(s: &mut State, tx: &mut Tx, profile_id: &str, app_id: &str) {
    let is_the_open_one = matches!(
        &s.dialogs.open,
        Some(Dialog::AppActions {
            profile_id: open_profile,
            app_id: open_app,
        }) if open_profile == profile_id && open_app == app_id
    );
    if is_the_open_one {
        close(s, tx);
    }
}

/// The domain finished (or failed) a lobby action. Dioxus closes the lobby menu either way and
/// reports failures with a toast.
pub fn lobby_action_complete(s: &mut State, tx: &mut Tx, lobby_id: &str) {
    let is_the_open_one = matches!(
        &s.dialogs.open,
        Some(Dialog::LobbyActions { lobby_id: open }) if open == lobby_id
    );
    if is_the_open_one {
        close(s, tx);
    }
}

/// Whether the open dialog is waiting on a Wolf request. Dioxus keeps the menu mounted with a
/// busy row and refuses Cancel/Escape until the request settles.
fn busy(s: &State) -> bool {
    match &s.dialogs.open {
        Some(Dialog::AppActions { profile_id, app_id }) => {
            s.domain.pending_app_action.as_ref().is_some_and(|pending| {
                pending.profile_id == *profile_id && pending.app_id == *app_id
            })
        }
        Some(Dialog::LobbyActions { lobby_id }) => s
            .domain
            .pending_lobby_action
            .as_ref()
            .is_some_and(|pending| pending.lobby_id == *lobby_id),
        _ => false,
    }
}

/// Close the open dialog; returns false if none was open. Used by Back.
///
/// A dialog waiting on a Wolf request stays open (Dioxus's Cancel command is a no-op while
/// `loading_action` is set); Back is consumed so it does not escape the modal underneath either.
pub fn close(s: &mut State, _tx: &mut Tx) -> bool {
    if s.dialogs.open.is_none() {
        return false;
    }
    if busy(s) {
        return true;
    }
    close_state(s)
}

/// The state half of [`close`], usable from `Fn(&mut State)` dismiss closures. Focus returns to
/// the opener through Rune's modal layer when this change unmounts the dialog; the remembered
/// key is mirrored here so the rest of the app sees it immediately.
pub(crate) fn dismiss(s: &mut State) {
    if busy(s) {
        return;
    }
    close_state(s);
}

pub(crate) fn close_state(s: &mut State) -> bool {
    if s.dialogs.open.take().is_none() {
        return false;
    }
    if let Some(opener) = s.dialogs.opener.take() {
        s.focus.seed(opener);
    }
    s.dialogs.reset();
    true
}

/// Modal overlay drawn by `screens::view` above the current screen, or `None`.
pub fn view(s: &State, cx: &mut Cx<State>) -> Option<El> {
    let dialog = s.dialogs.open.as_ref()?;
    let overlay = match dialog {
        Dialog::AppActions { profile_id, app_id } => app_actions::view(s, cx, profile_id, app_id),
        Dialog::LobbyActions { lobby_id } => lobby_actions::view(s, cx, lobby_id),
        Dialog::ProfilePin { profile_id } => profile_pin::view(s, cx, profile_id),
        Dialog::DeviceSetting { setting } => device_setting::view(s, cx, *setting),
    };
    Some(overlay.on_layout_tx(boot))
}

/// First laid-out frame of the dialog: focus the intended control with the shared focus system.
fn boot(s: &mut State, rect: [f32; 4], tx: &mut Tx) {
    if s.dialogs.open.is_none() {
        return;
    }
    if let Some(key) = s.dialogs.focus_pending.take() {
        crate::focus::focus_key(s, tx, key);
    }
    // The dialog's controls have geometry now; the next arrow press resolves from this layout.
    crate::focus::refresh_on_layout(s, rect, tx);
}

fn first_focus(s: &State, dialog: &Dialog) -> Option<String> {
    match dialog {
        Dialog::AppActions { profile_id, app_id } => app_card(s, profile_id, app_id)
            .and_then(|card| app_actions::first_enabled(s, profile_id, &card))
            .map(app_actions::focus_key),
        Dialog::LobbyActions { lobby_id } => Some(lobby_actions::focus_key(s, lobby_id)),
        Dialog::ProfilePin { .. } => Some(pin::digit_key(1)),
        Dialog::DeviceSetting { setting } => Some(device_setting::first_focus_key(s, *setting)),
    }
}

/// The ready app card behind an `AppActions` dialog, if its data is still loaded.
pub(crate) fn app_card(s: &State, profile_id: &str, app_id: &str) -> Option<AppCardData> {
    let data = s.domain.apps_ready(profile_id)?;
    app_cards(data, profile_id, AppFilter::Alphabetical)
        .into_iter()
        .find(|card| card.id == app_id)
}

/// A lobby from either the profiles screen's list or a profile's apps data.
pub(crate) fn lobby(s: &State, lobby_id: &str) -> Option<Lobby> {
    s.domain
        .lobbies
        .iter()
        .find(|lobby| lobby.id == lobby_id)
        .or_else(|| {
            s.domain
                .profile_apps
                .values()
                .filter_map(crate::domain::Loadable::ready)
                .flat_map(|data| data.lobbies.iter())
                .find(|lobby| lobby.id == lobby_id)
        })
        .cloned()
}

/// Submit the current keypad step. Dispatches on the open dialog and its step so both the on-screen
/// submit button and the keyboard share one path.
pub(crate) fn submit_pin(s: &mut State, tx: &mut Tx) {
    if s.dialogs.pin.is_empty() {
        return;
    }
    let entered = std::mem::take(&mut s.dialogs.pin);
    let step = s.dialogs.step;
    let Some(dialog) = s.dialogs.open.clone() else {
        return;
    };
    match (dialog, step) {
        (Dialog::ProfilePin { profile_id }, _) => {
            let expected = s.domain.profile_pin(&profile_id);
            if crate::domain::app_actions::profile_pin_matches(expected.as_ref(), &entered) {
                close(s, tx);
                crate::screens::navigate(s, tx, Screen::ProfileApps { profile_id });
            } else {
                // Dioxus (`profiles_grid.rs`): a wrong profile PIN closes the prompt and shows an
                // error toast, rather than keeping the keypad open with inline feedback.
                s.toasts.push(
                    crate::ui::toast::ToastKind::Error,
                    crate::domain::app_actions::INCORRECT_PIN_MESSAGE,
                    None,
                );
                close(s, tx);
            }
        }
        (Dialog::AppActions { profile_id, app_id }, DialogStep::Pin(PinStep::Coop)) => {
            let Some(card) = app_card(s, &profile_id, &app_id) else {
                close(s, tx);
                return;
            };
            s.dialogs.step = DialogStep::Actions;
            crate::domain::run_app_action(s, profile_id, card, AppAction::StartCoop, Some(entered));
        }
        (Dialog::LobbyActions { lobby_id }, DialogStep::Pin(PinStep::Lobby(action))) => {
            // Keep the menu open with its busy row; the request completion closes it.
            s.dialogs.step = DialogStep::Actions;
            match action {
                LobbyAction::Join => crate::domain::join_lobby(s, lobby_id, Some(entered)),
                LobbyAction::Stop => crate::domain::stop_lobby(s, lobby_id, Some(entered)),
            }
        }
        (Dialog::LobbyActions { lobby_id }, DialogStep::Pin(PinStep::Owner)) => {
            let expected = lobby(s, &lobby_id)
                .and_then(|lobby| s.domain.profile_pin(&lobby.started_by_profile_id));
            if crate::domain::app_actions::profile_pin_matches(expected.as_ref(), &entered) {
                // Dioxus returns to the action list with Stop loading, then closes on completion.
                s.dialogs.step = DialogStep::Actions;
                crate::domain::stop_lobby(s, lobby_id, None);
            } else {
                // Dioxus dismisses the owner-PIN prompt back to the action list and toasts.
                s.toasts.push(
                    crate::ui::toast::ToastKind::Error,
                    crate::domain::app_actions::INCORRECT_PIN_MESSAGE,
                    None,
                );
                s.dialogs.step = DialogStep::Actions;
                crate::focus::request(s, tx, lobby_actions::focus_key_action(LobbyAction::Stop));
            }
        }
        _ => {}
    }
}

/// Fallback dialog when the app or lobby behind an open id disappeared (library refreshed).
pub(crate) fn unavailable(title: &str, message: &str) -> El {
    let c = palette();
    crate::ui::dialog_with_footer(
        "dialog",
        title,
        None,
        dismiss,
        rune::text(message.to_owned())
            .key("dialog-missing-message")
            .font(type_::BODY)
            .color(c.muted_foreground)
            .wrap(),
        Some(cancel_button("dialog-missing-cancel", false, dismiss)),
    )
}

/// A full-width dialog action row (Dioxus `ActionDialogItem`: Ghost/Xl, left-aligned icon +
/// label). Built on the shared focusable contract rather than [`crate::ui::Button`] because the
/// button primitive centres its content, while an action menu reads better left-aligned.
fn action_row(
    key: impl Into<String>,
    label: &str,
    icon: rune::El,
    loading: bool,
    disabled: bool,
    autofocus: bool,
    on_press: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let c = palette();
    let mut row = rune::el()
        .key(key)
        .role("button")
        .label(label.to_owned())
        .focusable(!disabled)
        .focus_on_press()
        .press_on_return()
        .motion(crate::theme::motion::STATE)
        .w_full()
        .h(64.0)
        .px(space::S4)
        .items_center()
        .gap(space::S3)
        .radius(crate::theme::radius::LG)
        // Dioxus `Button` (Ghost/Xl): `focus-visible:outline-3 focus-visible:outline-offset-2`,
        // `focus-visible:bg-accent` and `focus-visible:border-foreground`. The ring alone leaves
        // the selected row unfilled and without the 1 pt inner edge. The border takes no layout
        // space, so the row's 64 pt height and px-4 text inset stay put.
        .border(crate::theme::border::HAIRLINE, rune::Color::TRANSPARENT)
        .focus_border(c.foreground)
        .focus_ring(
            crate::theme::focus::WIDTH,
            crate::theme::focus::OFFSET,
            c.ring,
        )
        .focus_fill(c.accent)
        .hover(c.foreground.alpha(0.06))
        .hover_fill(c.accent)
        .press_fill(c.accent)
        .press_scale(0.985)
        .child(if loading {
            crate::ui::spinner(20.0, c.foreground)
        } else {
            icon
        })
        .child(
            rune::text(label.to_owned())
                .key("text")
                .font(type_::BUTTON_XL)
                .color(c.foreground),
        );
    if autofocus {
        row = row.autofocus();
    }
    if disabled {
        row = row.disabled(true).layer_opacity(0.5);
    }
    row.on_press_tx(on_press)
}
