//! Every modal in the app: app actions, lobby actions, the PIN gates, the settings pickers and
//! the End session confirmation. One dialog is open at a time ([`DialogState::open`]).
//!
//! Ported from `crates/wolf-ui/src/components/{app_action_dialog,lobby_action_dialog,pin_dialog,
//! session_controls}.rs` and the primitive dialog/numpad. The shell draws [`view`] above the
//! current screen; the modal layer itself (scrim, focus trap, focus return, Escape) comes from
//! [`crate::ui::dialog::DialogShell`].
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
//! * **Steps inside an action menu** — Cancel, Escape, gamepad B, mouse Back or a scrim press
//!   ([`back`]) returns to where the step came from: keypad → "Protect lobby?" → the action list
//!   (focus back on Start Co-op), a lobby PIN prompt → the action list (focus on its action),
//!   like Dioxus dismissing its nested `PinPrompt`. Only the top level closes.
//!
//! Everything interactive is a stable key, so one focus system drives gamepad, arrows, keyboard,
//! mouse and touch: `dialog/app/<action>`, `dialog/lobby/<action>`, `dialog-pin-1` … `-0`.

mod app_actions;
pub mod device_setting;
pub mod end_session;
mod lobby_actions;
pub mod pair_device;
mod pin;
mod profile_pin;
pub mod scene;
#[cfg(test)]
mod tests;

use rune::{Cx, El, Tx};

use crate::audio::Sound;
use crate::domain::apps::{AppFilter, app_cards};
use crate::domain::{AppCardData, LobbyAction};
use crate::state::State;
use crate::theme::{palette, space, type_};
use crate::ui::dialog::{DialogShell, cancel_button};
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

/// Which dialog is open, and the state that belongs to it alone (the step on screen, the digits
/// typed so far). Dialogs look up their data in `s.domain` by id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dialog {
    /// Opened from an app card on the Apps screen (start / connect / co-op / stop / download / update).
    AppActions {
        profile_id: String,
        app_id: String,
        step: AppStep,
    },
    /// Opened from a multi-user lobby on the Profiles screen (join with optional PIN / stop).
    LobbyActions { lobby_id: String, step: LobbyStep },
    /// PIN gate before entering a PIN-protected profile; on success navigates to its apps.
    ProfilePin { profile_id: String, pin: Vec<i64> },
    /// Settings: pick a value for one of this device's Wolf settings.
    DeviceSetting {
        setting: crate::domain::device::DeviceSetting,
    },
    /// Settings: enter the PIN a new Moonlight client shows to pair it with this server.
    /// Carries the request so a refresh of the pending list can't change what is being paired.
    PairDevice {
        request: crate::domain::pairing::PairRequest,
        pin: Vec<i64>,
    },
    /// "End session?" from the header. `failed`: the last attempt failed, so the confirmation
    /// shows an inline error and its confirm reads Retry.
    EndSession { failed: bool },
}

impl Dialog {
    /// An app's action menu, on its action list.
    pub fn app_actions(profile_id: impl Into<String>, app_id: impl Into<String>) -> Self {
        Self::AppActions {
            profile_id: profile_id.into(),
            app_id: app_id.into(),
            step: AppStep::Actions,
        }
    }

    /// A lobby's action menu, on its action list.
    pub fn lobby_actions(lobby_id: impl Into<String>) -> Self {
        Self::LobbyActions {
            lobby_id: lobby_id.into(),
            step: LobbyStep::Actions,
        }
    }

    /// The PIN gate of a protected profile, empty.
    pub fn profile_pin(profile_id: impl Into<String>) -> Self {
        Self::ProfilePin {
            profile_id: profile_id.into(),
            pin: Vec::new(),
        }
    }

    /// The pairing keypad for one Moonlight client, empty.
    pub fn pair_device(request: crate::domain::pairing::PairRequest) -> Self {
        Self::PairDevice {
            request,
            pin: Vec::new(),
        }
    }

    /// The digits of the keypad on screen, if this dialog is showing one.
    fn pin_mut(&mut self) -> Option<&mut Vec<i64>> {
        match self {
            Self::ProfilePin { pin, .. }
            | Self::PairDevice { pin, .. }
            | Self::AppActions {
                step: AppStep::CoopPin(pin),
                ..
            }
            | Self::LobbyActions {
                step: LobbyStep::LobbyPin { pin, .. } | LobbyStep::OwnerPin(pin),
                ..
            } => Some(pin),
            Self::AppActions {
                step: AppStep::Actions | AppStep::ProtectCoop,
                ..
            }
            | Self::LobbyActions {
                step: LobbyStep::Actions,
                ..
            }
            | Self::DeviceSetting { .. }
            | Self::EndSession { .. } => None,
        }
    }
}

