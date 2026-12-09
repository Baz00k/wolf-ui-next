//! Design tokens (colours, type scale, spacing, radii, borders, focus, motion), bundled fonts and
//! the Wolf responsive helpers. OWNER: theme agent.
//!
//! Ported from `crates/wolf-ui/tailwind.css` (`:root` OKLCH custom properties, the `@theme`
//! radius scale and the Tailwind classes the primitives use) so the Rune app looks like the
//! Dioxus app. Every value here mirrors a specific Tailwind class — the doc comment says which
//! one — and [`docs/theme-parity.md`](../docs/theme-parity.md) is the before/after table.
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
//! The breakpoints in [`bp`] (Tailwind's `sm:`/`md:`/`lg:`) therefore change *layout* for
//! narrow canvases (phones, 720p, 900p) and never grow sizes: every 16:9 screen from 1080p up
//! is exactly 1920 points wide, and wider canvases (ultrawide) only get more room.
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

/// The monospace family stack keycaps ask for (`font-mono` in `action_footer.rs`).
///
/// Dioxus does **not** bundle a mono face: Tailwind's `font-mono` stack
/// (`ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, "Liberation Mono", "Courier New",
/// monospace`) falls through to the platform monospace font. On Linux that is Liberation Mono /
/// DejaVu Sans Mono (what the Wolf app image ships) before the generic alias, so this list is
/// tried in that order through Rune's installed-font lookup. This is the same behaviour as the
/// browser, and unlike `Family::SystemMono` it keeps the bold face when the generic alias points
/// at a regular-only family (Noto Mono on a bare host).
pub const KEYCAP_FAMILY: &str = "Liberation Mono, DejaVu Sans Mono, Noto Sans Mono";

/// The mono slot fallback in `AppSpec::families` if none of [`KEYCAP_FAMILY`] is installed.
pub const MONO_FALLBACK: &str = "DejaVu Sans Mono";

/// Bai Jamjuree 400/500/600/700 (SIL Open Font License, see `assets/fonts/LICENSE.txt`).
/// WOFF2 from the Dioxus app, converted to TTF because Rune's font collection accepts
/// TTF/OTF/TTC but not WOFF2.
///
/// Exactly the four faces Dioxus ships (`crates/wolf-ui/assets/fonts/bai-jamjuree-*`), for the
/// same roles: body, medium labels, semibold badges/toasts and bold titles. Keycaps are the one
/// exception: Dioxus renders them in `font-mono`, so they use [`KEYCAP_FAMILY`], not Bai.
pub const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/BaiJamjuree-Regular.ttf"),
    include_bytes!("../assets/fonts/BaiJamjuree-Medium.ttf"),
    include_bytes!("../assets/fonts/BaiJamjuree-SemiBold.ttf"),
    include_bytes!("../assets/fonts/BaiJamjuree-Bold.ttf"),
];

