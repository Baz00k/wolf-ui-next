//! The bare focusable surface: for custom rows, tiles and list items that are not buttons.
//!
//! Port of `crates/wolf-ui/src/components/primitives/focusable.rs`: every interactive thing is a
//! stable key, focusable, labelled, and activates from pointer/touch/Space/Enter. It is the
//! shared [`super::interactive`] surface with no fill of its own, so focus reads identically
//! everywhere.

use rune::{El, Tx};

use super::dialog::PointerHost;
use super::interactive::{Confirm, Control, Look, Ring, interactive};
use crate::theme::radius;

/// A focusable wrapper around `content` (custom rows, tiles, list items). Callers size and fill
/// it; the press handler gets [`Tx`] for dialogs, focus moves and instant commits. `confirm` is
/// what the footer promises Confirm does on it.
pub fn focusable_tx<S: PointerHost>(
    key: impl Into<String>,
    action_label: impl Into<String>,
    confirm: Confirm,
    on_press: impl Fn(&mut S, &mut Tx) + 'static,
    content: El,
) -> El {
    interactive(
        Control::new(key, action_label, Look::Bare, Ring::Control).confirm(confirm),
        on_press,
    )
    .radius(radius::LG)
    .press_scale(0.985)
    .child(content)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::el;

    #[test]
    fn bare_focusable_is_a_button() {
        fn view(_: &(), _: &mut rune::Cx<()>) -> El {
            el().size(200.0, 80.0).child(focusable_tx(
                "row",
                "Open profile",
                Confirm::Name,
                |_: &mut (), _: &mut Tx| {},
                el().size(100.0, 40.0),
            ))
        }
        let mut rt = rune::Runtime::new((), view, (240.0, 120.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        let node = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("row"))
            .unwrap();
        assert!(node.focusable);
        assert_eq!(node.role, "button");
    }
}
