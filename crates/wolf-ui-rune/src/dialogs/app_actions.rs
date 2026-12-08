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
            lock_glyph(c.primary_foreground, 20.0),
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
    let (path, color) = match action {
        AppAction::Start | AppAction::Connect => (PLAY, icon_ready()),
        AppAction::StartCoop => (GROUP, icon_coop()),
        AppAction::Stop => (STOP, icon_stop()),
        AppAction::CheckUpdate => (REFRESH, icon_update()),
        AppAction::Download => (DOWNLOAD, icon_update()),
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

/// Material `lock` glyph on a 24×24 view box, the Dioxus `HiLockClosed` stand-in.
fn lock_glyph(color: rune::Color, size: f32) -> El {
    rune::el().key("lock").size(size, size).a11y_hidden().child(
        rune::el()
            .key("glyph")
            .size(size, size)
            .a11y_hidden()
            .shape(rune::Shape::new().view_box(24.0, 24.0).fill_svg(
                "M18 8h-1V6c0-2.76-2.24-5-5-5S7 3.24 7 6v2H6c-1.1 0-2 .9-2 2v10c0 1.1.9 2 2 2h12c1.1 0 2-.9 2-2V10c0-1.1-.9-2-2-2zm-6 9c-1.1 0-2-.9-2-2s.9-2 2-2 2 .9 2 2-.9 2-2 2zm3.1-9H8.9V6c0-1.71 1.39-3.1 3.1-3.1s3.1 1.39 3.1 3.1v2z",
                color,
            )),
    )
}

// Material Design filled glyphs on a 24×24 view box.
const PLAY: &str = "M8 5v14l11-7z";
const GROUP: &str = "M16 11c1.66 0 2.99-1.34 2.99-3S17.66 5 16 5s-3 1.34-3 3 1.34 3 3 3zm-8 0c1.66 0 2.99-1.34 2.99-3S9.66 5 8 5 5 6.34 5 8s1.34 3 3 3zm0 2c-2.33 0-7 1.17-7 3.5V19h14v-2.5c0-2.33-4.67-3.5-7-3.5zm8 0c-.29 0-.62.02-.97.05 1.16.84 1.97 1.97 1.97 3.45V19h6v-2.5c0-2.33-4.67-3.5-7-3.5z";
const STOP: &str = "M6 6h12v12H6z";
const REFRESH: &str = "M17.65 6.35A7.95 7.95 0 0 0 12 4a8 8 0 1 0 7.73 10h-2.08A6 6 0 1 1 12 6c1.66 0 3.14.69 4.22 1.78L13 11h7V4l-2.35 2.35z";
const DOWNLOAD: &str = "M19 9h-4V3H9v6H5l7 7 7-7zM5 18v2h14v-2H5z";
