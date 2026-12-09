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

use super::Dialog;
use crate::theme::{palette, radius, space};
use crate::ui::dialog::{DialogShell, WIDTH_MD, cancel_button, icon_label};
use crate::ui::icon::{Icon, icon};
use crate::ui::{Button, ButtonSize, numpad};

/// Dioxus `MAX_PIN_DIGITS`.
pub const MAX_PIN_DIGITS: usize = 8;
pub const PREFIX: &str = "dialog-pin";

const COUNT: TextStyle = TextStyle::new(14.0, 500.0).lh(20.0);
const HINT: TextStyle = TextStyle::new(12.0, 500.0).lh(16.0);

pub(super) fn digit_key(digit: i64) -> String {
    format!("{PREFIX}-{digit}")
}

/// The keypad on screen, unless its dialog is waiting on Wolf (the digits are already sent).
fn editable(s: &mut State) -> Option<&mut Vec<i64>> {
    if super::busy(s) {
        return None;
    }
    s.dialogs.open.as_mut().and_then(Dialog::pin_mut)
}

pub(super) fn push_digit(s: &mut State, digit: i64) {
    // Moonlight's pairing PIN is always four digits.
    let max = match s.dialogs.open {
        Some(Dialog::PairDevice { .. }) => crate::domain::pairing::PIN_DIGITS,
        _ => MAX_PIN_DIGITS,
    };
    if !(0..=9).contains(&digit) {
        return;
    }
    if let Some(pin) = editable(s).filter(|pin| pin.len() < max) {
        pin.push(digit);
    }
}

pub(super) fn backspace(s: &mut State) {
    if let Some(pin) = editable(s) {
        pin.pop();
    }
}

pub(super) fn clear(s: &mut State) {
    if let Some(pin) = editable(s) {
        pin.clear();
    }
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

/// Masked dots for `len` digits and the digit count (Dioxus `PinDisplay`).
pub(super) fn body(len: usize) -> El {
    body_with(display(len))
}

/// The keypad under `display`.
pub(super) fn body_with(display: El) -> El {
    col()
        .key("dialog-pin-body")
        .w_full()
        .gap(space::S5)
        .items_center()
        .child(display)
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

/// The PIN modal: the shared dialog shell at `max-w-md` with [`on_key`] on its panel, so digits
/// typed on a keyboard land wherever focus is inside the keypad.
pub(super) fn pin_dialog(
    title: &str,
    description: impl Into<String>,
    back: impl Fn(&mut State, &mut Tx) + 'static,
    body: El,
    footer: El,
) -> El {
    DialogShell::new("dialog", title, body)
        .description(description)
        .width(WIDTH_MD)
        .on_key(on_key)
        .footer(footer)
        .modal(back)
}

/// Cancel / submit pair. Cancel is the muted Ghost button with its X glyph; submit is primary
/// with the check glyph and stays disabled until a digit is entered, as in Dioxus.
pub(super) fn buttons(
    digits: &[i64],
    submit_label: &str,
    on_cancel: impl Fn(&mut State, &mut Tx) + 'static,
    on_submit: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    buttons_for(
        submit_label,
        Submit::from(!digits.is_empty()),
        on_cancel,
        on_submit,
    )
}

/// The submit button's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Submit {
    /// Not enough digits yet: disabled.
    Waiting,
    Ready,
    /// Sent: a spinner, presses ignored. It keeps focus so focus never drops while Wolf answers;
    /// Cancel is disabled because the PIN is already on its way.
    Busy,
}

impl From<bool> for Submit {
    fn from(ready: bool) -> Self {
        if ready { Self::Ready } else { Self::Waiting }
    }
}

/// [`buttons`] with an explicit submit state.
pub(super) fn buttons_for(
    submit_label: &str,
    state: Submit,
    on_cancel: impl Fn(&mut State, &mut Tx) + 'static,
    on_submit: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let c = palette();
    let busy = state == Submit::Busy;
    let cancel = cancel_button("dialog-pin-cancel", busy).on_press_tx(on_cancel);
    let glyph = if busy {
        crate::ui::spinner(20.0, c.primary_foreground)
    } else {
        icon(Icon::Check, 20.0, c.primary_foreground)
    };
    let submit = Button::new(submit_label.to_owned())
        .key("dialog-pin-submit")
        .size(ButtonSize::Xl)
        .grow()
        .disabled(state == Submit::Waiting)
        .content(icon_label(glyph, submit_label, c.primary_foreground))
        .on_press_tx(on_submit);
    row()
        .key("dialog-pin-footer")
        .w_full()
        .gap(space::S3)
        .child(cancel)
        .child(submit)
}
