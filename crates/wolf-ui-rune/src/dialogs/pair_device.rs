//! Pair a new Moonlight client: type the four-digit PIN Moonlight shows. OWNER: settings agent.
//!
//! The shared PIN dialog ([`super::pin`]) with two differences. The digits are shown, not
//! masked: this PIN is on another screen in the room, and seeing it is how you catch a typo. And
//! Pair stays disabled until all four digits are in. After Pair the digits stay put, the button
//! spins and Back is ignored until Wolf answers ([`crate::domain::pairing`]); the outcome is a
//! toast and the dialog closes, focus back on the settings page.

use rune::{El, Tx, row, text};

use crate::domain::pairing::{PIN_DIGITS, PairRequest};
use crate::state::State;
use crate::theme::{border, palette, radius, space, type_};

use super::Dialog;
use super::pin::{self, Submit};

pub(super) fn view(s: &State, request: &PairRequest, digits: &[i64]) -> El {
    let state = if s.domain.pairing.is_submitting() {
        Submit::Busy
    } else {
        Submit::from(digits.len() == PIN_DIGITS)
    };
    let footer = pin::buttons_for(
        if state == Submit::Busy {
            "Pairing…"
        } else {
            "Pair"
        },
        state,
        |s: &mut State, tx: &mut Tx| {
            super::close(s, tx);
        },
        submit,
    );
    pin::pin_dialog(
        "Pair device",
        format!("Enter the PIN Moonlight shows on {}.", request.client_ip),
        |s: &mut State, tx: &mut Tx| {
            super::close(s, tx);
        },
        pin::body_with(digit_boxes(digits)),
        footer,
    )
}

/// Send the entered PIN, if the admin still allows pairing and all four digits are in. The
/// digits stay on screen while Wolf checks them.
fn submit(s: &mut State, tx: &mut Tx) {
    let Some(Dialog::PairDevice { request, pin }) = &s.dialogs.open else {
        return;
    };
    let Some(grant) = s.domain.permissions.pairing else {
        super::close(s, tx);
        return;
    };
    if pin.len() != PIN_DIGITS {
        return;
    }
    let request = request.clone();
    let pin: String = pin.iter().map(|digit| digit.to_string()).collect();
    crate::domain::pairing::submit_pin(s, grant, request, pin);
    tx.instant();
}

/// Four boxes with the digits typed so far; the next empty one is outlined brighter.
fn digit_boxes(entered: &[i64]) -> El {
    let c = palette();
    let mut boxes = row()
        .key("dialog-pin-display")
        .justify_center()
        .gap(space::S3);
    for index in 0..PIN_DIGITS {
        let digit = entered.get(index);
        let next = index == entered.len();
        let mut slot = rune::el()
            .key(format!("digit-{index}"))
            .size(64.0, 72.0)
            .center()
            .radius(radius::LG)
            .fill(c.background.alpha(0.7))
            .border(border::HAIRLINE, if next { c.foreground } else { c.border });
        if let Some(digit) = digit {
            slot = slot.child(
                text(digit.to_string())
                    .key("value")
                    .font(type_::NUMPAD)
                    .color(c.foreground),
            );
        }
        boxes = boxes.child(slot);
    }
    boxes.label(format!("{} of {PIN_DIGITS} digits", entered.len()))
}
