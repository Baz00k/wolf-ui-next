//! Lobby action dialog: join (with the lobby PIN) or stop (with the lobby PIN or the owner's
//! profile PIN). Port of `crates/wolf-ui/src/components/lobby_action_dialog.rs`.
//!
//! Dioxus renders only the two action rows; requests keep the menu open with a busy row until
//! Wolf answers, then the completion closes it. Cancelling a PIN prompt returns to the action
//! list (where the request started), not out of the dialog.

use rune::{El, Tx, col};
use wolf_api::lobbies::Lobby;

use crate::domain::LobbyAction;
use crate::state::State;
use crate::theme::{palette, space};
use crate::ui::dialog::{DialogShell, cancel_button};
use crate::ui::icon::{Icon, icon};

use super::{Dialog, LobbyStep, RowState, action_row, back_press, lobby, pin};
use crate::ui::interactive::Confirm;

pub(super) fn view(s: &State, lobby_id: &str, step: &LobbyStep) -> El {
    let Some(lobby) = lobby(s, lobby_id) else {
        return super::unavailable(
            "Lobby unavailable",
            "This lobby is no longer running. Close this dialog and refresh.",
        );
    };
    match step {
        LobbyStep::Actions => action_list(s, lobby),
        LobbyStep::LobbyPin { action, pin } => lobby_pin(*action, pin),
        LobbyStep::OwnerPin(pin) => owner_pin(pin),
    }
}

fn action_list(s: &State, lobby: &Lobby) -> El {
    let pending = s
        .domain
        .pending_lobby_action
        .as_ref()
        .filter(|pending| pending.lobby_id == lobby.id)
        .map(|pending| pending.action);
    let disabled = pending.is_some();

    let join = {
        let lobby_id = lobby.id.clone();
        action_row(
            focus_key_action(LobbyAction::Join),
            LobbyAction::Join.submit_label(),
            Confirm::Name,
            action_icon(LobbyAction::Join),
            RowState {
                loading: pending == Some(LobbyAction::Join),
                disabled,
                autofocus: true,
            },
            move |s: &mut State, tx: &mut Tx| request(s, tx, &lobby_id, LobbyAction::Join),
        )
    };
    let stop = {
        let lobby_id = lobby.id.clone();
        action_row(
            focus_key_action(LobbyAction::Stop),
            LobbyAction::Stop.submit_label(),
            Confirm::Name,
            action_icon(LobbyAction::Stop),
            RowState {
                loading: pending == Some(LobbyAction::Stop),
                disabled,
                autofocus: false,
            },
            move |s: &mut State, tx: &mut Tx| request(s, tx, &lobby_id, LobbyAction::Stop),
        )
    };
    let body = col()
        .key("dialog-lobby-actions")
        .w_full()
        .gap(space::S3)
        .child(join)
        .child(stop);
    let footer = cancel_button("dialog/lobby/cancel", disabled).on_press_tx(back_press);

    DialogShell::new("dialog", lobby.name.clone(), body)
        .description("Select lobby action")
        .footer(footer)
        .modal(back_press)
}

fn set_step(s: &mut State, next: LobbyStep) {
    if let Some(Dialog::LobbyActions { step, .. }) = &mut s.dialogs.open {
        *step = next;
    }
}

/// Join/stop, asking for a PIN first when the flow needs one.
fn request(s: &mut State, tx: &mut Tx, lobby_id: &str, action: LobbyAction) {
    let Some(lobby) = lobby(s, lobby_id) else {
        return;
    };
    let step = if lobby.pin_required {
        LobbyStep::LobbyPin {
            action,
            pin: Vec::new(),
        }
    } else if action == LobbyAction::Stop
        && s.domain.profile_pin(&lobby.started_by_profile_id).is_some()
    {
        LobbyStep::OwnerPin(Vec::new())
    } else {
        LobbyStep::Actions
    };
    if step != LobbyStep::Actions {
        set_step(s, step);
        crate::focus::request(s, tx, pin::digit_key(1));
        return;
    }
    match action {
        LobbyAction::Join => crate::domain::join_lobby(s, lobby_id.to_owned(), None),
        LobbyAction::Stop => crate::domain::stop_lobby(s, lobby_id.to_owned(), None),
    }
    // Keep the menu mounted with its busy row; the domain completion closes it.
}

