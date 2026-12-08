//! The PIN keypad, its masked display and its keyboard entry, shared by every PIN step
//! (`crates/wolf-ui/src/components/pin_dialog.rs` + `primitives/numpad.rs`).
//!
//! Keys are `<prefix>-1` … `<prefix>-0`, `<prefix>-backspace`, `<prefix>-clear`. One dialog is
//! open at a time, so the prefix is a constant and tests/scenes can target digits by key.
//!
//! Dioxus (`PinInputDialog`) renders a `max-w-md` card whose `CardContent` holds the dot display
//! and the numpad, and whose footer is a two-column grid: the Ghost Cancel with its X glyph and
//! the primary submit with a check glyph. The dialog does not auto-submit at eight digits; a
//! wrong PIN is reported by the caller as a toast (Dioxus has no inline error slot).

use rune::{Color, El, Key, KeyEvent, Tx, col, row, text, tok::TextStyle};

use crate::state::State;
use crate::theme::{palette, radius, space, type_};
use crate::ui::dialog::{WIDTH_MD, cancel_content, dialog_panel_sized};
use crate::ui::{Button, ButtonSize, ButtonVariant, numpad};

/// Dioxus `MAX_PIN_DIGITS`.
pub const MAX_PIN_DIGITS: usize = 8;
pub const PREFIX: &str = "dialog-pin";

const COUNT: TextStyle = TextStyle::new(14.0, 500.0).lh(20.0);
const HINT: TextStyle = TextStyle::new(12.0, 500.0).lh(16.0);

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
}

pub(super) fn backspace(s: &mut State) {
    s.dialogs.pin.pop();
}

pub(super) fn clear(s: &mut State) {
    s.dialogs.pin.clear();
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

/// Masked dots and the digit count (Dioxus `PinDisplay`).
pub(super) fn body(s: &State) -> El {
    col()
        .key("dialog-pin-body")
        .w_full()
        .gap(space::S5)
        .items_center()
        .child(display(s.dialogs.pin.len()))
        .child(numpad(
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
        .gap(space::S4);
    for index in 0..MAX_PIN_DIGITS {
        let filled = index < len;
        dots = dots.child(
            rune::el()
                .key(format!("dot-{index}"))
                .size(16.0, 16.0)
                .radius(radius::FULL)
                .fill(if filled {
                    c.foreground
                } else {
                    Color::TRANSPARENT
                })
                .border(1.0, c.muted_foreground.alpha(0.4)),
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
        .py(space::S5)
        .child(dots)
        .child(
            text(format!("{len}/{MAX_PIN_DIGITS} digits"))
                .key("count")
                .mt(space::S3)
                .font(COUNT)
                .color(c.muted_foreground),
        )
        .child(
            text("Use the keypad, keyboard, or controller")
                .key("hint")
                .mt(space::S1)
                .font(HINT)
                .color(c.muted_foreground),
        )
}

/// The PIN modal: `ui::dialog_panel_sized` (the same card, heading, close affordance and spacing
/// as `ui::dialog`) with [`on_key`] installed on the modal panel itself. The handler must sit on
/// the modal element: `El::on_key` handlers live on the focused element or its ancestors, and
/// Rune's modal membership stops at the panel (the scrim outside it is not a member).
pub(super) fn pin_dialog(
    title: &str,
    description: Option<String>,
    dismiss: impl Fn(&mut State, &mut Tx) + Clone + 'static,
    body: El,
    footer: El,
) -> El {
    let c = palette();
    let panel = dialog_panel_sized(
        "dialog",
        title,
        description,
        WIDTH_MD,
        [space::S4, space::S4],
        |_: &mut State| {},
        body,
        Some(footer),
    )
    .on_key(on_key)
    .modal_tx(true, dismiss);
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

/// Cancel / submit pair. Cancel is the muted Ghost button with its X glyph; submit is primary
/// with the check glyph and stays disabled until a digit is entered, as in Dioxus.
pub(super) fn buttons(
    s: &State,
    submit_label: &str,
    on_cancel: impl Fn(&mut State, &mut Tx) + 'static,
    on_submit: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let c = palette();
    let cancel = Button::new("Cancel")
        .key("dialog-pin-cancel")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Xl)
        .grow()
        .content(cancel_content())
        .on_press_tx(on_cancel);
    let submit = Button::new(submit_label.to_owned())
        .key("dialog-pin-submit")
        .size(ButtonSize::Xl)
        .grow()
        .disabled(s.dialogs.pin.is_empty())
        .content(action_label(
            check_glyph(c.primary_foreground, 20.0),
            submit_label,
            c.primary_foreground,
        ))
        .on_press_tx(on_submit);
    row()
        .key("dialog-pin-footer")
        .w_full()
        .gap(space::S3)
        .child(cancel)
        .child(submit)
}

fn action_label(icon: El, label: &str, color: Color) -> El {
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

/// Material `check` glyph on a 24×24 view box, the Dioxus `HiCheck` stand-in.
fn check_glyph(color: Color, size: f32) -> El {
    rune::el()
        .key("check")
        .size(size, size)
        .a11y_hidden()
        .child(
            rune::el()
                .key("glyph")
                .size(size, size)
                .a11y_hidden()
                .shape(
                    rune::Shape::new()
                        .view_box(24.0, 24.0)
                        .fill_svg("M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z", color),
                ),
        )
}