/// Every colour in the app, resolved once from the CSS `oklch()` values.
///
/// Colours are stored linear (Rune's `Color`) with straight alpha, so CSS alphas behave as they
/// do in the browser when the window blends in sRGB (Rune's default blend for a non-theme app).
#[allow(dead_code)] // Tokens are the public API for screen agents; not every one has a caller yet.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    // Tailwind theme tokens (`@theme inline { --color-* }` in `tailwind.css`).
    pub background: Color,
    pub foreground: Color,
    pub card: Color,
    pub card_foreground: Color,
    pub primary: Color,
    pub primary_foreground: Color,
    pub secondary: Color,
    /// `text-secondary-foreground` on secondary buttons (Dioxus: `oklch(0.985 0 0)`).
    pub secondary_foreground: Color,
    pub muted: Color,
    pub muted_foreground: Color,
    pub accent: Color,
    /// `focus-visible:text-accent-foreground` on outline/ghost buttons
    /// (Dioxus: `oklch(0.985 0 0)`).
    pub accent_foreground: Color,
    pub destructive: Color,
    pub destructive_foreground: Color,
    pub border: Color,
    /// `border-border/70` — card header/footer rules and dialog footers
    /// (resolves to white at 10.5 %).
    pub border_soft: Color,
    /// `border-border/80` — keycaps (resolves to white at 12 %).
    pub border_strong: Color,
    /// `border-border/30` — the footer's top rule (white at 4.5 %).
    pub border_faint: Color,
    pub input: Color,
    pub ring: Color,

    /// The semi-transparent black used by dialog scrims (`bg-black/75`).
    pub scrim: Color,
    /// The card surface with a little more body, for toasts over busy artwork (`bg-card/95`).
    pub toast_card: Color,
    /// Badges and status text borrowed from the Tailwind palette.
    /// `text-emerald-300` — the success Badge border/text.
    pub success: Color,
    /// `bg-emerald-300/10` — the success Badge fill.
    pub success_soft: Color,
    /// `text-emerald-100` — the success Badge label.
    pub success_text: Color,
    /// `text-emerald-400` / `bg-emerald-400` — status dots and action-dialog icons.
    pub success_dot: Color,
    /// `text-yellow-400` (Badge warning border) and `text-yellow-300` (warning fill/text).
    pub warning: Color,
    /// `bg-yellow-400/10` — the warning Badge fill.
    pub warning_soft: Color,
    /// `bg-yellow-300/10` — the warning ProgressPanel fill.
    pub progress_warning_soft: Color,
    pub warning_text: Color,
    /// `text-yellow-100` (warning progress label).
    pub warning_text_soft: Color,
    /// `text-yellow-200` (warning progress value).
    pub warning_value: Color,
    /// `text-red-400` action-dialog failure icon.
    pub error_text: Color,
    /// `text-blue-400` action-dialog info icon.
    pub info_text: Color,
    /// Overlay badge veil (Dioxus `bg-black/55`).
    pub overlay_badge: Color,
    /// `bg-background/50` badge fill, `bg-background/35` image placeholder, `bg-background/60`
    /// skeleton poster, `bg-background/70` filter bar.
    pub background_half: Color,
    /// Track behind progress bars (`bg-background/80`).
    pub track: Color,
    /// Track over artwork: the app card's pull bar is `bg-black/60`, not the panel track.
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
            accent_foreground: oklch(0.985, 0.0, 0.0),
            destructive: oklch(0.62, 0.19, 24.0),
            destructive_foreground: oklch(0.985, 0.0, 0.0),
            border: oklcha(1.0, 0.0, 0.0, 0.15),
            // CSS `/70`, `/80` and `/30` multiply the token's own 15 % alpha. Rune's
            // `Color::alpha` *replaces* alpha, so these must be pre-multiplied here.
            border_soft: oklcha(1.0, 0.0, 0.0, 0.105),
            border_strong: oklcha(1.0, 0.0, 0.0, 0.12),
            border_faint: oklcha(1.0, 0.0, 0.0, 0.045),
            input: oklcha(1.0, 0.0, 0.0, 0.14),
            ring: oklch(0.985, 0.0, 0.0),

            scrim: rgba(0.0, 0.0, 0.0, 0.75),
            toast_card: oklcha(0.13, 0.0, 0.0, 0.95),
            // Tailwind v4 oklch palette values used by the Dioxus primitives.
            success: oklch(0.845, 0.143, 164.978), // emerald-300
            success_soft: oklcha(0.845, 0.143, 164.978, 0.10),
            success_text: oklch(0.95, 0.052, 163.051), // emerald-100
            success_dot: oklch(0.765, 0.177, 163.223), // emerald-400
            warning: oklch(0.852, 0.199, 91.936),      // yellow-400
            warning_soft: oklcha(0.852, 0.199, 91.936, 0.10), // yellow-400/10
            progress_warning_soft: oklcha(0.905, 0.182, 98.111, 0.10), // yellow-300/10
            warning_text: oklch(0.905, 0.182, 98.111), // yellow-300
            warning_text_soft: oklch(0.973, 0.071, 103.193), // yellow-100
            warning_value: oklch(0.945, 0.129, 101.54), // yellow-200
            error_text: oklch(0.704, 0.191, 22.216),   // red-400
            info_text: oklch(0.707, 0.165, 254.624),   // blue-400
            overlay_badge: rgba(0.0, 0.0, 0.0, 0.55),
            background_half: rgba(0.0, 0.0, 0.0, 0.50),
            track: rgba(0.0, 0.0, 0.0, 0.80),
            // Dioxus AppCard `PullProgressBar`: `bg-black/60` over the cover.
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