fn lobby_pin(action: LobbyAction, digits: &[i64]) -> El {
    let footer = pin::buttons(digits, action.submit_label(), submit_pin);
    pin::pin_dialog(
        "Lobby PIN required",
        action.pin_description(),
        pin::body(digits.len()),
        footer,
    )
}

fn owner_pin(digits: &[i64]) -> El {
    let footer = pin::buttons(digits, "Stop", submit_pin);
    pin::pin_dialog(
        "PIN required",
        "Enter the profile PIN to stop it",
        pin::body(digits.len()),
        footer,
    )
}

/// Submit the PIN step on screen. Either way the menu returns to its action list: with the
/// action's busy row while Wolf answers (the completion closes it), or, after a wrong owner PIN,
/// with Stop focused and an error toast, as Dioxus dismisses the prompt.
fn submit_pin(s: &mut State, tx: &mut Tx) {
    let Some(Dialog::LobbyActions { lobby_id, step }) = &s.dialogs.open else {
        return;
    };
    let lobby_id = lobby_id.clone();
    match step.clone() {
        LobbyStep::Actions => {}
        LobbyStep::LobbyPin { pin, .. } | LobbyStep::OwnerPin(pin) if pin.is_empty() => {}
        LobbyStep::LobbyPin { action, pin } => {
            set_step(s, LobbyStep::Actions);
            match action {
                LobbyAction::Join => crate::domain::join_lobby(s, lobby_id, Some(pin)),
                LobbyAction::Stop => crate::domain::stop_lobby(s, lobby_id, Some(pin)),
            }
        }
        LobbyStep::OwnerPin(pin) => {
            set_step(s, LobbyStep::Actions);
            let expected = lobby(s, &lobby_id)
                .and_then(|lobby| s.domain.profile_pin(&lobby.started_by_profile_id));
            if crate::domain::app_actions::profile_pin_matches(expected.as_ref(), &pin) {
                crate::domain::stop_lobby(s, lobby_id, None);
            } else {
                s.toasts.push(
                    tx,
                    crate::ui::toast::ToastKind::Error,
                    crate::domain::app_actions::INCORRECT_PIN_MESSAGE,
                    None,
                );
                crate::focus::request(s, tx, focus_key_action(LobbyAction::Stop));
            }
        }
    }
}

/// Back from a PIN prompt to the action list, focusing the action the prompt belongs to. False
/// on the action list itself (Back then closes the menu).
pub(super) fn step_back(s: &mut State, tx: &mut Tx) -> bool {
    let Some(Dialog::LobbyActions { step, .. }) = &mut s.dialogs.open else {
        return false;
    };
    let action = match step {
        LobbyStep::Actions => return false,
        LobbyStep::LobbyPin { action, .. } => *action,
        LobbyStep::OwnerPin(_) => LobbyAction::Stop,
    };
    *step = LobbyStep::Actions;
    crate::focus::request(s, tx, focus_key_action(action));
    true
}

pub(super) fn focus_key_action(action: LobbyAction) -> String {
    let action = match action {
        LobbyAction::Join => "join",
        LobbyAction::Stop => "stop",
    };
    format!("dialog/lobby/{action}")
}

fn action_icon(action: LobbyAction) -> El {
    let (mark, color) = match action {
        LobbyAction::Join => (Icon::Play, palette().success_dot),
        LobbyAction::Stop => (Icon::Stop, palette().error_text),
    };
    icon(mark, 20.0, color)
}
