//! Design tokens (colours, type scale, spacing, radii, borders, focus, motion), bundled fonts and
//! the Wolf responsive helpers.
//!
//! # One UI scale: the 1920×1080 design canvas, fitted to the screen
//!
//! Every token here is in **design points**: the app is laid out for a 1920×1080 canvas, the
//! size a 1080p TV shows it at from the couch. [`apply`] (called once by the root view) turns
//! that into one global rule through Rune's page zoom ([`rune::Cx::zoom`]): the device pixels
//! per point are [`ui_scale`] of the window's *physical* size, so a 4K stream draws every
//! glyph, border, icon and card at 2× the pixels and the screen keeps the same proportions it
//! has at 1080p. Nothing else in the app knows the resolution: `cx.window_size()`, element
//! rects, pointer positions and `cx.env().scale` are all in the zoomed design points, so
//! layouts, breakpoints, focus geometry and hit-testing need no per-resolution code.
//!
//! The breakpoints in [`bp`] therefore change *layout* for narrow canvases (phones, 720p, 900p)
//! and never grow sizes: every 16:9 screen from 1080p up is exactly 1920 points wide, and wider
//! canvases (ultrawide) only get more room.
//!
//! ```ignore
//! use crate::theme::{self, palette, type_};
//! let c = palette();
//! text("Play").font(type_::BUTTON).color(c.foreground);
//! text("Who's playing?").font(type_::profile_page_title(cx.window_size().0));
//! ```

use std::cell::Cell;
use std::sync::LazyLock;

use rune::{Color, Cx, oklch, oklcha};

/// The bundled family. `main.rs` puts it behind the sans slot
/// (`AppSpec::families = (theme::FAMILY, theme::MONO_FALLBACK)`), so [`TextStyle`]s that keep
/// `Family::Sans` render in Bai Jamjuree with no per-call family name.
pub const FAMILY: &str = "Bai Jamjuree";

/// The family behind the mono slot (`AppSpec::families`), which the footer keycaps use: the
/// platform monospace font.
pub const MONO_FALLBACK: &str = "DejaVu Sans Mono";

/// Bai Jamjuree 400/500/600/700 (SIL Open Font License, see `assets/fonts/LICENSE.txt`),
/// bundled as TTF because Rune's font collection accepts TTF/OTF/TTC but not WOFF2.
///
/// The four weights cover body, medium labels, semibold badges/toasts and bold titles. Keycaps
/// are the exception: they use [`MONO_FALLBACK`], not Bai.
pub const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/BaiJamjuree-Regular.ttf"),
    include_bytes!("../assets/fonts/BaiJamjuree-Medium.ttf"),
    include_bytes!("../assets/fonts/BaiJamjuree-SemiBold.ttf"),
    include_bytes!("../assets/fonts/BaiJamjuree-Bold.ttf"),
];