/// Corner radii. Tailwind's `rounded-*` here comes from `tailwind.css`'s
/// `--radius: 0.5rem` multiplied in `@theme inline` (`rounded-md` = 0.8×, `lg` = 1×,
/// `xl` = 1.4×, `2xl` = 1.8×, `3xl` = 2.2×, `4xl` = 2.6×; `rounded-sm` = 0.6×).
#[allow(dead_code)]
pub mod radius {
    /// `rounded-sm` (`calc(var(--radius) * 0.6)`).
    pub const SM: f32 = 4.8;
    /// `rounded-md` — skeletons and keycaps (`calc(var(--radius) * 0.8)`).
    pub const MD: f32 = 6.4;
    /// `rounded-lg` — buttons, toasts, progress panels (`var(--radius)`).
    pub const LG: f32 = 8.0;
    /// `rounded-xl` — cards, dialogs, filter bars, alerts (`calc(var(--radius) * 1.4)`).
    pub const XL: f32 = 11.2;
    /// `rounded-2xl` (`calc(var(--radius) * 1.8)`).
    pub const R2XL: f32 = 14.4;
    /// `rounded-3xl` (`calc(var(--radius) * 2.2)`).
    pub const R3XL: f32 = 17.6;
    /// `rounded-4xl` (`calc(var(--radius) * 2.6)`).
    pub const R4XL: f32 = 20.8;
    /// Fully round (badges, spinner, progress bars, icon buttons).
    pub const FULL: f32 = 999.0;
}

/// Spacing: Tailwind's 4 pt scale (`p-1` = 4, `p-6` = 24). Named by the class number so a
/// screen can be checked against `p-*`/`gap-*`/`space-y-*` classes line by line.
#[allow(dead_code)]
pub mod space {
    /// `*0.5` = 2 pt.
    pub const S0_5: f32 = 2.0;
    /// `*1` = 4 pt.
    pub const S1: f32 = 4.0;
    /// `*1.5` = 6 pt.
    pub const S1_5: f32 = 6.0;
    /// `*2` = 8 pt.
    pub const S2: f32 = 8.0;
    /// `*2.5` = 10 pt (keycap `px-2.5`).
    pub const S2_5: f32 = 10.0;
    /// `*3` = 12 pt.
    pub const S3: f32 = 12.0;
    /// `*3.5` = 14 pt.
    pub const S3_5: f32 = 14.0;
    /// `*4` = 16 pt.
    pub const S4: f32 = 16.0;
    /// `*5` = 20 pt.
    pub const S5: f32 = 20.0;
    /// `*6` = 24 pt.
    pub const S6: f32 = 24.0;
    /// `*7` = 28 pt.
    pub const S7: f32 = 28.0;
    /// `*8` = 32 pt.
    pub const S8: f32 = 32.0;
    /// `*9` = 36 pt.
    pub const S9: f32 = 36.0;
    /// `*10` = 40 pt.
    pub const S10: f32 = 40.0;
    /// `*12` = 48 pt.
    pub const S12: f32 = 48.0;
    /// `*14` = 56 pt (`h-14`, the footer height).
    pub const S14: f32 = 56.0;
    /// `*16` = 64 pt.
    pub const S16: f32 = 64.0;
    /// `*20` = 80 pt.
    pub const S20: f32 = 80.0;
    /// `*24` = 96 pt.
    pub const S24: f32 = 96.0;
}

/// Border widths. Tailwind's `border` is 1 px; only cards use `border-2`.
pub mod border {
    /// `border` — buttons, badges, inputs, alerts, toasts, progress panels.
    pub const HAIRLINE: f32 = 1.0;
    /// `border-2` — Card, its header/footer rules and the dialog panel.
    pub const THICK: f32 = 2.0;
}

/// Focus rings. Dioxus writes them three ways:
/// buttons/controls `focus-visible:outline-3 focus-visible:outline-offset-2`, cards
/// `group-focus-visible:outline-3 group-focus-visible:outline-offset-4`, and the base layer
/// `outline-ring/50` (only a default; every focused control overrides the colour).
pub mod focus {
    /// `outline-3` — 3 px on every focus ring.
    pub const WIDTH: f32 = 3.0;
    /// `outline-offset-2` — buttons, keycaps and bare focusables.
    pub const OFFSET: f32 = 2.0;
    /// `outline-offset-4` — poster/persona cards keep the ring clear of the artwork.
    pub const CARD_OFFSET: f32 = 4.0;
    /// `outline-3` on the card itself (same width, different offset).
    pub const CARD_WIDTH: f32 = 3.0;
}

