//! App action dialog: Start / Start Co-op / Connect / Stop / Check for Update / Download.
//!
//! Port of `crates/wolf-ui/src/components/app_action_dialog.rs`. The co-op PIN question and the
//! keypad replace the action list inside the same modal (Dioxus's `PinPrompt` signal).
//!
//! Matching Dioxus means the card is just title + "Select action" + one row per action + Cancel:
//! no cover, badge or runner line (the Dioxus `AppActionDialog` has none). A running action shows
//! its row's spinner, disables every other row and holds the menu open until Wolf answers.

use rune::{El, Tx, col, row, text, tok::TextStyle};

use crate::domain::apps::{app_actions, docker_image};
use crate::domain::{AppAction, AppCardData};
use crate::state::State;
use crate::theme::{palette, space};
use crate::ui::dialog::{BODY_PAD_WIDE, DialogShell, cancel_button, icon_label};
use crate::ui::icon::{Icon, icon};
use crate::ui::{Button, ButtonSize, ButtonVariant};

use super::{AppStep, Dialog, RowState, action_row, app_card, back_press, close, pin};
use crate::ui::interactive::Confirm;

/// "No PIN": where "Protect lobby?" opens, and where its keypad backs out to.
const PROTECT_NO: &str = "dialog/protect/no";

/// Dioxus `text-base font-medium leading-7` on the "Protect lobby?" copy.
const PROTECT_BODY: TextStyle = TextStyle::new(16.0, 500.0).lh(28.0);

pub(super) fn view(s: &State, profile_id: &str, app_id: &str, step: &AppStep) -> El {
    let Some(card) = app_card(s, profile_id, app_id) else {
        return super::unavailable(
            "App unavailable",
            "This app is no longer in the library. Close this dialog and refresh.",
        );
    };
    match step {
        AppStep::Actions => action_list(s, profile_id, &card),
        AppStep::ProtectCoop => protect(),
        AppStep::CoopPin(digits) => coop_pin(digits),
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
        body = body.child(action_row(
            focus_key(action),
            action.label(),
            Confirm::Name,
            action_icon(action),
            RowState {
                loading: loading(action),
                disabled: disabled(action),
                autofocus: first == Some(action),
            },
            move |s: &mut State, tx: &mut Tx| press(s, tx, action),
        ));
    }

    let footer = cancel_button("dialog/app/cancel", pending.is_some()).on_press_tx(back_press);

    DialogShell::new("dialog", card.title.clone(), body)
        .description("Select action")
        .footer(footer)
        .modal(back_press)
}

/// The open menu's profile and app card, looked up when a control is pressed.
fn open_card(s: &State) -> Option<(String, AppCardData)> {
    let Some(Dialog::AppActions {
        profile_id, app_id, ..
    }) = &s.dialogs.open
    else {
        return None;
    };
    Some((profile_id.clone(), app_card(s, profile_id, app_id)?))
}

fn set_step(s: &mut State, next: AppStep) {
    if let Some(Dialog::AppActions { step, .. }) = &mut s.dialogs.open {
        *step = next;
    }
}

/// Press an action. Co-op branches to the PIN question first; everything else runs now.
fn press(s: &mut State, tx: &mut Tx, action: AppAction) {
    if s.domain.pending_app_action.is_some() {
        return;
    }
    if action == AppAction::StartCoop {
        set_step(s, AppStep::ProtectCoop);
        crate::focus::request(s, tx, PROTECT_NO);
        return;
    }
    run(s, tx, action, None);
}

fn run(s: &mut State, tx: &mut Tx, action: AppAction, pin: Option<Vec<i64>>) {
    let Some((profile_id, card)) = open_card(s) else {
        close(s, tx);
        return;
    };
    set_step(s, AppStep::Actions);
    crate::domain::run_app_action(s, profile_id, card, action, pin);
    // A pull runs in the background and dismisses the menu at once (Dioxus does the same); a
    // lobby request keeps the dialog open with its busy row until Wolf answers.
    if action.is_pull() {
        close(s, tx);
    }
}