/// Every colour in the app, resolved once from its OKLCH values.
///
/// Colours are stored linear (Rune's `Color`) with straight alpha, so alpha blends the same way
/// when the window blends in sRGB (Rune's default blend for a non-theme app).
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    // Core theme colours.
    pub background: Color,
    pub foreground: Color,
    pub card: Color,
    pub card_foreground: Color,
    pub primary: Color,
    pub primary_foreground: Color,
    pub secondary: Color,
    /// Secondary button label: near-white.
    pub secondary_foreground: Color,
    pub muted: Color,
    pub muted_foreground: Color,
    pub accent: Color,
    pub destructive: Color,
    pub destructive_foreground: Color,
    pub border: Color,
    /// Softer border: card header/footer rules and dialog footers (white at 10.5 %).
    pub border_soft: Color,
    pub input: Color,
    pub ring: Color,

    /// Semi-transparent black dialog scrim.
    pub scrim: Color,
    /// Card surface with a little more body, for toasts over busy artwork.
    pub toast_card: Color,
    /// Success badge border and text.
    pub success: Color,
    /// Success badge fill.
    pub success_soft: Color,
    /// Success badge label.
    pub success_text: Color,
    /// Success status dots and action-dialog icons.
    pub success_dot: Color,
    /// Warning badge border.
    pub warning: Color,
    /// Warning badge fill.
    pub warning_soft: Color,
    pub warning_text: Color,
    /// Action-dialog failure icon.
    pub error_text: Color,
    /// Action-dialog info icon.
    pub info_text: Color,
    /// Overlay badge veil.
    pub overlay_badge: Color,
    /// Translucent background: badge fill, image placeholder, skeleton poster and filter bar.
    pub background_half: Color,
    /// Track behind progress bars.
    pub track: Color,
    /// Track over artwork: the app card's pull bar over the cover.
    pub track_over_art: Color,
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
            secondary_foreground: oklch(0.985, 0.0, 0.0),
            muted: oklch(0.18, 0.0, 0.0),
            muted_foreground: oklch(0.68, 0.0, 0.0),
            accent: oklch(0.25, 0.0, 0.0),
            destructive: oklch(0.62, 0.19, 24.0),
            destructive_foreground: oklch(0.985, 0.0, 0.0),
            border: oklcha(1.0, 0.0, 0.0, 0.15),
            // Alpha multipliers apply to the token's own 15 % alpha. Rune's `Color::alpha`
            // *replaces* alpha, so these must be pre-multiplied here.
            border_soft: oklcha(1.0, 0.0, 0.0, 0.105),
            input: oklcha(1.0, 0.0, 0.0, 0.14),
            ring: oklch(0.985, 0.0, 0.0),

            scrim: rgba(0.0, 0.0, 0.0, 0.75),
            toast_card: oklcha(0.13, 0.0, 0.0, 0.95),
            // Badge and status colours.
            success: oklch(0.845, 0.143, 164.978),
            success_soft: oklcha(0.845, 0.143, 164.978, 0.10),
            success_text: oklch(0.95, 0.052, 163.051),
            success_dot: oklch(0.765, 0.177, 163.223),
            warning: oklch(0.852, 0.199, 91.936),
            warning_soft: oklcha(0.852, 0.199, 91.936, 0.10),
            warning_text: oklch(0.905, 0.182, 98.111),
            error_text: oklch(0.704, 0.191, 22.216),
            info_text: oklch(0.707, 0.165, 254.624),
            overlay_badge: rgba(0.0, 0.0, 0.0, 0.55),
            background_half: rgba(0.0, 0.0, 0.0, 0.50),
            track: rgba(0.0, 0.0, 0.0, 0.80),
            // Over the app card's cover.
            track_over_art: rgba(0.0, 0.0, 0.0, 0.60),
        }
    }
}

static PALETTE: LazyLock<Palette> = LazyLock::new(Palette::wolf);

/// The one palette. Cheap to call (no trig per frame).
#[inline]
pub fn palette() -> &'static Palette {
    &PALETTE
}

/// Corner radii: multiples of an 8 pt base (`MD` 0.8×, `LG` 1×, `XL` 1.4×).
pub mod radius {
    /// Skeletons and keycaps (0.8× the base radius).
    pub const MD: f32 = 6.4;
    /// Buttons, toasts, progress panels (the base radius).
    pub const LG: f32 = 8.0;
    /// Cards, dialogs, filter bars, alerts (1.4× the base radius).
    pub const XL: f32 = 11.2;
    /// Fully round (badges, spinner, progress bars, icon buttons).
    pub const FULL: f32 = 999.0;
}

/// Spacing: a 4 pt scale. Names keep the scale's step numbers (`S1` = 4 pt, `S6` = 24 pt).
pub mod space {
    /// 4 pt.
    pub const S1: f32 = 4.0;
    /// 6 pt.
    pub const S1_5: f32 = 6.0;
    /// 8 pt.
    pub const S2: f32 = 8.0;
    /// 12 pt.
    pub const S3: f32 = 12.0;
    /// 16 pt.
    pub const S4: f32 = 16.0;
    /// 20 pt.
    pub const S5: f32 = 20.0;
    /// 24 pt.
    pub const S6: f32 = 24.0;
    /// 32 pt.
    pub const S8: f32 = 32.0;
    /// 40 pt.
    pub const S10: f32 = 40.0;
    /// 48 pt.
    pub const S12: f32 = 48.0;
    /// 64 pt.
    pub const S16: f32 = 64.0;
}

/// Border widths: one point unless noted; cards use two.
pub mod border {
    /// Buttons, badges, inputs, alerts, toasts, progress panels.
    pub const HAIRLINE: f32 = 1.0;
    /// Cards, their header/footer rules and the dialog panel.
    pub const THICK: f32 = 2.0;
}

/// Focus rings, drawn outside the control.
pub mod focus {
    /// Focus ring width.
    pub const WIDTH: f32 = 3.0;
    /// Ring offset for buttons, keycaps and bare focusables.
    pub const OFFSET: f32 = 2.0;
    /// Ring offset for poster and persona cards, clear of the artwork.
    pub const CARD_OFFSET: f32 = 4.0;
    /// Card focus ring width.
    pub const CARD_WIDTH: f32 = 3.0;
}

