//! Badge: a small uppercase status pill (`crates/wolf-ui/src/components/primitives/badge.rs`).

use rune::{El, el, text};

use crate::theme::{border, palette, radius, space, type_};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BadgeVariant {
    #[default]
    Neutral,
    Success,
    Warning,
    /// Over a poster image: a dark veil without a border.
    Overlay,
}

impl BadgeVariant {
    fn colors(self) -> (rune::Color, rune::Color, rune::Color) {
        let c = palette();
        match self {
            BadgeVariant::Neutral => (c.background_half, c.border, c.muted_foreground),
            BadgeVariant::Success => (c.success_soft, c.success.alpha(0.3), c.success_text),
            BadgeVariant::Warning => (c.warning_soft, c.warning.alpha(0.3), c.warning_text),
            BadgeVariant::Overlay => (
                c.overlay_badge,
                rune::Color::TRANSPARENT,
                c.muted_foreground,
            ),
        }
    }
}

/// A non-interactive pill. Not focusable: badges never take gamepad focus.
pub fn badge(variant: BadgeVariant, label: impl Into<String>) -> El {
    let (fill, border, ink) = variant.colors();
    let mut pill = el()
        .h_fit()
        .center()
        .gap(space::S1_5)
        .px(space::S3)
        .py(space::S1)
        .radius(radius::FULL)
        .fill(fill)
        .a11y_hidden()
        .child(
            text(label)
                .key("label")
                .font(type_::BADGE)
                .color(ink)
                .text_case(rune::TextCase::Uppercase)
                .truncate(),
        );
    if border.a > 0.0 {
        pill = pill.border(border::HAIRLINE, border);
    }
    pill
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_is_not_focusable() {
        fn view(_: &(), _: &mut rune::Cx<()>) -> El {
            el().size(200.0, 40.0)
                .child(badge(BadgeVariant::Success, "Ready"))
        }
        let mut rt = rune::Runtime::new((), view, (220.0, 60.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.elements().iter().all(|e| !e.focusable));
    }
}
