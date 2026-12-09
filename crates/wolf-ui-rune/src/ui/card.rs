//! Card shell, its parts, the focusable grid trigger and the responsive card grid.
//!
//! Port of `crates/wolf-ui/src/components/primitives/{card,card_grid}.rs`. The trigger is the
//! product-critical one: a poster card must read as focused from a couch. It gets a 3 pt ring
//! at a 4 pt offset, the accent fill, a spring `press_scale`, and a keyboard/gamepad press
//! path identical to the pointer path.

use rune::{El, Tx, el};

use super::dialog::PointerHost;
use super::interactive::{Confirm, Control, Look, Ring, interactive};
use crate::theme::{border, motion, palette, radius};

/// A static card surface with the shared border and radius.
///
/// Dioxus `Card` is `border-2`, and a CSS border takes layout space: content starts 2 pt inside
/// the card's outer edge. `border_layout` gives Rune the same inset.
pub fn card(key: impl Into<String>, content: El) -> El {
    let c = palette();
    el().key(key)
        .radius(radius::XL)
        .border(border::THICK, c.border)
        .border_layout()
        .fill(c.card)
        .motion(motion::STATE)
        .child(content)
}

/// The focus/press behaviour shared by every grid card: the shared interactive surface with the
/// card look and the couch-distance `outline-3 outline-offset-4` ring clear of the poster.
/// Confirm on a card is Dioxus `CardTrigger`'s default `Select`; its name says whose card it is.
fn trigger_base<S: PointerHost>(
    key: impl Into<String>,
    action_label: impl Into<String>,
    on_press: impl Fn(&mut S, &mut Tx) + 'static,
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
}

/// A focusable poster/grid card.
pub fn card_trigger<S: PointerHost>(
    key: impl Into<String>,
    action_label: impl Into<String>,
    on_press: impl Fn(&mut S) + 'static,
    content: El,
) -> El {
    trigger_base(key, action_label, move |s: &mut S, _tx: &mut Tx| {
        on_press(s)
    })
    .child(content)
}

/// [`card_trigger`] with [`Tx`] (open a dialog, push a toast, move focus).
pub fn card_trigger_tx<S: PointerHost>(
    key: impl Into<String>,
    action_label: impl Into<String>,
    on_press: impl Fn(&mut S, &mut Tx) + 'static,
    content: El,
) -> El {
    trigger_base(key, action_label, on_press).child(content)
}

#[cfg(test)]
mod tests {
    use crate::theme::space;
    use rune::{col, row};

    use super::*;

    #[test]
    fn trigger_is_focusable_and_presses() {
        #[derive(Default)]
        struct S {
            n: usize,
        }
        impl crate::ui::dialog::PointerHost for S {}
        fn view(_: &S, _cx: &mut rune::Cx<S>) -> El {
            el().key("root")
                .size(400.0, 400.0)
                .child(row().w_full().gap(space::S4).children((0..4).map(|i| {
                    col().key(format!("cell-{i}")).w(96.0).child(card_trigger(
                        format!("card-{i}"),
                        "Launch",
                        |s: &mut S| s.n += 1,
                        el(),
                    ))
                })))
        }
        let mut rt = rune::Runtime::new(
            S::default(),
            view,
            (800.0, 600.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let (x, y) = rt.find("card-1").expect("card");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.n, 1);
    }
}