/// The opacities Dioxus writes, so a screen never invents an in-between value.
#[allow(dead_code)]
pub mod opacity {
    /// `disabled:opacity-50`.
    pub const DISABLED: f32 = 0.5;
    /// `opacity-70` — skeleton poster.
    pub const MUTED: f32 = 0.7;
    /// `opacity-80` — unfocused app card.
    pub const RESTING: f32 = 0.8;
    /// `group-focus-visible:opacity-100`.
    pub const FULL: f32 = 1.0;
}

/// Shadows. The Dioxus app has exactly one: the keycap's `shadow-[inset_0_-1px_0_...]`.
/// Cards, dialogs and toasts are flat (no box-shadow), so Rune must not add one.
#[allow(dead_code)]
pub mod shadow {
    use rune::{Color, oklcha};

    /// `shadow-[inset_0_-1px_0_oklch(1_0_0/0.12)]` on footer keycaps. Rune cannot draw an inset
    /// shadow, so draw a 1 pt bottom rule inside the keycap with this colour.
    pub fn keycap_inset() -> Color {
        oklcha(1.0, 0.0, 0.0, 0.12)
    }
}

/// Type ramp. Sizes and line heights are Tailwind's defaults unless a `leading-*` class
/// overrides them; `tracking-tight` is `-0.025em` and `tracking-wider` is `0.05em`, both resolved
/// to points at the token's size.
///
/// The fixed styles cover classes that do not change at a breakpoint. Anything Dioxus writes as
/// `sm:`/`md:` has a `*_for(width)` helper at the bottom of this module.
#[allow(dead_code)]
pub mod type_ {
    use rune::{Family, TextStyle};

    /// `text-xs` (12/16) — PIN dialog hint.
    pub const XS: TextStyle = TextStyle::new(12.0, 400.0).lh(16.0);
    /// `text-sm` (14/20) — badges, compact labels, dialog descriptions.
    pub const SM: TextStyle = TextStyle::new(14.0, 400.0).lh(20.0);
    /// `text-sm leading-6` (14/24) — card descriptions, toast text.
    pub const SM_RELAXED: TextStyle = TextStyle::new(14.0, 400.0).lh(24.0);
    /// Body copy (`text-base` = 16/24).
    pub const BODY: TextStyle = TextStyle::new(16.0, 400.0).lh(24.0);
    /// `text-base leading-7` (16/28) — status alert and dialog body.
    pub const BODY_RELAXED: TextStyle = TextStyle::new(16.0, 400.0).lh(28.0);
    /// `text-lg` (18/28) — session dialog copy.
    pub const LG: TextStyle = TextStyle::new(18.0, 400.0).lh(28.0);
    /// `text-lg leading-8` (18/32).
    pub const LG_RELAXED: TextStyle = TextStyle::new(18.0, 400.0).lh(32.0);
    /// `text-xl` (20/28).
    pub const XL: TextStyle = TextStyle::new(20.0, 400.0).lh(28.0);
    /// `text-4xl` (36/40) — the default persona name size.
    pub const XL4: TextStyle = TextStyle::new(36.0, 700.0).lh(40.0).tracking(-0.9);

