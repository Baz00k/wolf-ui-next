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
pub mod pair_device;
mod pin;
mod profile_pin;
pub mod scene;
#[cfg(test)]
mod tests;

use rune::{Cx, El, Tx};

use crate::audio::Sound;
use crate::domain::apps::{AppFilter, app_cards};
use crate::domain::{AppAction, AppCardData, LobbyAction};
use crate::state::{Screen, State};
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
    /// Settings: enter the PIN a new Moonlight client shows to pair it with this server.
    /// Carries the request so a refresh of the pending list can't change what is being paired.
    PairDevice {
        request: crate::domain::pairing::PairRequest,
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
        // The PIN is with Wolf: the dialog reports how it went before it can close.
        Some(Dialog::PairDevice { .. }) => s.domain.pairing.is_submitting(),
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
        Dialog::PairDevice { request } => pair_device::view(s, cx, request),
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
        Dialog::ProfilePin { .. } | Dialog::PairDevice { .. } => Some(pin::digit_key(1)),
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
    if let Some(Dialog::PairDevice { request }) = &s.dialogs.open {
        // The digits stay on screen while Wolf checks them.
        let request = request.clone();
        pair_device::submit(s, tx, request);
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
                    tx,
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
                    tx,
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
    let message = rune::text(message.to_owned())
        .key("dialog-missing-message")
        .font(type_::BODY)
        .color(c.muted_foreground)
        .wrap();
    let footer = cancel_button("dialog-missing-cancel", false)
        .on_press_tx(|s: &mut State, _tx: &mut Tx| dismiss(s));
    DialogShell::new("dialog", title, message)
        .footer(footer)
        .modal(|s: &mut State, _tx: &mut Tx| dismiss(s))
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