/// Which step of an app's action menu is showing. The co-op question and keypad replace the
/// action list in the same modal, exactly like Dioxus's `PinPrompt` state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum AppStep {
    #[default]
    Actions,
    /// "Protect lobby?" asked before a co-op lobby is created.
    ProtectCoop,
    /// "Choose lobby PIN": the keypad whose digits become the new co-op lobby's PIN.
    CoopPin(Vec<i64>),
}

/// Which step of a lobby's action menu is showing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum LobbyStep {
    #[default]
    Actions,
    /// The lobby's own PIN, sent to Wolf with the action.
    LobbyPin { action: LobbyAction, pin: Vec<i64> },
    /// The owner's profile PIN, checked locally before stopping their lobby.
    OwnerPin(Vec<i64>),
}

#[derive(Default)]
pub struct DialogState {
    pub open: Option<Dialog>,
    /// Focus key that opened the dialog; restored when it closes.
    pub(crate) opener: Option<String>,
    /// Control `open` wants focused once the dialog has laid out.
    pub(crate) focus_pending: Option<String>,
}

#[cfg(test)]
impl DialogState {
    /// Digits typed into the keypad on screen; empty when no keypad is showing.
    pub fn pin(&self) -> Vec<i64> {
        let mut open = self.open.clone();
        open.as_mut()
            .and_then(Dialog::pin_mut)
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// The open app menu's step.
    pub fn app_step(&self) -> Option<&AppStep> {
        match &self.open {
            Some(Dialog::AppActions { step, .. }) => Some(step),
            _ => None,
        }
    }

    /// The open lobby menu's step.
    pub fn lobby_step(&self) -> Option<&LobbyStep> {
        match &self.open {
            Some(Dialog::LobbyActions { step, .. }) => Some(step),
            _ => None,
        }
    }

    /// Put the open app or lobby menu on `step` directly (tests that start mid-flow).
    pub fn set_app_step(&mut self, next: AppStep) {
        if let Some(Dialog::AppActions { step, .. }) = &mut self.open {
            *step = next;
        }
    }

    pub fn set_lobby_step(&mut self, next: LobbyStep) {
        if let Some(Dialog::LobbyActions { step, .. }) = &mut self.open {
            *step = next;
        }
    }
}

/// Open a dialog (replaces any open one) and move focus into it.
///
/// The currently focused key is remembered as the opener and restored by [`close`] (Rune's modal
/// layer also restores it natively when the layer unmounts).
pub fn open(s: &mut State, tx: &mut Tx, dialog: Dialog) {
    if s.dialogs.open.is_none() {
        // Rune's focus first: a pointer press focuses through Rune before the app mirrors it.
        s.dialogs.opener = tx
            .focused()
            .or_else(|| s.focus.current())
            .map(str::to_owned);
    }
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
            ..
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
        Some(Dialog::LobbyActions { lobby_id: open, .. }) if open == lobby_id
    );
    if is_the_open_one {
        close(s, tx);
    }
}

/// Key prefix of the PIN pad's digits (`<prefix>-1` … `-0`).
pub fn pin_prefix() -> &'static str {
    pin::PREFIX
}

/// A pairing attempt finished (its toast is up): close the PIN dialog it came from.
pub fn pair_complete(s: &mut State, _tx: &mut Tx) {
    if matches!(s.dialogs.open, Some(Dialog::PairDevice { .. })) {
        close_state(s);
    }
}

/// Whether the open dialog is waiting on a Wolf request. Dioxus keeps the menu mounted with a
/// busy row and refuses Cancel/Escape until the request settles.
fn busy(s: &State) -> bool {
    match &s.dialogs.open {
        Some(Dialog::AppActions {
            profile_id, app_id, ..
        }) => {
            s.domain.pending_app_action.as_ref().is_some_and(|pending| {
                pending.profile_id == *profile_id && pending.app_id == *app_id
            })
        }
        Some(Dialog::LobbyActions { lobby_id, .. }) => s
            .domain
            .pending_lobby_action
            .as_ref()
            .is_some_and(|pending| pending.lobby_id == *lobby_id),
        // The PIN is with Wolf: the dialog reports how it went before it can close.
        Some(Dialog::PairDevice { .. }) => s.domain.pairing.is_submitting(),
        // Dioxus's Cancel command only runs while the stop is not pending.
        Some(Dialog::EndSession { .. }) => s.domain.stopping_session,
        Some(Dialog::ProfilePin { .. } | Dialog::DeviceSetting { .. }) | None => false,
    }
}