/// The opacities the app uses, so a screen never invents an in-between value.
pub mod opacity {
    /// Disabled controls.
    pub const DISABLED: f32 = 0.5;
}

/// Type ramp in points. Tracking is tight (`-0.025em`) or wide (`0.05em`), resolved at the
/// token's size.
///
/// The fixed styles never change at a breakpoint. Anything that does has a `*_for(width)`
/// helper at the bottom of this module.
pub mod type_ {
    use rune::TextStyle;

    /// Badges, compact labels, dialog descriptions (14/20).
    pub const SM: TextStyle = TextStyle::new(14.0, 400.0).lh(20.0);
    /// Body copy (16/24).
    pub const BODY: TextStyle = TextStyle::new(16.0, 400.0).lh(24.0);
    /// Status alert and dialog body (16/28).
    pub const BODY_RELAXED: TextStyle = TextStyle::new(16.0, 400.0).lh(28.0);
    /// Dialog body copy (18/32).
    pub const LG_RELAXED: TextStyle = TextStyle::new(18.0, 400.0).lh(32.0);

    /// Button label (16/16).
    pub const BUTTON: TextStyle = TextStyle::new(16.0, 500.0).lh(16.0);
    /// Large button label (18/18).
    pub const BUTTON_LG: TextStyle = TextStyle::new(18.0, 500.0).lh(18.0);
    /// Extra-large button label (20/20).
    pub const BUTTON_XL: TextStyle = TextStyle::new(20.0, 600.0).lh(20.0);
    /// Uppercase badge (14/20, wide tracking).
    pub const BADGE: TextStyle = TextStyle::new(14.0, 600.0).lh(20.0).tracking(0.7);
    /// Dialog title (30/36, tight tracking).
    pub const DIALOG_TITLE: TextStyle = TextStyle::new(30.0, 700.0).lh(36.0).tracking(-0.75);
    /// Dialog description or section label (14/20, wide tracking).
    pub const LABEL: TextStyle = TextStyle::new(14.0, 600.0).lh(20.0).tracking(0.7);
    /// Status alert heading.
    pub const STATUS_TITLE: TextStyle = DIALOG_TITLE;
    /// Status alert body.
    pub const STATUS_BODY: TextStyle = BODY_RELAXED;
    /// Numpad digit (24/24).
    pub const NUMPAD: TextStyle = TextStyle::new(24.0, 700.0).lh(24.0);
    /// Toast text (14/24).
    pub const TOAST: TextStyle = TextStyle::new(14.0, 600.0).lh(24.0);
    /// Small toast description.
    pub const TOAST_DESC: TextStyle = SM;
    /// Persona card name (36/40, tight tracking).
    pub const PERSONA_NAME: TextStyle = TextStyle::new(36.0, 700.0).lh(40.0).tracking(-0.9);
    /// App card title (24/30, tight tracking).
    pub const APP_CARD_TITLE: TextStyle = TextStyle::new(24.0, 700.0).lh(30.0).tracking(-0.6);
    /// App card label on wide canvases (30/36, tight tracking).
    pub const APP_CARD_LABEL_SM: TextStyle = TextStyle::new(30.0, 700.0).lh(36.0).tracking(-0.75);

    /// Profiles page heading: 48, 60 or 72 pt by breakpoint, tight tracking, line-height 1. The
    /// one heading that keeps growing past `sm`.
    pub fn profile_page_title(width: f32) -> TextStyle {
        let size = super::bp::at(width, 48.0, 60.0, 72.0, 72.0);
        TextStyle::new(size, 700.0).lh(size).tracking(-size * 0.025)
    }

    /// Apps / Settings page heading: 36 pt, or 48 from `sm` (line-height 1).
    pub fn section_page_title(width: f32) -> TextStyle {
        let size = super::bp::at(width, 36.0, 48.0, 48.0, 48.0);
        TextStyle::new(size, 700.0).lh(size).tracking(-size * 0.025)
    }
}

/// Motion. Springs are retargetable and exact, so state changes never need timers. Each constant
/// gives the duration and curve its spring or tween stands in for.
pub mod motion {
    use rune::{Curve, Easing, Spring};