/// Create: start the co-op lobby with the entered PIN.
fn submit_coop_pin(s: &mut State, tx: &mut Tx) {
    let Some(Dialog::AppActions {
        step: AppStep::CoopPin(digits),
        ..
    }) = &s.dialogs.open
    else {
        return;
    };
    if digits.is_empty() {
        return;
    }
    let digits = digits.clone();
    run(s, tx, AppAction::StartCoop, Some(digits));
}

/// "Protect lobby?" before creating a co-op lobby.
fn protect() -> El {
    let c = palette();
    let no_pin = Button::new("No PIN")
        .key(PROTECT_NO)
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Xl)
        .grow()
        .autofocus(true)
        .on_press_tx(|s: &mut State, tx: &mut Tx| run(s, tx, AppAction::StartCoop, None));
    let add_pin = Button::new("Add PIN")
        .key("dialog/protect/add")
        .size(ButtonSize::Xl)
        .grow()
        .content(icon_label(
            icon(Icon::LockClosed, 20.0, c.primary_foreground),
            "Add PIN",
            c.primary_foreground,
        ))
        .on_press_tx(|s: &mut State, tx: &mut Tx| {
            set_step(s, AppStep::CoopPin(Vec::new()));
            crate::focus::request(s, tx, pin::digit_key(1));
        });
    let footer = row()
        .key("dialog-protect-footer")
        .w_full()
        .gap(space::S3)
        .child(no_pin)
        .child(add_pin);

    let copy = text("Add a PIN so other players must enter it before joining this co-op lobby.")
        .key("dialog-protect-copy")
        .font(PROTECT_BODY)
        .color(c.muted_foreground)
        .wrap();
    DialogShell::new("dialog", "Protect lobby?", copy)
        .body_pad(BODY_PAD_WIDE)
        .footer(footer)
        .modal(back_press)
}

/// The co-op lobby PIN keypad ("Choose lobby PIN").
fn coop_pin(digits: &[i64]) -> El {
    let footer = pin::buttons(digits, "Create", submit_coop_pin);
    pin::pin_dialog(
        "Choose lobby PIN",
        "Players need this PIN to join",
        pin::body(digits.len()),
        footer,
    )
}

/// Back one step inside the menu: keypad → "Protect lobby?" → action list. False on the action
/// list itself (Back then closes the menu).
pub(super) fn step_back(s: &mut State, tx: &mut Tx) -> bool {
    let Some(Dialog::AppActions { step, .. }) = &mut s.dialogs.open else {
        return false;
    };
    match step {
        AppStep::Actions => false,
        // Dioxus returns a `StartCoop` keypad to its `PinPrompt::ProtectCoop` question.
        AppStep::CoopPin(_) => {
            *step = AppStep::ProtectCoop;
            crate::focus::request(s, tx, PROTECT_NO);
            true
        }
        AppStep::ProtectCoop => {
            *step = AppStep::Actions;
            if let Some(key) = protect_return_focus(s) {
                crate::focus::request(s, tx, key);
            }
            true
        }
    }
}

/// Leaving "Protect lobby?" focuses the Start Co-op row the player pressed, or the first enabled
/// action when the app changed underneath (it started playing, say, and has no co-op row).
fn protect_return_focus(s: &State) -> Option<String> {
    let (profile_id, card) = open_card(s)?;
    if app_actions(&card).contains(&AppAction::StartCoop) {
        return Some(focus_key(AppAction::StartCoop));
    }
    first_enabled(s, &profile_id, &card).map(focus_key)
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
    // Dioxus `text-emerald-400`, `text-blue-400`, `text-red-400`, `text-yellow-300`.
    let c = palette();
    let (mark, color) = match action {
        AppAction::Start | AppAction::Connect => (Icon::Play, c.success_dot),
        AppAction::StartCoop => (Icon::UserGroup, c.info_text),
        AppAction::Stop => (Icon::Stop, c.error_text),
        AppAction::CheckUpdate => (Icon::Refresh, c.warning_text),
        AppAction::Download => (Icon::Download, c.warning_text),
    };
    icon(mark, 20.0, color)
}
