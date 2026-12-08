//! Design tokens (colours, type scale, spacing, radii), bundled fonts and the Wolf scale helper.
//! OWNER: theme agent.
//!
//! Ported from `crates/wolf-ui/tailwind.css` (`:root` OKLCH custom properties and the Tailwind
//! classes the primitives use) so the Rune app looks like the Dioxus app. This is a 10-foot UI:
//! the base sizes below are already sized for a couch, and [`scale`] grows them on big screens
//! the way the app's `sm:`/`md:`/`lg:` breakpoints do for spacing only.
//!
//! ```ignore
//! use crate::theme::{self, palette, type_};
//! let c = palette();
//! text("Play").font(type_::BUTTON).color(c.foreground);
//! ```

use std::sync::LazyLock;

use rune::{Color, Cx, oklch, oklcha};

/// The bundled family. `main.rs` puts it behind the sans slot
/// (`AppSpec::families = (theme::FAMILY, "ui-monospace")`), so [`TextStyle`]s that keep
/// `Family::Sans` render in Bai Jamjuree with no per-call family name.
pub const FAMILY: &str = "Bai Jamjuree";

/// Bai Jamjuree 400/500/600/700 (SIL Open Font License, see `assets/fonts/LICENSE.txt`).
/// WOFF2 from the Dioxus app, converted to TTF because Rune's font collection accepts
/// TTF/OTF/TTC but not WOFF2.
pub const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/BaiJamjuree-Regular.ttf"),
    include_bytes!("../assets/fonts/BaiJamjuree-Medium.ttf"),
    include_bytes!("../assets/fonts/BaiJamjuree-SemiBold.ttf"),
    include_bytes!("../assets/fonts/BaiJamjuree-Bold.ttf"),
];

/// Every colour in the app, resolved once from the CSS `oklch()` values.
///
/// Colours are stored linear (Rune's `Color`) with straight alpha, so CSS alphas behave as they
/// do in the browser when the window blends in sRGB (Rune's default).
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    // Tailwind theme tokens (`--color-*`).
    pub background: Color,
    pub foreground: Color,
    pub card: Color,
    pub card_foreground: Color,
    pub primary: Color,
    pub primary_foreground: Color,
    pub secondary: Color,
    pub muted: Color,
    pub muted_foreground: Color,
    pub accent: Color,
    pub destructive: Color,
    pub destructive_foreground: Color,
    pub border: Color,
    pub input: Color,
    pub ring: Color,

    /// The semi-transparent black used by dialog scrims and overlay badges.
    pub scrim: Color,
    /// The card surface with a little more body, for toasts over busy artwork.
    pub toast_card: Color,
    /// Badges and status text borrowed from the Tailwind palette.
    pub success: Color,
    pub success_soft: Color,
    pub success_text: Color,
    pub warning: Color,
    pub warning_soft: Color,
    pub warning_text: Color,
    /// Warning labels on the `text-yellow-100` rung of the Dioxus progress panel.
    pub warning_label: Color,
    /// Warning values on the `text-yellow-200` rung of the Dioxus progress panel.
    pub warning_value: Color,
    /// Overlay badge veil (Dioxus `bg-black/55`).
    pub overlay_badge: Color,
    /// Track behind progress bars and sliders (Dioxus `bg-background/80`).
    pub track: Color,
}

const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Color {
    Color { r, g, b, a }
}

impl Palette {
    fn wolf() -> Palette {
        Palette {
            background: oklch(0.0, 0.0, 0.0),
            foreground: oklch(0.985, 0.0, 0.0),
            card: oklch(0.13, 0.0, 0.0),
            card_foreground: oklch(0.985, 0.0, 0.0),
            primary: oklch(0.985, 0.0, 0.0),
            primary_foreground: oklch(0.08, 0.0, 0.0),
            secondary: oklch(0.2, 0.0, 0.0),
            muted: oklch(0.18, 0.0, 0.0),
            muted_foreground: oklch(0.68, 0.0, 0.0),
            accent: oklch(0.25, 0.0, 0.0),
            destructive: oklch(0.62, 0.19, 24.0),
            destructive_foreground: oklch(0.985, 0.0, 0.0),
            border: oklcha(1.0, 0.0, 0.0, 0.15),
            input: oklcha(1.0, 0.0, 0.0, 0.14),
            ring: oklch(0.985, 0.0, 0.0),

            scrim: rgba(0.0, 0.0, 0.0, 0.75),
            toast_card: oklcha(0.13, 0.0, 0.0, 0.95),
            // Tailwind v4 oklch palette values used by the Dioxus primitives.
            success: oklch(0.845, 0.143, 164.978), // emerald-300
            success_soft: oklcha(0.845, 0.143, 164.978, 0.10),
            success_text: oklch(0.95, 0.052, 163.051), // emerald-100
            warning: oklch(0.852, 0.199, 91.936),      // yellow-400
            warning_soft: oklcha(0.905, 0.182, 98.111, 0.10), // yellow-300/10
            warning_text: oklch(0.905, 0.182, 98.111), // yellow-300
            warning_label: oklch(0.973, 0.071, 103.193), // yellow-100
            warning_value: oklch(0.945, 0.129, 101.540), // yellow-200
            overlay_badge: rgba(0.0, 0.0, 0.0, 0.55),
            track: rgba(0.0, 0.0, 0.0, 0.80),
        }
    }
}