    /// Colour and border changes on focus and hover (200 ms, ease-out).
    pub const STATE: Spring = Spring::new(0.2, 0.0);
    /// The lift on a focused card (200 ms, decelerating).
    pub const LIFT: Spring = Spring::new(0.2, 0.0);
    /// Focus reveal scrolling (220 ms, ease-out).
    pub const SCROLL: Spring = Spring::new(0.22, 0.0);
    /// Toast entrance: 200 ms on the enter curve (160 ms is too tight to read the 12 pt rise). A
    /// timed curve ends exactly on time, so the entrance costs nothing after 200 ms; a spring
    /// would keep a long invisible tail.
    pub const TOAST_IN: Curve = Curve::tween(0.2, Easing::ENTER);
    /// Toast exit: 160 ms on the exit curve, finishing at 160 ms.
    pub const TOAST_OUT: Curve = Curve::tween(0.16, Easing::EXIT);
    /// The stack settling into the slot a departing toast freed: 200 ms, no bounce. A spring so
    /// a second dismissal mid-reflow retargets instead of restarting.
    pub const TOAST_REFLOW: Spring = Spring::new(0.2, 0.0);
}

/// Layout breakpoints in design points (the canvas [`apply`] lays out, not device pixels).
///
/// Only `SM`, `MD` and `LG` exist: they switch layouts for narrow canvases. There is nothing
/// above 1920: with the UI scale a 16:9 screen is 1920 points wide at any resolution, and the
/// only wider canvases are ultrawides, which get more room, never bigger type.
pub mod bp {
    /// 1280 points: the first narrow-canvas layout.
    pub const SM: f32 = 1280.0;
    /// 1536 points: the second narrow-canvas layout.
    pub const MD: f32 = 1536.0;
    /// 1920 points: the design canvas width.
    pub const LG: f32 = 1920.0;

    /// The largest breakpoint the canvas width reaches.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
    pub enum Step {
        #[default]
        Base,
        Sm,
        Md,
        Lg,
    }

    /// The breakpoint step for a canvas width.
    pub fn step(width: f32) -> Step {
        let w = super::width_or_default(width);
        if w >= LG {
            Step::Lg
        } else if w >= MD {
            Step::Md
        } else if w >= SM {
            Step::Sm
        } else {
            Step::Base
        }
    }

    /// Pick the value for `base`, `sm`, `md`, `lg` at this width. Pass the same value for steps
    /// a token does not change at.
    pub fn at(width: f32, base: f32, sm: f32, md: f32, lg: f32) -> f32 {
        match step(width) {
            Step::Base => base,
            Step::Sm => sm,
            Step::Md => md,
            Step::Lg => lg,
        }
    }

    /// `true` from the `sm` breakpoint up.
    pub fn sm(width: f32) -> bool {
        step(width) >= Step::Sm
    }

    /// `true` from the `md` breakpoint up.
    pub fn md(width: f32) -> bool {
        step(width) >= Step::Md
    }
}

/// Sanitises a window width for breakpoint maths (NaN / infinity → 1280, the app's design
/// width; never below the narrowest phone width).
pub fn width_or_default(width: f32) -> f32 {
    if width.is_finite() {
        width.max(320.0)
    } else {
        1280.0
    }
}

// ---------------------------------------------------------------------------
// Scale, layout and global defaults
// ---------------------------------------------------------------------------

/// The design canvas: the long and short side the app is laid out for, in points.
pub const DESIGN_CANVAS: (f32, f32) = (1920.0, 1080.0);

/// The smallest UI scale: one point is never less than one device pixel. Smaller streams
/// (720p, a Steam Deck's 1280×800, a phone streaming at 1080p) come from screens held closer, and
/// shrinking type below a pixel per point would make it blurry *and* smaller. They keep the
/// design sizes and lay out on a narrower canvas instead (the `sm:` layouts).
pub const MIN_UI_SCALE: f32 = 1.0;

/// The largest UI scale (8K, 7680×4320). Past it a window is not a screen anyone sits in front
/// of.
pub const MAX_UI_SCALE: f32 = 4.0;

