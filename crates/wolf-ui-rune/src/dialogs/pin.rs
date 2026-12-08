//! The PIN keypad, its masked display and its keyboard entry, shared by every PIN step
//! (`crates/wolf-ui/src/components/pin_dialog.rs` + `primitives/numpad.rs`).
//!
//! Keys are `<prefix>-1` … `<prefix>-0`, `<prefix>-backspace`, `<prefix>-clear`. One dialog is
//! open at a time, so the prefix is a constant and tests/scenes can target digits by key.

use rune::{Color, El, Key, KeyEvent, Tx, col, row, text};

use crate::state::State;
use crate::theme::{palette, radius, space, type_};
use crate::ui::{Button, ButtonSize, ButtonVariant, dialog_panel, numpad};

/// Dioxus `MAX_PIN_DIGITS`.
pub const MAX_PIN_DIGITS: usize = 8;
pub const PREFIX: &str = "dialog-pin";

pub(super) fn digit_key(digit: i64) -> String {
    format!("{PREFIX}-{digit}")
}

pub(super) fn push_digit(s: &mut State, digit: i64) {
    if !(0..=9).contains(&digit) {
        return;
    }
    if s.dialogs.pin.len() < MAX_PIN_DIGITS {
        s.dialogs.pin.push(digit);
    }
    s.dialogs.error = None;
}

pub(super) fn backspace(s: &mut State) {
    s.dialogs.pin.pop();
    s.dialogs.error = None;
}

pub(super) fn clear(s: &mut State) {
    s.dialogs.pin.clear();
    s.dialogs.error = None;
}

/// Keyboard digits and Backspace while the PIN dialog holds focus. Space/Enter stay the focused
/// control's press, and Escape stays the modal's dismissal.
pub(super) fn on_key(s: &mut State, ev: &KeyEvent, _tx: &mut Tx) -> bool {
    match &ev.key {
        Key::Text(value) => {
            let mut chars = value.chars();
            let digit = chars.next().and_then(|c| c.to_digit(10)).map(i64::from);
            match digit {
                Some(digit) if chars.next().is_none() => {
                    push_digit(s, digit);
                    true
                }
                _ => false,
            }
        }
        Key::Backspace => {
            backspace(s);
            true
        }
        _ => false,
    }
}

/// Masked dots, digit count and the input hint.
pub(super) fn body(s: &State) -> El {
    let c = palette();
    let mut body = col()
        .key("dialog-pin-body")
        .w_full()
        .gap(space::S5)
        .items_center()
        .child(display(s.dialogs.pin.len()));
    if let Some(error) = &s.dialogs.error {
        body = body.child(
            rune::el()
                .key("dialog-pin-error")
                .role("alert")
                .w_full()
                .center()
                .radius(radius::MD)
                .border(1.0, c.destructive.alpha(0.5))
                .fill(c.destructive.alpha(0.12))
                .px(space::S3)
                .py(space::S2)
                .child(
                    text(error.clone())
                        .key("text")
                        .font(type_::BODY_SM)
                        .color(c.foreground)
                        .wrap(),
                ),
        );
    }
    body.child(numpad(
        PREFIX,
        |s: &mut State, digit: i64| push_digit(s, digit),
        |s: &mut State| backspace(s),
        |s: &mut State| clear(s),
    ))
}

fn display(len: usize) -> El {
    let c = palette();
    let mut dots = row()
        .key("dots")
        .justify_center()
        .items_center()
        .gap(space::S3);
    for index in 0..MAX_PIN_DIGITS {
        let filled = index < len;
        dots = dots.child(
            rune::el()
                .key(format!("dot-{index}"))
                .size(12.0, 12.0)
                .radius(radius::FULL)
                .fill(if filled {
                    c.foreground
                } else {
                    Color::TRANSPARENT
                })
                .border(1.5, c.muted_foreground.alpha(0.4)),
        );
    }
    col()
        .key("dialog-pin-display")
        .w_full()
        .items_center()
        .justify_center()
        .radius(radius::LG)
        .border(1.0, c.border)
        .fill(c.background.alpha(0.7))
        .px(space::S6)
        .py(space::S4)
        .gap(space::S2)
        .child(dots)
        .child(
            text(format!("{len}/{MAX_PIN_DIGITS} digits"))
                .key("count")
                .font(type_::BODY_SM)
                .color(c.muted_foreground),
        )
        .child(
            text("Use the keypad, keyboard, or controller")
                .key("hint")
                .font(type_::BODY_SM)
                .color(c.muted_foreground),
        )
}

/// The PIN modal: `ui::dialog_panel` (same card, heading, close affordance and spacing as
/// `ui::dialog`) with [`on_key`] installed on the modal panel itself. The handler must sit on the
/// modal element: `El::on_key` handlers live on the focused element or its ancestors, and Rune's
/// modal membership stops at the panel (the scrim outside it is not a member).
pub(super) fn pin_dialog(
    title: &str,
    description: Option<String>,
    dismiss: impl Fn(&mut State) + Clone + 'static,
    body: El,
    footer: El,
) -> El {
    let c = palette();
    let panel = dialog_panel(
        "dialog",
        title,
        description,
        dismiss.clone(),
        body,
        Some(footer),
    )
    .on_key(on_key)
    .modal(true, dismiss);
    rune::el()
        .key("dialog-scrim")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .padding(space::S5)
        .fill(c.scrim)
        .child(panel)
}

/// Cancel / submit pair. Cancel is Ghost and submit is primary; submit stays disabled until a
/// digit is entered, as in Dioxus.
pub(super) fn buttons(
    s: &State,
    submit_label: &str,
    on_cancel: impl Fn(&mut State, &mut Tx) + 'static,
    on_submit: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let cancel = Button::new("Cancel")
        .key("dialog-pin-cancel")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Xl)
        .grow()
        .on_press_tx(on_cancel);
    let submit = Button::new(submit_label)
        .key("dialog-pin-submit")
        .size(ButtonSize::Xl)
        .grow()
        .disabled(s.dialogs.pin.is_empty())
        .on_press_tx(on_submit);
    row()
        .key("dialog-pin-footer")
        .w_full()
        .gap(space::S3)
        .child(cancel)
        .child(submit)
}