/// Back out of the open dialog: Escape, gamepad B, the mouse's back button, a scrim press and
/// every Cancel button. A nested step ("Protect lobby?", a PIN prompt inside an action menu)
/// returns to the step it came from, exactly like Dioxus dismissing its nested `PinPrompt`; a
/// top-level step closes. Returns false when no dialog is open (Back then goes up a screen).
///
/// A dialog waiting on Wolf stays put (Dioxus's Cancel command is a no-op while
/// `loading_action` is set), and Back is consumed so it does not escape to the screen either.
pub fn back(s: &mut State, tx: &mut Tx) -> bool {
    if s.dialogs.open.is_none() {
        return false;
    }
    if busy(s) || app_actions::step_back(s, tx) || lobby_actions::step_back(s, tx) {
        return true;
    }
    close_state(s)
}

/// Close the open dialog whatever step it is on (a request finished, the screen changed);
/// returns false if none was open. A dialog waiting on Wolf stays open.
pub fn close(s: &mut State, _tx: &mut Tx) -> bool {
    if s.dialogs.open.is_none() {
        return false;
    }
    if busy(s) {
        return true;
    }
    close_state(s)
}

/// Unmount the dialog. Focus returns to the opener through Rune's modal layer; the remembered
/// key is mirrored here so the rest of the app sees it immediately.
pub(crate) fn close_state(s: &mut State) -> bool {
    if s.dialogs.open.take().is_none() {
        return false;
    }
    if let Some(opener) = s.dialogs.opener.take() {
        s.focus.seed(opener);
    }
    s.dialogs.focus_pending = None;
    true
}

/// Modal overlay drawn by `screens::view` above the current screen, or `None`.
pub fn view(s: &State, _cx: &mut Cx<State>) -> Option<El> {
    let dialog = s.dialogs.open.as_ref()?;
    let overlay = match dialog {
        Dialog::AppActions {
            profile_id,
            app_id,
            step,
        } => app_actions::view(s, profile_id, app_id, step),
        Dialog::LobbyActions { lobby_id, step } => lobby_actions::view(s, lobby_id, step),
        Dialog::ProfilePin { profile_id, pin } => profile_pin::view(s, profile_id, pin),
        Dialog::DeviceSetting { setting } => device_setting::view(s, *setting),
        Dialog::PairDevice { request, pin } => pair_device::view(s, request, pin),
        Dialog::EndSession { failed } => end_session::view(s, *failed),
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
        Dialog::AppActions {
            profile_id, app_id, ..
        } => app_card(s, profile_id, app_id)
            .and_then(|card| app_actions::first_enabled(s, profile_id, &card))
            .map(app_actions::focus_key),
        Dialog::LobbyActions { .. } => Some(lobby_actions::focus_key_action(LobbyAction::Join)),
        Dialog::ProfilePin { .. } | Dialog::PairDevice { .. } => Some(pin::digit_key(1)),
        Dialog::DeviceSetting { setting } => Some(device_setting::first_focus_key(s, *setting)),
        Dialog::EndSession { .. } => Some(end_session::CANCEL_KEY.to_owned()),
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

/// [`back`] as a press handler (Cancel buttons, the shell's scrim / mouse Back).
pub(crate) fn back_press(s: &mut State, tx: &mut Tx) {
    back(s, tx);
}

/// Fallback dialog when the app or lobby behind an open id disappeared (library refreshed).
pub(crate) fn unavailable(title: &str, message: &str) -> El {
    let c = palette();
    let message = rune::text(message.to_owned())
        .key("dialog-missing-message")
        .font(type_::BODY)
        .color(c.muted_foreground)
        .wrap();
    let footer = cancel_button("dialog-missing-cancel", false).on_press_tx(back_press);
    DialogShell::new("dialog", title, message)
        .footer(footer)
        .modal(back_press)
}

/// A full-width dialog action row (Dioxus `ActionDialogItem`: Ghost/Xl, left-aligned icon +
/// label). The shared Ghost surface rather than [`crate::ui::Button`] because the button
/// primitive centres its content, while an action menu reads better left-aligned.
fn action_row(
    key: impl Into<String>,
    label: &str,
    icon: rune::El,
    loading: bool,
    disabled: bool,
    autofocus: bool,
    on_press: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    use crate::ui::interactive::{Look, Ring, interactive};
    let c = palette();
    // Dioxus `Button` (Ghost/Xl): `focus-visible:outline-3 focus-visible:outline-offset-2`,
    // `focus-visible:bg-accent` and `focus-visible:border-foreground`. The border takes no layout
    // space, so the row's 64 pt height and px-4 text inset stay put.
    let mut row = interactive(
        key,
        label.to_owned(),
        Look::Ghost,
        Ring::Control,
        disabled,
        Sound::Select,
    )
    .w_full()
    .h(64.0)
    .px(space::S4)
    .items_center()
    .gap(space::S3)
    .radius(crate::theme::radius::LG)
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
    row.chain_on_press_tx(on_press)
}