    /// Alias kept for the card descriptions already using it (`text-sm leading-6`).
    pub const BODY_SM: TextStyle = SM_RELAXED;
    /// Button label (`text-base font-medium leading-none` → 16/16).
    pub const BUTTON: TextStyle = TextStyle::new(16.0, 500.0).lh(16.0);
    /// Large button label (`text-lg` + `leading-none` → 18/18).
    pub const BUTTON_LG: TextStyle = TextStyle::new(18.0, 500.0).lh(18.0);
    /// Extra-large button label (`text-xl font-semibold` + `leading-none` → 20/20).
    pub const BUTTON_XL: TextStyle = TextStyle::new(20.0, 600.0).lh(20.0);
    /// Uppercase badge (`text-sm font-semibold uppercase tracking-wider` → 14/20, 0.7).
    pub const BADGE: TextStyle = TextStyle::new(14.0, 600.0).lh(20.0).tracking(0.7);
    /// Card title (`text-2xl font-bold tracking-tight` → 24/32, -0.6).
    pub const CARD_TITLE: TextStyle = TextStyle::new(24.0, 700.0).lh(32.0).tracking(-0.6);
    /// Card description (`text-sm leading-6` → 14/24).
    pub const CARD_DESCRIPTION: TextStyle = SM_RELAXED;
    /// Dialog title (`text-3xl font-bold tracking-tight` → 30/36, -0.75).
    pub const DIALOG_TITLE: TextStyle = TextStyle::new(30.0, 700.0).lh(36.0).tracking(-0.75);
    /// Dialog description / section label
    /// (`text-sm font-semibold uppercase tracking-wider` → 14/20, 0.7).
    pub const LABEL: TextStyle = TextStyle::new(14.0, 600.0).lh(20.0).tracking(0.7);
    /// Status alert heading (`text-3xl font-bold tracking-tight`).
    pub const STATUS_TITLE: TextStyle = DIALOG_TITLE;
    /// Status alert body (`text-base leading-7`).
    pub const STATUS_BODY: TextStyle = BODY_RELAXED;
    /// Numpad digit (`text-2xl font-bold` + `leading-none` → 24/24).
    pub const NUMPAD: TextStyle = TextStyle::new(24.0, 700.0).lh(24.0);
    /// Progress label (`text-sm font-bold` → 14/20).
    pub const PROGRESS: TextStyle = TextStyle::new(14.0, 700.0).lh(20.0);
    /// Toast text (`text-sm font-semibold leading-6` → 14/24).
    pub const TOAST: TextStyle = TextStyle::new(14.0, 600.0).lh(24.0);
    /// Small toast description (`text-sm` → 14/20).
    pub const TOAST_DESC: TextStyle = SM;
    /// Persona card name (`text-4xl font-bold tracking-tight` → 36/40, -0.9).
    pub const PERSONA_NAME: TextStyle = TextStyle::new(36.0, 700.0).lh(40.0).tracking(-0.9);
    /// App card title (`text-2xl font-bold leading-tight tracking-tight` → 24/30, -0.6).
    pub const APP_CARD_TITLE: TextStyle = TextStyle::new(24.0, 700.0).lh(30.0).tracking(-0.6);
    /// App card label at the base (below `sm:`) breakpoint:
    /// `h-8 text-2xl leading-8` → 24/32, -0.6.
    pub const APP_CARD_LABEL: TextStyle = TextStyle::new(24.0, 700.0).lh(32.0).tracking(-0.6);
    /// App card label at `sm:` and up: `sm:h-9 sm:text-3xl sm:leading-9` → 30/36, -0.75.
    pub const APP_CARD_LABEL_SM: TextStyle = TextStyle::new(30.0, 700.0).lh(36.0).tracking(-0.75);
    /// Keycap (`font-mono text-sm font-bold uppercase leading-none` → 14/14 mono).
    ///
    /// Dioxus's `font-mono` is Tailwind's default mono stack, *not* Bai Jamjuree, so this asks
    /// for [`super::KEYCAP_FAMILY`] (Liberation Mono / DejaVu Sans Mono / Noto Sans Mono).
    pub const KEYCAP: TextStyle = TextStyle::new(14.0, 700.0)
        .lh(14.0)
        .family(Family::Named(super::KEYCAP_FAMILY));
    /// Footer hint label (`text-base font-medium leading-none` → 16/16).
    pub const FOOTER_HINT: TextStyle = TextStyle::new(16.0, 500.0).lh(16.0);

    /// Profiles page heading: `text-5xl sm:text-6xl md:text-7xl` (48/60/72, `tracking-tight`,
    /// line-height 1). The one heading that keeps growing after `sm:`.
    pub fn profile_page_title(width: f32) -> TextStyle {
        let size = super::bp::at(width, 48.0, 60.0, 72.0, 72.0);
        TextStyle::new(size, 700.0).lh(size).tracking(-size * 0.025)
    }

    /// Apps / Settings page heading: `text-4xl sm:text-5xl` (36/48, line-height 1).
    pub fn section_page_title(width: f32) -> TextStyle {
        let size = super::bp::at(width, 36.0, 48.0, 48.0, 48.0);
        TextStyle::new(size, 700.0).lh(size).tracking(-size * 0.025)
    }

    /// Settings → Image updates heading: `text-3xl sm:text-4xl` (30/36 → 36/40).
    pub fn image_update_title(width: f32) -> TextStyle {
        let size = super::bp::at(width, 30.0, 36.0, 36.0, 36.0);
        TextStyle::new(size, 700.0)
            .lh(size * 1.2)
            .tracking(-size * 0.025)
    }

