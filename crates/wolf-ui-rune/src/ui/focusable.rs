//! The bare focusable surface: for custom rows, tiles and list items that are not buttons.
//!
//! Port of `crates/wolf-ui/src/components/primitives/focusable.rs`: every interactive thing is a
//! stable key, focusable, labelled, and activates from pointer/touch/Space/Enter. The look is
//! the same ring + wash + press spring the cards use, so focus reads identically everywhere.

use rune::{El, Tx, el};

use crate::theme::{motion, palette, radius};

/// A focusable wrapper around `content`. Callers size and fill it.
pub fn focusable<S: 'static>(
    key: impl Into<String>,
    action_label: impl Into<String>,
    on_press: impl Fn(&mut S) + 'static,
    content: El,
) -> El {
    base(key, action_label, false)
        .on_press(on_press)
        .child(content)
}

/// [`focusable`] with [`Tx`].
pub fn focusable_tx<S: 'static>(
    key: impl Into<String>,
    action_label: impl Into<String>,
    on_press: impl Fn(&mut S, &mut Tx) + 'static,
    content: El,
) -> El {
    base(key, action_label, false)
        .on_press_tx(on_press)
        .child(content)
}

/// A non-interactive twin: same look, no focus/press. For placeholders.
pub fn focusable_disabled(
    key: impl Into<String>,
    action_label: impl Into<String>,
    content: El,
) -> El {
    base(key, action_label, true)
        .disabled(true)
        .layer_opacity(0.5)
        .child(content)
}

fn base(key: impl Into<String>, action_label: impl Into<String>, disabled: bool) -> El {
    let c = palette();
    el().key(key)
        .role("button")
        .label(action_label)
        .focusable(!disabled)
        .focus_on_press()
        .press_on_return()
        .motion(motion::STATE)
        .radius(radius::LG)
        .hover(c.foreground.alpha(0.06))
        .press_scale(0.985)
        .focus_ring(3.0, 3.0, c.ring)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bare_focusable_is_a_button() {
        fn view(_: &(), _: &mut rune::Cx<()>) -> El {
            el().size(200.0, 80.0).child(focusable(
                "row",
                "Open profile",
                |_: &mut ()| {},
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
