//! Badge: a small uppercase status pill (`crates/wolf-ui/src/components/primitives/badge.rs`).

use rune::{El, el, text};

use crate::theme::{palette, radius, space, type_};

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
            // Dioxus `border-border bg-background/50 text-muted-foreground`.
            BadgeVariant::Neutral => (c.background.alpha(0.5), c.border, c.muted_foreground),
            // Dioxus `border-emerald-300/30 bg-emerald-300/10 text-emerald-100`.
            BadgeVariant::Success => (c.success_soft, c.success.alpha(0.3), c.success_text),
            // Dioxus `border-yellow-400/30 bg-yellow-400/10 text-yellow-300`.
            BadgeVariant::Warning => (c.warning.alpha(0.1), c.warning.alpha(0.3), c.warning_text),
            // Dioxus `border-transparent bg-black/55 text-muted-foreground backdrop-blur-sm`.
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
        pill = pill.border(1.0, border);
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

    #[test]
    fn badge_matches_the_dioxus_tones_and_metrics() {
        use crate::theme::radius;
        let c = palette();
        let cases = [
            (
                BadgeVariant::Neutral,
                c.background.alpha(0.5),
                Some(c.border),
                c.muted_foreground,
            ),
            (
                BadgeVariant::Success,
                c.success_soft,
                Some(c.success.alpha(0.3)),
                c.success_text,
            ),
            (
                BadgeVariant::Warning,
                c.warning.alpha(0.1),
                Some(c.warning.alpha(0.3)),
                c.warning_text,
            ),
        ];
        for (variant, fill, border, ink) in cases {
            fn view(variant: &BadgeVariant, _: &mut rune::Cx<BadgeVariant>) -> El {
                el().size(400.0, 100.0).child(badge(*variant, "Ready"))
            }
            let mut rt =
                rune::Runtime::new(variant, view, (420.0, 120.0), rune::Env::new(true, 1.0));
            rt.frame(0.0);
            let pill = rt
                .elements()
                .into_iter()
                .find(|e| e.radius == radius::FULL && e.rect[3] == 28.0)
                .expect("badge");
            assert_eq!(pill.fill, fill, "{variant:?} fill");
            assert_eq!(pill.border_color, border, "{variant:?} border");
            assert_eq!(pill.radius, radius::FULL, "{variant:?} radius");
            // py-1 (4) + text-sm line-height 20 + py-1.
            assert_eq!(pill.rect[3], 28.0, "{variant:?} height");
            let label = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some("label"))
                .expect("label");
            assert_eq!(label.text_color, Some(ink), "{variant:?} ink");
        }
    }
}