/// Device pixels per design point for a window of `physical` device pixels: the largest scale
/// at which the 1920×1080 [`DESIGN_CANVAS`] still fits, clamped to
/// [`MIN_UI_SCALE`]..=[`MAX_UI_SCALE`].
///
/// - **16:9 from 1080p up** shows the canvas exactly: 1440p is 4/3, 4K is 2, so type and cards
///   take the same share of the TV at every resolution.
/// - **Wider screens** (ultrawide 2560×1080, 3440×1440, a 20:9 phone) scale by their height
///   and get more width (more grid columns), like a game's Hor+ HUD. Text stays the height it
///   has on a 16:9 screen of the same height.
/// - **Taller screens** (16:10 and 4:3 tablets) scale by their width and get more height.
/// - **Portrait** uses the same rule on the short and long side, so a phone turned upright keeps
///   the scale it had in landscape.
/// - **Below 1080p** the scale stays 1 (see [`MIN_UI_SCALE`]).
pub fn ui_scale(physical: (f32, f32)) -> f32 {
    let (w, h) = physical;
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
        return MIN_UI_SCALE;
    }
    let (long, short) = if w >= h { (w, h) } else { (h, w) };
    (long / DESIGN_CANVAS.0)
        .min(short / DESIGN_CANVAS.1)
        .clamp(MIN_UI_SCALE, MAX_UI_SCALE)
}

/// The page zoom the root view last handed Rune (1 before the first view), and the device
/// pixels per point it draws at.
///
/// Rune reports the window in zoomed points and the zoomed scale, and keeps the zoom only for
/// the run that sets it, so the root view needs the zoom it set last time to recover the
/// window's own scale. One per runtime, in [`crate::state::State`].
#[derive(Debug)]
pub struct UiZoom {
    zoom: Cell<f32>,
    device_scale: Cell<f32>,
}

impl Default for UiZoom {
    fn default() -> Self {
        UiZoom {
            zoom: Cell::new(1.0),
            device_scale: Cell::new(1.0),
        }
    }
}

impl UiZoom {
    /// Device pixels per design point for this commit: what to decode images at.
    ///
    /// Prefer this to `cx.env().scale`. When the zoom changes (the first frame, a resize),
    /// Rune runs the view once more at the old zoom before it lays out at the new one; that run's
    /// `env().scale` is stale, and an image resolved from it starts a decode at the wrong size.
    pub fn device_scale(&self) -> f32 {
        self.device_scale.get()
    }

    /// The zoom on top of the window's own scale, so that the device pixels per point come out
    /// at [`ui_scale`] of the window's physical size, and those device pixels per point.
    /// `size` and `scale` are what the view sees (`cx.window_size()` and `cx.env().scale`, both
    /// still in the last zoom).
    fn next(&self, size: (f32, f32), scale: f32) -> (f32, f32) {
        let last = self.zoom.get();
        let physical = (size.0 * scale, size.1 * scale);
        // Device pixels per *window* point (1 in Wolf's compositor; 2 for `--scale 2`).
        let window_scale = scale / last;
        let zoom = ui_scale(physical) / window_scale;
        // `size` and `scale` come back from Rune rounded through `last`; keep the zoom unless
        // the window really changed, so a commit never re-lays out over a float ulp.
        let zoom = if (zoom - last).abs() <= last * 1e-4 {
            last
        } else {
            zoom
        };
        (zoom, window_scale * zoom)
    }
}

