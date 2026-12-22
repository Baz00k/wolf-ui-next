//! Card shell, its parts and the focusable grid trigger.
//!
//! The trigger is the product-critical one: a poster card must read as focused from a couch. It
//! gets the card ring clear of the poster, the accent fill, a spring press scale, and one press
//! path shared by keyboard, gamepad and pointer.

use rune::{El, Tx, el};

use super::dialog::PointerHost;
use super::interactive::{Confirm, Control, Look, Ring, interactive};
use crate::theme::{border, motion, palette, radius};

/// A static card surface with the shared border and radius.
///
/// The border takes layout space, so content starts 2 pt inside the card's outer edge;
/// `border_layout` gives Rune the same inset.
pub fn card(key: impl rune::IntoMemoKey, content: El) -> El {
    let c = palette();
    el().key(key)
        .radius(radius::XL)
        .border(border::THICK, c.border)
        .border_layout()
        .fill(c.card)
        .motion(motion::STATE)
        .child(content)
}

/// A focusable poster/grid card. `on_press` gets [`Tx`] (open a dialog, push a toast, move focus).
///
/// The focus/press behaviour shared by every grid card: the shared interactive surface with the
/// card look and a ring set clear of the poster for couch distance. Confirm on a card is a
/// select; the card's name says whose card it is.
pub fn card_trigger<S: PointerHost>(
    key: impl Into<String>,
    action_label: impl Into<String>,
    on_press: impl Fn(&mut S, &mut Tx) + 'static,
    content: El,
) -> El {
    interactive(
        Control::new(key, action_label, Look::Card, Ring::Card).confirm(Confirm::Verb("Select")),
        on_press,
    )
    .motion(motion::LIFT)
    .w_full()
    .aspect_ratio(0.75)
    .radius(radius::XL)
    .press_scale(0.985)
    .child(content)
}