    /// App card label: `h-8 text-2xl leading-8 sm:h-9 sm:text-3xl sm:leading-9`
    /// (24/32 → 30/36).
    pub fn app_card_label(width: f32) -> TextStyle {
        if super::bp::sm(width) {
            APP_CARD_LABEL_SM
        } else {
            APP_CARD_LABEL
        }
    }
}

/// Motion. Springs are retargetable and exact, so state changes never need timers.
///
/// The durations/easings below are the Dioxus CSS values the springs stand in for. Keep the
/// spring constants retargetable; use [`duration`] only for a real Rune timing curve.
pub mod motion {
    #[allow(unused_imports)]
    pub use rune::tok::motion::{POP, SETTLE, SNAP};
    use rune::{Curve, Easing, Spring};

    /// Colour/border changes on focus and hover (Dioxus: `duration-200 ease-out`).
    pub const STATE: Spring = Spring::new(0.2, 0.0);
    /// The lift on a focused card (Dioxus: 200 ms `cubic-bezier(0.22, 1, 0.36, 1)`).
    pub const LIFT: Spring = Spring::new(0.2, 0.0);
    /// Focus reveal scrolling (Dioxus `scroll-animation.js`: 220 ms `easeOutCubic`).
    pub const SCROLL: Spring = Spring::new(0.22, 0.0);
    /// Enter for toasts: 200 ms on the Dioxus `toast-enter` curve `cubic-bezier(0.2, 0.8, 0.2, 1)`
    /// (Dioxus's 160 ms is too tight to read the 12 pt rise). A timed curve ends exactly on time,
    /// so the entrance costs nothing after 200 ms; a spring would keep a long invisible tail.
    pub const TOAST_IN: Curve = Curve::tween(0.2, Easing::ENTER);
    /// Exit for toasts: 160 ms `cubic-bezier(0.4, 0, 1, 1)` (Kit's CSS exit), finishing at 160 ms.
    pub const TOAST_OUT: Curve = Curve::tween(0.16, Easing::EXIT);
    /// The stack settling into the slot a departing toast freed: 200 ms, no bounce. A spring so
    /// a second dismissal mid-reflow retargets instead of restarting.
    pub const TOAST_REFLOW: Spring = Spring::new(0.2, 0.0);
    /// App-card opacity/fade (Dioxus `duration-300 ease-out`).
    #[allow(dead_code)]
    pub const FADE: Spring = Spring::new(0.26, 0.1);

    /// Dioxus durations in seconds, for code that needs a real time curve.
    #[allow(dead_code)]
    pub mod duration {
        /// `transition-colors` default (buttons).
        pub const COLOR: f32 = 0.150;
        /// `duration-200` (cards, focused lift).
        pub const STATE: f32 = 0.200;
        /// `duration-300` (app card fade, progress width).
        pub const SLOW: f32 = 0.300;
        /// `toast-enter` keyframe.
        pub const TOAST: f32 = 0.160;
        /// `animate-pulse` period.
        pub const PULSE: f32 = 2.0;
        /// `animate-spin` period (Tailwind default 1 s linear).
        pub const SPIN: f32 = 1.0;
    }
}

/// Tailwind breakpoints from `tailwind.css` (`--breakpoint-*` in `@theme inline`), in design
/// points (the canvas [`apply`] lays out, not device pixels).
///
/// Only `sm:`/`md:`/`lg:` exist: they switch layouts for narrow canvases. Tailwind's `xl:`
/// (2560) and `2xl:` (3840) were only reachable by a raw 1440p/4K window; with the UI scale a
/// 16:9 screen is 1920 points wide at any resolution, and the only canvases past 2560 are
/// ultrawides, which get more room, never bigger type.
pub mod bp {
    /// `sm:` — 80 rem.
    pub const SM: f32 = 1280.0;
    /// `md:` — 96 rem.
    pub const MD: f32 = 1536.0;
    /// `lg:` — 120 rem: the design canvas width.
    pub const LG: f32 = 1920.0;

    /// The largest breakpoint whose `min-width` the canvas meets.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
    pub enum Step {
        #[default]
        Base,
        Sm,
        Md,
        Lg,
    }

    /// Tailwind's `min-width` resolution for the canvas width.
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