/// Set the app's global defaults on every view run: the UI scale ([`ui_scale`] through
/// Rune's page zoom), text colour, the focus ring and Enter activation for focused controls.
/// The pointer cursors belong to the input mode and are set by [`crate::input::pointer_cursor`].
///
/// Call once at the top of the root view. Buttons and cards override the ring offset/width on the
/// element itself (`focus_ring` wins).
pub fn apply<S>(cx: &mut Cx<S>, zoom: &UiZoom) {
    // The one UI scale (module docs). Set on every run: a run that does not is unzoomed.
    let (k, device_scale) = zoom.next(cx.window_size(), cx.env().scale);
    zoom.zoom.set(k);
    zoom.device_scale.set(device_scale);
    cx.zoom(k);
    let c = palette();
    cx.foreground(c.foreground);
    // The ring every focused control draws by default.
    cx.focus_ring(focus::WIDTH, focus::OFFSET, c.ring);
    // Focused controls activate on Enter, not only on Space.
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
        // The badge and status colours are present.
        assert!(c.secondary_foreground.r > 0.9);
        assert!(c.success_dot.g > 0.5);
        assert!(c.info_text.b > 0.3);
        assert!(c.error_text.r > 0.5);
    }

    #[test]
    fn ui_scale_fits_the_1080p_canvas_at_every_session_size() {
        // (physical window, scale, canvas in design points).
        for ((w, h), scale) in [
            // Below 1080p: never under one pixel per point.
            ((800.0, 480.0), 1.0),
            ((1280.0, 720.0), 1.0),
            ((1280.0, 800.0), 1.0),
            ((1600.0, 900.0), 1.0),
            // 16:9 from 1080p up: the 1920×1080 canvas exactly.
            ((1920.0, 1080.0), 1.0),
            ((2560.0, 1440.0), 4.0 / 3.0),
            ((3840.0, 2160.0), 2.0),
            ((7680.0, 4320.0), 4.0),
            // Ultrawide and 20:9 phones: by height, more width.
            ((2560.0, 1080.0), 1.0),
            ((3440.0, 1440.0), 4.0 / 3.0),
            ((5120.0, 1440.0), 4.0 / 3.0),
            ((2400.0, 1080.0), 1.0),
            ((3200.0, 1440.0), 4.0 / 3.0),
            // 16:10 and 4:3 tablets: by width, more height.
            ((2560.0, 1600.0), 4.0 / 3.0),
            ((2732.0, 2048.0), 2732.0 / 1920.0),
            // Portrait: the same scale as the landscape screen.
            ((1080.0, 2400.0), 1.0),
            ((1440.0, 3200.0), 4.0 / 3.0),
            ((2160.0, 3840.0), 2.0),
            // Past 8K: clamped.
            ((15360.0, 8640.0), 4.0),
        ] {
            let got = ui_scale((w, h));
            assert!((got - scale).abs() < 1e-5, "{w}x{h}: {got} != {scale}");
            if w >= 1920.0 && h >= 1080.0 && w >= h {
                // The canvas never gets smaller than the design (no layout below `lg:`).
                assert!(
                    w / got >= 1920.0 - 0.01 && h / got >= 1080.0 - 0.01,
                    "{w}x{h}"
                );
            }
        }
        for bad in [(f32::NAN, 1080.0), (0.0, 0.0), (f32::INFINITY, 1080.0)] {
            assert_eq!(ui_scale(bad), 1.0);
        }
    }

    #[test]
    fn ui_zoom_accounts_for_the_window_scale_and_settles() {
        // A 4K window at window scale 1 (Wolf), first run (zoom 1): zoom 2, drawn at 2.
        let z = UiZoom::default();
        let (k, device) = z.next((3840.0, 2160.0), 1.0);
        assert_eq!((k, device), (2.0, 2.0));
        z.zoom.set(k);
        // Next run sees the zoomed window: the same zoom, exactly.
        assert_eq!(z.next((1920.0, 1080.0), 2.0), (2.0, 2.0));
        // The same 4K panel at window scale 2 (`--scale 2`, a HiDPI desktop): no extra zoom.
        let z = UiZoom::default();
        assert_eq!(z.next((1920.0, 1080.0), 2.0), (1.0, 2.0));
        // Rounded viewports stay on the zoom they have (no relayout over a float ulp).
        let z = UiZoom::default();
        z.zoom.set(4.0 / 3.0);
        assert_eq!(
            z.next((2560.0 / (4.0 / 3.0) + 1e-4, 1080.0), 4.0 / 3.0).0,
            4.0 / 3.0
        );
        // A resize to 720p drops back to 1.
        assert_eq!(z.next((1280.0 * 0.75, 720.0 * 0.75), 4.0 / 3.0), (1.0, 1.0));
    }

    #[test]
    fn breakpoints_match_tailwind_css() {
        assert_eq!(bp::step(1279.9), bp::Step::Base);
        assert_eq!(bp::step(1280.0), bp::Step::Sm);
        assert_eq!(bp::step(1536.0), bp::Step::Md);
        assert_eq!(bp::step(1920.0), bp::Step::Lg);
        // Ultrawide canvases are wider, not a bigger breakpoint.
        assert_eq!(bp::step(2580.0), bp::Step::Lg);
        assert_eq!(bp::at(1920.0, 1.0, 2.0, 3.0, 4.0), 4.0);
    }

    #[test]
    fn responsive_titles_match_the_dioxus_ramps() {
        assert_eq!(type_::profile_page_title(1280.0 - 1.0).size, 48.0);
        assert_eq!(type_::profile_page_title(1280.0).size, 60.0);
        assert_eq!(type_::profile_page_title(1536.0).size, 72.0);
        assert_eq!(type_::profile_page_title(3840.0).size, 72.0);
        assert_eq!(type_::section_page_title(800.0).size, 36.0);
        assert_eq!(type_::section_page_title(1280.0).size, 48.0);
        assert_eq!(type_::section_page_title(3840.0).size, 48.0);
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
