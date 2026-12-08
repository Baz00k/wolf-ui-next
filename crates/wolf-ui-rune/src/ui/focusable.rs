//! The bare focusable surface: for custom rows, tiles and list items that are not buttons.
//!
//! Port of `crates/wolf-ui/src/components/primitives/focusable.rs`: every interactive thing is a
//! stable key, focusable, labelled, and activates from pointer/touch/Space/Enter. The look is
//! the same ring + wash + press spring the cards use, so focus reads identically everywhere.

use rune::{El, Tx, el};

use crate::theme::{focus, motion, palette, radius};

/// A focusable wrapper around `content` (custom rows, tiles, list items). Callers size and fill
/// it; the press handler gets [`Tx`] for dialogs, focus moves and instant commits.
pub fn focusable_tx<S: 'static>(
    key: impl Into<String>,
    action_label: impl Into<String>,
    on_press: impl Fn(&mut S, &mut Tx) + 'static,
    content: El,
) -> El {
    base(key, action_label).on_press_tx(on_press).child(content)
}

fn base(key: impl Into<String>, action_label: impl Into<String>) -> El {
    let c = palette();
    el().key(key)
        .role("button")
        .label(action_label)
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .motion(motion::STATE)
        .radius(radius::LG)
        .hover(c.foreground.alpha(0.06))
        .press_scale(0.985)
        .focus_ring(focus::WIDTH, focus::OFFSET, c.ring)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bare_focusable_is_a_button() {
        fn view(_: &(), _: &mut rune::Cx<()>) -> El {
            el().size(200.0, 80.0).child(focusable_tx(
                "row",
                "Open profile",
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
