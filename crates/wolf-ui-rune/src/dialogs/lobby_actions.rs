//! Lobby action dialog: join (with the lobby PIN) or stop (with the lobby PIN or the owner's
//! profile PIN). Port of `crates/wolf-ui/src/components/lobby_action_dialog.rs`.

use rune::{Cx, El, Tx, col, row};
use wolf_api::lobbies::Lobby;

use crate::domain::LobbyAction;
use crate::state::State;
use crate::theme::{palette, space};
use crate::ui::{BadgeVariant, Button, ButtonSize, ButtonVariant, badge, dialog_with_footer};

use super::{DialogStep, PinStep, action_row, lobby, pin};

pub(super) fn view(s: &State, _cx: &mut Cx<State>, lobby_id: &str) -> El {
    let Some(lobby) = lobby(s, lobby_id) else {
        return super::unavailable(
            "Lobby unavailable",
            "This lobby is no longer running. Close this dialog and refresh.",
        );
    };
    match s.dialogs.step {
        DialogStep::Pin(PinStep::Lobby(action)) => lobby_pin(s, action),
        DialogStep::Pin(PinStep::Owner) => owner_pin(s),
        _ => action_list(s, &lobby),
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
    let first = if pending == Some(LobbyAction::Join) {
        LobbyAction::Stop
    } else {
        LobbyAction::Join
    };

    let mut info = row()
        .key("dialog-lobby-info")
        .w_full()
        .items_center()
        .gap(space::S3)
        .child(badge(
            BadgeVariant::Success,
            format!("{} connected", lobby.connected_sessions.len()),
        ));
    if lobby.pin_required {
        info = info.child(badge(BadgeVariant::Warning, "PIN"));
    }

    let join = {
        let lobby = lobby.clone();
        action_row(
            focus_key_action(LobbyAction::Join),
            LobbyAction::Join.submit_label(),
            action_icon(LobbyAction::Join),
            pending == Some(LobbyAction::Join),
            disabled,
            first == LobbyAction::Join,
            move |s: &mut State, tx: &mut Tx| request(s, tx, &lobby, LobbyAction::Join),
        )
    };
    let stop = {
        let lobby = lobby.clone();
        action_row(
            focus_key_action(LobbyAction::Stop),
            LobbyAction::Stop.submit_label(),
            action_icon(LobbyAction::Stop),
            pending == Some(LobbyAction::Stop),
            disabled,
            first == LobbyAction::Stop,
            move |s: &mut State, tx: &mut Tx| request(s, tx, &lobby, LobbyAction::Stop),
        )
    };
    let body = col()
        .key("dialog-lobby-actions")
        .w_full()
        .gap(space::S3)
        .child(info)
        .child(join)
        .child(stop);
    let footer = Button::new("Cancel")
        .key("dialog/lobby/cancel")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Xl)
        .grow()
        .on_press(|s: &mut State| {
            super::close_state(s);
        });

    dialog_with_footer(
        "dialog",
        lobby.name.clone(),
        Some("Select lobby action".to_string()),
        super::dismiss,
        body,
        Some(footer),
    )
}

/// Join/stop, asking for a PIN first when the flow needs one.
fn request(s: &mut State, tx: &mut Tx, lobby: &Lobby, action: LobbyAction) {
    if lobby.pin_required {
        s.dialogs.step = DialogStep::Pin(PinStep::Lobby(action));
        pin::clear(s);
        tx.focus(pin::digit_key(1), true);
        return;
    }
    if action == LobbyAction::Stop && s.domain.profile_pin(&lobby.started_by_profile_id).is_some() {
        s.dialogs.step = DialogStep::Pin(PinStep::Owner);
        pin::clear(s);
        tx.focus(pin::digit_key(1), true);
        return;
    }
    match action {
        LobbyAction::Join => crate::domain::join_lobby(s, lobby.id.clone(), None),
        LobbyAction::Stop => crate::domain::stop_lobby(s, lobby.id.clone(), None),
    }
    super::close(s, tx);
}

fn lobby_pin(s: &State, action: LobbyAction) -> El {
    let footer = pin::buttons(
        s,
        action.submit_label(),
        back_to_actions_tx,
        super::submit_pin,
    );
    pin::pin_dialog(
        "Lobby PIN required",
        Some(action.pin_description().to_string()),
        back_to_actions,
        pin::body(s),
        footer,
    )
}

fn owner_pin(s: &State) -> El {
    let footer = pin::buttons(s, "Stop", back_to_actions_tx, super::submit_pin);
    pin::pin_dialog(
        "PIN required",
        Some("Enter the profile PIN to stop it".to_string()),
        back_to_actions,
        pin::body(s),
        footer,
    )
}

fn back_to_actions(s: &mut State) {
    s.dialogs.step = DialogStep::Actions;
    pin::clear(s);
}

fn back_to_actions_tx(s: &mut State, tx: &mut Tx) {
    back_to_actions(s);
    tx.focus(focus_key_action(LobbyAction::Join), true);
}

/// The action `open` should focus.
pub(super) fn focus_key(s: &State, lobby_id: &str) -> String {
    let pending_join = s
        .domain
        .pending_lobby_action
        .as_ref()
        .is_some_and(|pending| pending.lobby_id == lobby_id && pending.action == LobbyAction::Join);
    focus_key_action(if pending_join {
        LobbyAction::Stop
    } else {
        LobbyAction::Join
    })
}

fn focus_key_action(action: LobbyAction) -> String {
    let action = match action {
        LobbyAction::Join => "join",
        LobbyAction::Stop => "stop",
    };
    format!("dialog/lobby/{action}")
}

fn action_icon(action: LobbyAction) -> El {
    let c = palette();
    let (path, color) = match action {
        LobbyAction::Join => (PLAY, c.success),
        LobbyAction::Stop => (STOP, c.destructive),
    };
    rune::el().key("icon").size(20.0, 20.0).a11y_hidden().child(
        rune::el()
            .key("glyph")
            .size(20.0, 20.0)
            .a11y_hidden()
            .shape(
                rune::Shape::new()
                    .view_box(24.0, 24.0)
                    .fill_svg(path, color),
            ),
    )
}

const PLAY: &str = "M8 5v14l11-7z";
const STOP: &str = "M6 6h12v12H6z";
