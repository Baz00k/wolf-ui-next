//! App action dialog: Start / Start Co-op / Connect / Stop / Check for Update / Download.
//!
//! Port of `crates/wolf-ui/src/components/app_action_dialog.rs`. The co-op PIN question and the
//! keypad replace the action list inside the same modal (Dioxus's `PinPrompt` signal).
//!
//! Matching Dioxus means the card is just title + "Select action" + one row per action + Cancel:
//! no cover, badge or runner line (the Dioxus `AppActionDialog` has none). A running action shows
//! its row's spinner, disables every other row and holds the menu open until Wolf answers.

use rune::{Cx, El, Tx, col, row, text, tok::TextStyle};

use crate::domain::apps::{app_actions, docker_image};
use crate::domain::{AppAction, AppCardData};
use crate::state::State;
use crate::theme::{palette, space, type_};
use crate::ui::dialog::{WIDTH_LG, cancel_button, dialog_with_footer_sized};
use crate::ui::icon::{Icon, icon};
use crate::ui::{Button, ButtonSize, ButtonVariant};

use super::{
    DialogStep, PinStep, action_row, app_card, close, icon_coop, icon_ready, icon_stop,
    icon_update, pin,
};

/// Dioxus `text-base font-medium leading-7` on the "Protect lobby?" copy.
const PROTECT_BODY: TextStyle = TextStyle::new(16.0, 500.0).lh(28.0);

pub(super) fn view(s: &State, _cx: &mut Cx<State>, profile_id: &str, app_id: &str) -> El {
    let Some(card) = app_card(s, profile_id, app_id) else {
        return super::unavailable(
            "App unavailable",
            "This app is no longer in the library. Close this dialog and refresh.",
        );
    };
    match s.dialogs.step {
        DialogStep::ProtectCoop => protect(s, profile_id, &card),
        DialogStep::Pin(PinStep::Coop) => coop_pin(s),
        _ => action_list(s, profile_id, &card),
    }
}

/// The app's action list.
fn action_list(s: &State, profile_id: &str, card: &AppCardData) -> El {
    let actions = app_actions(card);
    let pending = pending(s, profile_id, &card.id);
    let pulling = pulling(s, card);
    let disabled = |action: AppAction| pending.is_some() || (pulling && action.is_pull());
    let loading = |action: AppAction| pending == Some(action) || (pulling && action.is_pull());
    let first = first_enabled(s, profile_id, card);

    let mut body = col().key("dialog-app-actions").w_full().gap(space::S3);
    for action in actions {
        body = body.child(action_button(
            profile_id,
            card,
            action,
            loading(action),
            disabled(action),
            first == Some(action),
        ));
    }

    let footer = cancel_button("dialog/app/cancel", pending.is_some(), super::dismiss);

    dialog_with_footer_sized(
        "dialog",
        card.title.clone(),
        Some("Select action".to_string()),
        WIDTH_LG,
        [space::S4, space::S4],
        |s: &mut State, _tx: &mut Tx| super::dismiss(s),
        body,
        Some(footer),
    )
}

fn action_button(
    profile_id: &str,
    card: &AppCardData,
    action: AppAction,
    loading: bool,
    disabled: bool,
    autofocus: bool,
) -> El {
    let profile_id = profile_id.to_string();
    let card = card.clone();
    action_row(
        focus_key(action),
        action.label(),
        action_icon(action),
        loading,
        disabled,
        autofocus,
        move |s: &mut State, tx: &mut Tx| start(s, tx, &profile_id, &card, action),
    )
}

/// Press an action. Co-op branches to the PIN question first; everything else runs now.
fn start(s: &mut State, tx: &mut Tx, profile_id: &str, card: &AppCardData, action: AppAction) {
    if s.domain.pending_app_action.is_some() {
        return;
    }
    if action == AppAction::StartCoop {
        s.dialogs.step = DialogStep::ProtectCoop;
        pin::clear(s);
        crate::focus::request(s, tx, "dialog/protect/no");
        return;
    }
    run(s, tx, profile_id, card, action, None);
}

fn run(
    s: &mut State,
    tx: &mut Tx,
    profile_id: &str,
    card: &AppCardData,
    action: AppAction,
    pin: Option<Vec<i64>>,
) {
    s.dialogs.step = DialogStep::Actions;
    crate::domain::run_app_action(s, profile_id.to_string(), card.clone(), action, pin);
    // A pull runs in the background and dismisses the menu at once (Dioxus does the same); a
    // lobby request keeps the dialog open with its busy row until Wolf answers.
    if action.is_pull() {
        close(s, tx);
    }
}

