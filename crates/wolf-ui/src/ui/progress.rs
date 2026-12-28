//! Loading and progress feedback: progress bars, the indeterminate spinner and skeletons.
//!
//! The spinner and skeleton animate on Rune's shared render clock (a repeating keyframe sequence,
//! display-rate paced, reduced-motion aware); nothing polls while the screen is idle.

use rune::{Beat, Color, Easing, El, Sequence, Shape, TextStyle, el, row, text};

use crate::theme::{motion, palette, radius};

/// A determinate bar. `value` is clamped to `0..=100`; width animates on the state spring.
pub fn progress(value: u8) -> El {
    let c = palette();
    let value = value.min(100) as f32;
    el().test_id("progress")
        .role("progressbar")
        .range_value(value as f64, 0.0, 100.0)
        .w_full()
        .h(6.0)
        .radius(radius::FULL)
        .fill(c.track)
        .clip_rounded(radius::FULL)
        .child(
            el().a11y_hidden()
                .h_full()
                .w_frac(value / 100.0)
                .radius(radius::FULL)
                .fill(c.warning_text)
                .motion(motion::STATE),
        )
}

/// A whole percentage whose width never changes, so nothing beside it moves while it counts: a
/// cell per digit, then "%". The bundled font has no tabular figures, so a cell is as wide as the
/// widest digit it can hold (only ever a 1 in the hundreds).
pub fn percent(value: u8, font: TextStyle, color: Color) -> El {
    let value = value.min(100);
    let glyph = |c: char| text(c.to_string()).font(font).color(color);
    let cell = |key: &'static str, em: f32, digit: Option<u8>| {
        let cell = el().key(key).w(font.size * em + font.tracking).center();
        match digit {
            Some(digit) => cell.child(glyph(char::from(b'0' + digit))),
            None => cell,
        }
    };
    row()
        .key("percent")
        .a11y_hidden()
        .child(cell("hundreds", 0.4, (value == 100).then_some(1)))
        .child(cell("tens", 0.68, (value >= 10).then_some(value / 10 % 10)))
        .child(cell("ones", 0.68, Some(value % 10)))
        .child(glyph('%'))
}

const TAU: f32 = std::f32::consts::TAU;

/// `segments` points along an arc from `from` through `sweep` radians, on a radius centred in a
/// `size` box.
fn circle_points(size: f32, radius: f32, segments: usize, from: f32, sweep: f32) -> Vec<[f32; 2]> {
    let c = size / 2.0;
    (0..=segments)
        .map(|i| {
            let t = from + sweep * (i as f32 / segments as f32);
            [c + radius * t.cos(), c + radius * t.sin()]
        })
        .collect()
}

const SPIN: &[Beat] = &[
    Beat::new(0.0),
    // One linear revolution per second.
    Beat::new(1.0).rotate(TAU).easing(Easing::LINEAR),
];

/// An indeterminate spinner: a 32 pt ring in `color` at 30 % alpha with the top quarter at full
/// colour, turning once per second. `size` replaces the default 32 pt box.
pub fn spinner(size: f32, color: Color) -> El {
    let size = size.max(4.0);
    // The ring's stroke stays 2 pt at every box size.
    let width = 2.0;
    let radius = (size / 2.0 - width / 2.0).max(0.5);
    // The lit arc covers the top 90°: -135° to -45° in screen coordinates.
    let ring = circle_points(size, radius, 64, 0.0, TAU);
    let arc = circle_points(size, radius, 24, -TAU * 3.0 / 8.0, TAU / 4.0);
    let shape = Shape::new()
        .stroke_with(ring, true, width, rune::LineCap::Butt, color.alpha(0.3))
        .stroke_with(arc, false, width, rune::LineCap::Butt, color);
    // The shape sits on the turning element itself: Rune turns a childless shape directly, but
    // draws one with children through an offscreen layer that its CPU painter can't paint.
    el().key("spinner")
        .size(size, size)
        .a11y_hidden()
        .sequence(Sequence::new(SPIN).repeating())
        .shape(shape)
}

/// The glyph slot before a control's label: its `icon`, or the spinner in the same box while its
/// action runs. The label stays, so the control looks the same size and nothing in it moves.
pub fn glyph_or_spinner(icon: El, busy: bool, color: Color) -> El {
    if busy { spinner(20.0, color) } else { icon }
}

const PULSE: &[Beat] = &[
    // A 2 s opacity pulse: 1 → 0.5 → 1.
    Beat::new(0.0).opacity(1.0),
    Beat::new(1.0).opacity(0.5).easing(Easing::EASE_IN_OUT),
    Beat::new(2.0).opacity(1.0).easing(Easing::EASE_IN_OUT),
];

/// The same 2 s pulse on a whole surface. The loop stops when the element leaves the tree, so a
/// loaded screen draws no frames.
pub fn pulse(el: El) -> El {
    el.sequence(Sequence::new(PULSE).repeating())
}

/// A placeholder block. Still by default: screens that pulse the whole card put [`pulse`] on the
/// card instead, so nested blocks don't multiply the opacity animation.
pub fn skeleton_still(width: f32, height: f32) -> El {
    let c = palette();
    el().a11y_hidden()
        .w(width)
        .h(height)
        .radius(radius::MD)
        .fill(c.muted)
}