    /// Pick the value Tailwind would apply for `base: … sm: … md: … lg: …`. Pass the same
    /// value for variants Dioxus does not write.
    pub fn at(width: f32, base: f32, sm: f32, md: f32, lg: f32) -> f32 {
        match step(width) {
            Step::Base => base,
            Step::Sm => sm,
            Step::Md => md,
            Step::Lg => lg,
        }
    }

    /// `true` when the `sm:` variant applies.
    pub fn sm(width: f32) -> bool {
        step(width) >= Step::Sm
    }

    /// `true` when the `md:` variant applies.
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

fn card_grid_metrics(window_width: f32) -> (f32, f32, f32) {
    // Dioxus `CardGrid`: `gap-4 p-2`, `sm:gap-6 sm:p-4`, `md:gap-8 md:p-5` and the track
    // bounds `minmax(min(100%,14rem),18rem)` → `sm:minmax(18rem,22rem)`.
    if bp::md(window_width) {
        (32.0, 288.0, 352.0)
    } else if bp::sm(window_width) {
        (24.0, 288.0, 352.0)
    } else {
        (16.0, 224.0, 288.0)
    }
}

/// The layout width for one wrapped card-grid track (Dioxus's
/// `repeat(auto-fit, minmax(min(100%, 14rem), 18rem))` / `sm:minmax(18rem, 22rem)`).
///
/// `window_width` picks the responsive ramp; `content_width` is the width the grid actually has
/// to lay out in, after the screen's gutters and the grid's own padding. Pass the real content
/// width: sizing from the window overflows any screen that reserves side padding. Both the
/// profiles and apps grids use this with their own gutters, so the columns never disagree with
/// the row they sit in.
///
/// The result is floored: fractional track widths sum past the available row by a rounding
/// epsilon and drop a whole column at some sizes (800 pt did).
///
/// Note: CSS `auto-fit` collapses empty tracks, so a grid with *fewer items than columns* ends
/// up at `max_w` (352) wider than this returns. Pass the real item count with
/// [`card_width_for`] when the screen knows it.
#[allow(dead_code)]
pub fn card_width(window_width: f32, content_width: f32, columns: usize) -> f32 {
    card_width_for(window_width, content_width, columns, columns)
}

/// [`card_width`] with the number of cards that will actually be laid out, so `auto-fit` can
/// collapse the empty tracks Dioxus leaves out.
pub fn card_width_for(window_width: f32, content_width: f32, columns: usize, items: usize) -> f32 {
    let columns = columns.max(1);
    let items = items.max(1);
    let (gap, min_w, max_w) = card_grid_metrics(window_width);
    let avail = content_width.max(80.0);
    // CSS auto-repeats `minmax(min, max)` by the repeat's **max** track size when that size is
    // definite (`treating each track as its max track sizing function if that is definite`), so
    // `minmax(288px, 352px)` fits four tracks — not five — in 1752 pt at 1920.
    let fit = ((avail + gap) / (max_w + gap)).floor().max(1.0);
    // Then auto-fit collapses the tracks no item occupies; the occupied tracks share the row's
    // free space up to `max_w`, and the leftover is centred by `justify-content: center`.
    let n = fit.min(columns as f32).min(items as f32);
    ((avail - gap * (n - 1.0)) / n)
        .min(max_w)
        .max(min_w)
        .floor()
}

/// Set the app's global defaults on every view run: the UI scale ([`ui_scale`] through
/// Rune's page zoom), text colour, the focus ring and Enter activation for focused controls.
/// The pointer cursors belong to the input mode and are set by [`crate::input::pointer_cursor`].
///
/// Call once at the top of the root view. Buttons and cards override the ring offset/width
/// where Dioxus does (`focus_ring` on the element wins).
pub fn apply<S>(cx: &mut Cx<S>, zoom: &UiZoom) {
    // The one UI scale (module docs). Set on every run: a run that does not is unzoomed.
    let (k, device_scale) = zoom.next(cx.window_size(), cx.env().scale);
    zoom.zoom.set(k);
    zoom.device_scale.set(device_scale);
    cx.zoom(k);
    let c = palette();
    cx.foreground(c.foreground);
    // Dioxus: `outline-3 outline-offset-2 outline-foreground` on focused controls.
    cx.focus_ring(focus::WIDTH, focus::OFFSET, c.ring);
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
        // The tokens Dioxus reads from `@theme inline` all exist.
        assert!(c.secondary_foreground.r > 0.9);
        assert!(c.accent_foreground.r > 0.9);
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
        // `text-5xl sm:text-6xl md:text-7xl`.
        assert_eq!(type_::profile_page_title(1280.0 - 1.0).size, 48.0);
        assert_eq!(type_::profile_page_title(1280.0).size, 60.0);
        assert_eq!(type_::profile_page_title(1536.0).size, 72.0);
        assert_eq!(type_::profile_page_title(3840.0).size, 72.0);
        // `text-4xl sm:text-5xl`.
        assert_eq!(type_::section_page_title(800.0).size, 36.0);
        assert_eq!(type_::section_page_title(1280.0).size, 48.0);
        assert_eq!(type_::section_page_title(3840.0).size, 48.0);
        // `h-8 text-2xl leading-8 sm:h-9 sm:text-3xl sm:leading-9`.
        assert_eq!(type_::app_card_label(800.0).size, 24.0);
        assert_eq!(type_::app_card_label(800.0).line_px(), 32.0);
        assert_eq!(type_::app_card_label(1280.0).size, 30.0);
        assert_eq!(type_::app_card_label(1280.0).line_px(), 36.0);
    }