/// "Protect lobby?" before creating a co-op lobby.
fn protect(_s: &State, profile_id: &str, card: &AppCardData) -> El {
    let c = palette();
    let no_pin = {
        let profile_id = profile_id.to_string();
        let card = card.clone();
        Button::new("No PIN")
            .key("dialog/protect/no")
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Xl)
            .grow()
            .autofocus(true)
            .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                run(s, tx, &profile_id, &card, AppAction::StartCoop, None);
            })
    };
    let add_pin = Button::new("Add PIN")
        .key("dialog/protect/add")
        .size(ButtonSize::Xl)
        .grow()
        .content(action_content(
            icon(Icon::LockClosed, 20.0, c.primary_foreground),
            "Add PIN",
            c.primary_foreground,
        ))
        .on_press_tx(|s: &mut State, tx: &mut Tx| {
            s.dialogs.step = DialogStep::Pin(PinStep::Coop);
            pin::clear(s);
            crate::focus::request(s, tx, pin::digit_key(1));
        });
    let footer = row()
        .key("dialog-protect-footer")
        .w_full()
        .gap(space::S3)
        .child(no_pin)
        .child(add_pin);

    dialog_with_footer_sized(
        "dialog",
        "Protect lobby?",
        None,
        WIDTH_LG,
        [space::S8, space::S6],
        back_to_actions_tx,
        text("Add a PIN so other players must enter it before joining this co-op lobby.")
            .key("dialog-protect-copy")
            .font(PROTECT_BODY)
            .color(c.muted_foreground)
            .wrap(),
        Some(footer),
    )
}

/// The co-op lobby PIN keypad ("Choose lobby PIN").
fn coop_pin(s: &State) -> El {
    let footer = pin::buttons(s, "Create", back_to_protect_tx, super::submit_pin);
    pin::pin_dialog(
        "Choose lobby PIN",
        Some("Players need this PIN to join".to_string()),
        back_to_protect_tx,
        pin::body(s),
        footer,
    )
}

/// Leave the "Protect lobby?" question and show the action list again.
fn back_to_actions(s: &mut State) {
    s.dialogs.step = DialogStep::Actions;
    pin::clear(s);
}

fn back_to_actions_tx(s: &mut State, tx: &mut Tx) {
    back_to_actions(s);
    crate::focus::request(s, tx, "dialog/app/start");
}

/// Cancelling the keypad returns to the "Protect lobby?" question, as Dioxus does for a
/// `StartCoop` prompt (`PinPrompt::ProtectCoop`).
fn back_to_protect_tx(s: &mut State, tx: &mut Tx) {
    s.dialogs.step = DialogStep::ProtectCoop;
    pin::clear(s);
    crate::focus::request(s, tx, "dialog/protect/no");
}

pub(super) fn focus_key(action: AppAction) -> String {
    let action = match action {
        AppAction::Start => "start",
        AppAction::Connect => "connect",
        AppAction::StartCoop => "coop",
        AppAction::Stop => "stop",
        AppAction::CheckUpdate => "update",
        AppAction::Download => "download",
    };
    format!("dialog/app/{action}")
}

/// The action `open` should focus: the first one that is not disabled.
pub(super) fn first_enabled(s: &State, profile_id: &str, card: &AppCardData) -> Option<AppAction> {
    let pending = pending(s, profile_id, &card.id);
    let pulling = pulling(s, card);
    app_actions(card)
        .into_iter()
        .find(|action| pending != Some(*action) && !(pulling && action.is_pull()))
}

fn pending(s: &State, profile_id: &str, app_id: &str) -> Option<AppAction> {
    s.domain
        .pending_app_action
        .as_ref()
        .filter(|pending| pending.profile_id == profile_id && pending.app_id == app_id)
        .map(|pending| pending.action)
}

fn pulling(s: &State, card: &AppCardData) -> bool {
    docker_image(&card.source).is_some_and(|image| s.domain.is_pulling(image))
}

fn action_icon(action: AppAction) -> El {
    let (mark, color) = match action {
        AppAction::Start | AppAction::Connect => (Icon::Play, icon_ready()),
        AppAction::StartCoop => (Icon::UserGroup, icon_coop()),
        AppAction::Stop => (Icon::Stop, icon_stop()),
        AppAction::CheckUpdate => (Icon::Refresh, icon_update()),
        AppAction::Download => (Icon::Download, icon_update()),
    };
    icon(mark, 20.0, color)
}

fn action_content(icon: El, label: &str, color: rune::Color) -> El {
    row()
        .key("content")
        .items_center()
        .gap(space::S3)
        .child(icon)
        .child(
            text(label.to_owned())
                .key("label")
                .font(type_::BUTTON_XL)
                .color(color)
                .a11y_hidden(),
        )
}
