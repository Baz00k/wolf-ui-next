//! Badge: a small uppercase status pill (`crates/wolf-ui/src/components/primitives/badge.rs`).

use rune::{El, el, text};

use crate::theme::{border, palette, radius, space, type_};
use crate::ui::icon::{Icon, icon};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BadgeVariant {
    #[default]
    Neutral,
    Success,
    Warning,
    /// Over a poster image: a dark veil without a border.
    Overlay,
    /// Warning ink and border over the poster veil: Dioxus's `PullBadge`
    /// (`Badge Warning` with `bg-black/55`).
    WarningOverlay,
}

impl BadgeVariant {
    fn colors(self) -> (rune::Color, rune::Color, rune::Color) {
        let c = palette();
        match self {
            BadgeVariant::Neutral => (c.background_half, c.border, c.muted_foreground),
            BadgeVariant::Success => (c.success_soft, c.success.alpha(0.3), c.success_text),
            // Dioxus `border-yellow-400/30 bg-yellow-400/10 text-yellow-300`.
            BadgeVariant::Warning => (c.warning_soft, c.warning.alpha(0.3), c.warning_text),
            // Dioxus `border-transparent bg-black/55 text-muted-foreground backdrop-blur-sm`.
            BadgeVariant::Overlay => (
                c.overlay_badge,
                rune::Color::TRANSPARENT,
                c.muted_foreground,
            ),
            BadgeVariant::WarningOverlay => (c.overlay_badge, c.warning.alpha(0.3), c.warning_text),
        }
    }
}

/// What a badge draws before its label.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    /// A 14 pt icon in the badge's ink (`h-3.5 w-3.5`, `gap-1.5`), as a `currentColor` Heroicon
    /// does in Dioxus.
    Icon(Icon),
    /// An 8 pt status dot (`h-2 w-2 rounded-full`, `gap-2`).
    Dot(rune::Color),
}

/// Dioxus `Badge` padding, `px-3 py-1`. The app card's status pills are larger.
pub const COMPACT: (f32, f32) = (space::S3, space::S1);

/// A non-interactive uppercase pill. Not focusable: badges never take gamepad focus.
/// `padding` is `(x, y)`; `mark` and the label are centred on the text line.
pub fn badge(
    variant: BadgeVariant,
    mark: Option<Mark>,
    label: impl Into<String>,
    padding: (f32, f32),
) -> El {
    let (fill, border, ink) = variant.colors();
    let mut pill = el()
        .h_fit()
        .center()
        .px(padding.0)
        .py(padding.1)
        .radius(radius::FULL)
        .fill(fill)
        .a11y_hidden();
    match mark {
        Some(Mark::Icon(glyph)) => pill = pill.gap(space::S1_5).child(icon(glyph, 14.0, ink)),
        Some(Mark::Dot(color)) => {
            pill = pill
                .gap(space::S2)
                .child(el().size(8.0, 8.0).radius(radius::FULL).fill(color));
        }
        None => {}
    }
    pill = pill.child(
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
                .child(badge(BadgeVariant::Success, None, "Ready", COMPACT))
        }
        let mut rt = rune::Runtime::new((), view, (220.0, 60.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.elements().iter().all(|e| !e.focusable));
    }

    #[test]
    fn a_badge_can_lead_with_an_icon_like_dioxus() {
        fn view(_: &(), _: &mut rune::Cx<()>) -> El {
            el().size(400.0, 100.0)
                .child(el().key("players-badge").child(badge(
                    BadgeVariant::Success,
                    Some(Mark::Icon(Icon::UserGroup)),
                    "3 players",
                    COMPACT,
                )))
        }
        let mut rt = rune::Runtime::new((), view, (420.0, 120.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        let elements = rt.elements();
        let glyph = elements
            .iter()
            .position(|e| e.key.as_deref() == Some("glyph"))
            .map(|index| &elements[index])
            .expect("the badge draws its leading icon");
        assert_eq!((glyph.rect[2], glyph.rect[3]), (14.0, 14.0), "h-3.5 w-3.5");

        let pill = &elements[glyph.parent.expect("the icon is inside the pill")];
        let wrapper = &elements[pill.parent.expect("the pill is inside the keyed wrapper")];
        assert_eq!(wrapper.key.as_deref(), Some("players-badge"));
        assert_eq!(
            pill.rect[3], 28.0,
            "the 14 pt mark still fits the 28 pt pill"
        );
        assert!(
            glyph.rect[0] >= pill.rect[0] && glyph.rect[1] >= pill.rect[1],
            "the icon sits inside the pill: {:?} in {:?}",
            glyph.rect,
            pill.rect
        );
        let label = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("label"))
            .expect("the badge keeps its label");
        assert!(
            (label.rect[0] - (glyph.rect[0] + glyph.rect[2] + space::S1_5)).abs() < 0.5,
            "gap-1.5 between the mark and the text: {} vs {}",
            label.rect[0],
            glyph.rect[0] + glyph.rect[2]
        );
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
                el().size(400.0, 100.0)
                    .child(badge(*variant, None, "Ready", COMPACT))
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