    #[test]
    fn type_ramp_matches_tailwind_line_heights() {
        // Tailwind's default line heights, or the explicit `leading-*` override.
        assert_eq!(type_::XS.line_px(), 16.0);
        assert_eq!(type_::SM.line_px(), 20.0);
        assert_eq!(type_::SM_RELAXED.line_px(), 24.0);
        assert_eq!(type_::BODY.line_px(), 24.0);
        assert_eq!(type_::BODY_RELAXED.line_px(), 28.0);
        assert_eq!(type_::BUTTON.line_px(), 16.0);
        assert_eq!(type_::BUTTON_LG.line_px(), 18.0);
        assert_eq!(type_::BUTTON_XL.line_px(), 20.0);
        assert_eq!(type_::BADGE.line_px(), 20.0);
        assert_eq!(type_::CARD_TITLE.line_px(), 32.0);
        assert_eq!(type_::DIALOG_TITLE.line_px(), 36.0);
        assert_eq!(type_::NUMPAD.line_px(), 24.0);
        assert_eq!(type_::PROGRESS.line_px(), 20.0);
        assert_eq!(type_::TOAST.line_px(), 24.0);
        assert_eq!(type_::PERSONA_NAME.line_px(), 40.0);
        assert_eq!(type_::APP_CARD_TITLE.line_px(), 30.0);
        // tracking-tight = -0.025em, tracking-wider = 0.05em.
        assert_eq!(type_::BADGE.tracking, 0.7);
        assert_eq!(type_::CARD_TITLE.tracking, -0.6);
        assert_eq!(type_::DIALOG_TITLE.tracking, -0.75);
        assert_eq!(type_::PERSONA_NAME.tracking, -0.9);
        assert_eq!(type_::XL4.tracking, -0.9);
        // Keycaps follow Tailwind's `font-mono`, not Bai Jamjuree.
        assert_eq!(type_::KEYCAP.family, rune::Family::Named(KEYCAP_FAMILY));
    }

    #[test]
    fn radius_scale_matches_tailwind_theme() {
        assert_eq!(radius::SM, 4.8);
        assert_eq!(radius::MD, 6.4);
        assert_eq!(radius::LG, 8.0);
        assert_eq!(radius::XL, 11.2);
        assert_eq!(radius::R2XL, 14.4);
        assert_eq!(radius::R3XL, 17.6);
        assert_eq!(radius::R4XL, 20.8);
    }

    #[test]
    fn card_width_collapses_empty_autofit_tracks() {
        // 1920: the 1752 pt grid content fits four 22 rem tracks, so every card reaches the cap
        // and a fifth card wraps instead of squeezing the row.
        assert_eq!(card_width_for(1920.0, 1752.0, 5, 4), 352.0);
        assert_eq!(card_width_for(1920.0, 1752.0, 5, 5), 352.0);
        // 1280 uses `sm:gap-6`; below `sm:` the tracks are the 14–18 rem ramp.
        assert!(card_width_for(1280.0, 1120.0, 5, 5) > 224.0);
        assert!(card_width_for(800.0, 712.0, 5, 3) <= 288.0);
        // auto-fit still collapses to `max_w` when fewer items occupy the row.
        assert_eq!(card_width_for(1920.0, 1752.0, 5, 2), 352.0);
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