static PALETTE: LazyLock<Palette> = LazyLock::new(Palette::wolf);

/// The one palette. Cheap to call (no trig per frame).
#[inline]
pub fn palette() -> &'static Palette {
    &PALETTE
}

/// Corner radii: Tailwind `rounded-*` derived from `--radius: 0.5rem` (8 pt).
pub mod radius {
    pub const MD: f32 = 6.4;
    pub const LG: f32 = 8.0;
    pub const XL: f32 = 11.2;
    pub const R2XL: f32 = 14.4;
    /// Fully round (badges, spinner, progress bars).
    pub const FULL: f32 = 999.0;
}

/// Spacing: Tailwind's 4 pt scale (`p-1` = 4, `p-6` = 24).
pub mod space {
    pub const S1: f32 = 4.0;
    pub const S1_5: f32 = 6.0;
    pub const S2: f32 = 8.0;
    pub const S3: f32 = 12.0;
    pub const S4: f32 = 16.0;
    pub const S5: f32 = 20.0;
    pub const S6: f32 = 24.0;
    pub const S8: f32 = 32.0;
    pub const S10: f32 = 40.0;
    pub const S12: f32 = 48.0;
    pub const S16: f32 = 64.0;
}

/// Type ramp. Sizes are the `sm:` values from the Tailwind classes in
/// `crates/wolf-ui/src/components/**` (the Dioxus app always runs wide enough for `sm:`).
pub mod type_ {
    use rune::tok::TextStyle;

    /// Body copy (`text-base leading-6`).
    pub const BODY: TextStyle = TextStyle::new(16.0, 400.0).lh(24.0);
    /// Small body copy (`text-sm leading-6`).
    pub const BODY_SM: TextStyle = TextStyle::new(14.0, 400.0).lh(20.0);
    /// Button label (`text-base font-medium`).
    pub const BUTTON: TextStyle = TextStyle::new(16.0, 500.0).lh(16.0);
    /// Large button label (`text-lg`).
    pub const BUTTON_LG: TextStyle = TextStyle::new(18.0, 500.0).lh(20.0);
    /// Extra-large button label (`text-xl font-semibold`).
    pub const BUTTON_XL: TextStyle = TextStyle::new(20.0, 600.0).lh(22.0);
    /// Uppercase badge (`text-sm font-semibold uppercase tracking-wider`).
    pub const BADGE: TextStyle = TextStyle::new(14.0, 600.0).lh(20.0).tracking(0.7);
    /// Card title (`text-2xl font-bold tracking-tight`).
    pub const CARD_TITLE: TextStyle = TextStyle::new(24.0, 700.0).lh(28.0).tracking(-0.6);
    /// Dialog title (`text-3xl font-bold tracking-tight`).
    pub const DIALOG_TITLE: TextStyle = TextStyle::new(30.0, 700.0).lh(36.0).tracking(-0.75);
    /// Dialog description / section label
    /// (`text-sm font-semibold uppercase tracking-wider`).
    pub const LABEL: TextStyle = TextStyle::new(14.0, 600.0).lh(20.0).tracking(0.7);
    /// Status alert heading (`text-3xl font-bold tracking-tight`).
    pub const STATUS_TITLE: TextStyle = TextStyle::new(30.0, 700.0).lh(36.0).tracking(-0.75);
    /// Status alert body (`text-base leading-7`).
    pub const STATUS_BODY: TextStyle = TextStyle::new(16.0, 400.0).lh(28.0);
    /// Numpad digit (`text-2xl font-bold`).
    pub const NUMPAD: TextStyle = TextStyle::new(24.0, 700.0).lh(26.0);
    /// Progress label (`text-sm font-bold`).
    pub const PROGRESS: TextStyle = TextStyle::new(14.0, 700.0).lh(20.0);
    /// Toast text (`text-sm font-semibold leading-6`).
    pub const TOAST: TextStyle = TextStyle::new(14.0, 600.0).lh(24.0);
    /// Small toast description (Rune-only second line; `text-sm leading-6` in Dioxus terms).
    pub const TOAST_DESC: TextStyle = TextStyle::new(14.0, 400.0).lh(20.0);
}

/// Motion. Springs are retargetable and exact, so state changes never need timers.
pub mod motion {
    use rune::Spring;
    #[allow(unused_imports)]
    pub use rune::tok::motion::{POP, SETTLE, SNAP};

