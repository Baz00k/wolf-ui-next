//! Badge: a small uppercase status pill.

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
    /// Warning ink and border over the poster veil.
    WarningOverlay,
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
            BadgeVariant::WarningOverlay => (c.overlay_badge, c.warning.alpha(0.3), c.warning_text),
        }
    }
}

/// What a badge draws before its label.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    /// A 14 pt icon in the badge's ink.
    Icon(Icon),
    /// An 8 pt status dot.
    Dot(rune::Color),
}

/// Compact badge padding: 12 pt horizontal, 4 pt vertical. The app card's status pills are
/// larger.
pub const COMPACT: (f32, f32) = (space::S3, space::S1);

/// A non-interactive uppercase pill. Not focusable: badges never take gamepad focus.
/// `padding` is `(x, y)`; `mark` and the label are centred on the text line.
pub fn badge(
    variant: BadgeVariant,
    mark: Option<Mark>,
    label: impl rune::IntoTextStr,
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
}