    /// Colour/border changes on focus and hover (Dioxus: `duration-200 ease-out`).
    pub const STATE: Spring = Spring::new(0.22, 0.0);
    /// The lift on a focused card (Dioxus: 200 ms `cubic-bezier(0.22, 1, 0.36, 1)`).
    pub const LIFT: Spring = Spring::new(0.26, 0.08);
    /// Enter for toasts (Dioxus: 160 ms `cubic-bezier(0.2, 0.8, 0.2, 1)`).
    pub const TOAST_IN: Spring = Spring::new(0.22, 0.06);
}

/// Screen-size scale. The app has no text zoom: sizes that were Tailwind `rem` values grow with
/// the window so the 10-foot experience holds on a 4K TV, while 720p keeps the base ramp.
///
/// Breakpoints follow `tailwind.css` (`sm: 1280`, `md: 1536`, `lg: 1920`, `xl: 2560`, `2xl: 3840`)
/// but return a smooth factor instead of a class switch, so layout never jumps.
pub fn scale_for_width(width: f32) -> f32 {
    let w = if width.is_finite() {
        width.max(320.0)
    } else {
        1280.0
    };
    if w < 1280.0 {
        // Small/handheld windows: shrink a little, never below 85 %.
        (0.85 + 0.15 * ((w - 640.0) / 640.0).clamp(0.0, 1.0)).clamp(0.85, 1.0)
    } else if w < 1536.0 {
        1.0
    } else if w < 1920.0 {
        1.08
    } else if w < 2560.0 {
        1.2
    } else if w < 3840.0 {
        1.45
    } else {
        1.75
    }
}

/// [`scale_for_width`] from the commit's viewport size. Reads the window size so a resize
/// re-runs the view, as Rune tracks `cx.window_size()` reads.
#[inline]
pub fn scale<S>(cx: &mut Cx<S>) -> f32 {
    scale_for_width(cx.window_size().0)
}

/// The layout width for one wrapped card-grid track (Dioxus's
/// `repeat(auto-fit, minmax(min(100%, 14rem), 18rem))` / `sm:minmax(18rem, 22rem)`).
///
/// `window_width` picks the responsive ramp; `content_width` is the width the grid actually has
/// to lay out in, after the screen's gutters and the grid's own padding. Pass the real content
/// width: sizing from the window overflows any screen that reserves side padding. Both the
/// profiles and apps grids use this with their own gutters (and the same gap: 24 pt wide,
/// 16 pt narrow), so the columns never disagree with the row they sit in.
///
/// The result is floored: fractional track widths sum past the available row by a rounding
/// epsilon and drop a whole column at some sizes (800 pt did).
pub fn card_width(window_width: f32, content_width: f32, columns: usize) -> f32 {
    let columns = columns.max(1) as f32;
    let scale = scale_for_width(window_width);
    let (gap, min_w, max_w) = if window_width >= 1280.0 * scale {
        (24.0, 288.0, 352.0)
    } else {
        (16.0, 224.0, 288.0)
    };
    let avail = content_width.max(80.0);
    let fit = ((avail + gap) / (min_w + gap)).floor().max(1.0);
    let n = fit.min(columns);
    ((avail - gap * (n - 1.0)) / n).clamp(min_w, max_w).floor()
}

/// Set the app's global element defaults on every frame: text colour, the focus ring, the
/// pointer cursor over controls, and Enter activation for focused controls.
///
/// Call once at the top of the root view.
pub fn apply<S>(cx: &mut Cx<S>) {
    let c = palette();
    cx.foreground(c.foreground);
    // Dioxus: `outline-3 outline-offset-2 outline-foreground` on every focused control.
    cx.focus_ring(3.0, 3.0, c.ring);
    cx.press_cursor(rune::Cursor::Pointer);
    cx.disabled_cursor(rune::Cursor::NotAllowed);
    // AppKit only presses on Space by default; the product spec wants Enter too.
    cx.press_on_return();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_matches_tailwind_contrast_relationships() {
        let c = palette();
        // Background is pure black; foreground near-white.
        assert!(c.foreground.r > 0.9);
        assert!(c.background.r < 0.01);
        // Card sits above background.
        assert!(c.card.r > c.background.r && c.card.r < c.foreground.r);
        // Border is translucent white.
        assert!(c.border.a > 0.1 && c.border.a < 0.2);
    }

    #[test]
    fn scale_grows_with_width_and_never_shrinks_below_085() {
        assert_eq!(scale_for_width(1280.0), 1.0);
        assert_eq!(scale_for_width(1920.0), 1.2);
        assert!(scale_for_width(3840.0) > scale_for_width(1920.0));
        assert!(scale_for_width(320.0) >= 0.85);
    }

    #[test]
    fn fonts_are_embedded_ttf() {
        assert_eq!(FONTS.len(), 4);
        for font in FONTS {
            assert!(font.len() > 1024);
            // sfnt version 0x00010000 (TrueType outlines).
            assert_eq!(
                &font[0..4],
                &[0, 1, 0, 0],
                "WOFF2 bytes are not accepted by Rune"
            );
        }
    }
}
