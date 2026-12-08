//! Loading and progress feedback: progress bars, the indeterminate spinner and skeletons.
//!
//! Port of `crates/wolf-ui/src/components/primitives/{progress,spinner,skeleton}.rs`. The
//! spinner and skeleton animate on Rune's shared render clock (a repeating keyframe sequence,
//! display-rate paced, reduced-motion aware); nothing polls while the screen is idle.

use rune::{Beat, Color, Easing, El, Sequence, Shape, col, el, row, text};

use crate::theme::{border, motion, palette, radius, space, type_};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProgressTone {
    #[default]
    Primary,
    Warning,
}

impl ProgressTone {
    fn border(self) -> Color {
        let c = palette();
        match self {
            ProgressTone::Primary => c.primary.alpha(0.3),
            // Dioxus `border-yellow-300/30`.
            ProgressTone::Warning => c.warning_text.alpha(0.3),
        }
    }

    fn panel_fill(self) -> Color {
        let c = palette();
        match self {
            ProgressTone::Primary => c.primary.alpha(0.1),
            // Dioxus `bg-yellow-300/10` (not the badge's yellow-400/10).
            ProgressTone::Warning => c.progress_warning_soft,
        }
    }

    fn label_color(self) -> Color {
        let c = palette();
        match self {
            ProgressTone::Primary => c.foreground,
            // Dioxus `truncate text-yellow-100`.
            ProgressTone::Warning => c.warning_text_soft,
        }
    }

    fn value_color(self) -> Color {
        let c = palette();
        match self {
            ProgressTone::Primary => c.foreground,
            // Dioxus `shrink-0 tabular-nums text-yellow-200`.
            ProgressTone::Warning => c.warning_value,
        }
    }

    fn fill(self) -> Color {
        let c = palette();
        match self {
            ProgressTone::Primary => c.primary,
            // Dioxus `bg-yellow-300`.
            ProgressTone::Warning => c.warning_text,
        }
    }
}

/// A determinate bar. `value` is clamped to `0..=100`; width animates on the state spring.
pub fn progress(value: u8, tone: ProgressTone) -> El {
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
                .fill(tone.fill())
                .motion(motion::STATE),
        )
}

/// Labelled progress row: `Installing…` and `42 %` above the bar.
pub fn progress_panel(label: impl Into<String>, progress_value: u8, tone: ProgressTone) -> El {
    let value = progress_value.min(100);
    let label = label.into();
    col()
        .key(format!("progress-panel-{label}"))
        .w_full()
        .radius(radius::LG)
        .border(border::HAIRLINE, tone.border())
        .fill(tone.panel_fill())
        .px(space::S4)
        .py(space::S3)
        .child(
            row()
                .key("progress-heading")
                .w_full()
                .justify_between()
                .gap(space::S4)
                .child(
                    text(label)
                        .key("label")
                        .font(type_::PROGRESS)
                        .color(tone.label_color())
                        .truncate(),
                )
                .child(
                    text(format!("{value}%"))
                        .key("value")
                        .font(type_::PROGRESS)
                        .color(tone.value_color()),
                ),
        )
        .child(
            el().key("bar")
                .w_full()
                .mt(space::S2)
                .child(progress(value, tone)),
        )
}

const TAU: f32 = std::f32::consts::TAU;

/// A full-circle ring of `segments` points, centred in a `size` box at `radius` (element units).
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
    // Dioxus `animate-spin`: one linear revolution per second.
    Beat::new(1.0).rotate(TAU).easing(Easing::LINEAR),
];

/// An indeterminate spinner, matching Dioxus `h-8 w-8 animate-spin rounded-full border-2
/// border-current/30 border-t-current`: a 32 pt ring in the current colour at 30 % alpha with
/// the top quarter at full colour, turning once per second. `color` is Dioxus's `currentColor`;
/// `size` replaces the default 32 pt box (Dioxus callers pass `h-5 w-5` etc.).
pub fn spinner(size: f32, color: Color) -> El {
    spinner_keyed("spinner", size, color)
}

/// [`spinner`] with an explicit key, for a screen that shows more than one.
pub fn spinner_keyed(key: impl Into<String>, size: f32, color: Color) -> El {
    let size = size.max(4.0);
    // CSS `border-2` is 2 physical points regardless of the box size.
    let width = 2.0;
    let radius = (size / 2.0 - width / 2.0).max(0.5);
    // The top border of a CSS circle spans the top 90°: -135° to -45° in screen coordinates.
    let ring = circle_points(size, radius, 64, 0.0, TAU);
    let arc = circle_points(size, radius, 24, -TAU * 3.0 / 8.0, TAU / 4.0);
    let shape = Shape::new()
        .stroke_with(ring, true, width, rune::LineCap::Butt, color.alpha(0.3))
        .stroke_with(arc, false, width, rune::LineCap::Butt, color);
    el().key(key)
        .size(size, size)
        .a11y_hidden()
        .sequence(Sequence::new(SPIN).repeating())
        .child(el().size(size, size).shape(shape))
}

const PULSE: &[Beat] = &[
    // Dioxus `animate-pulse`: 2 s, opacity 1 → 0.5 → 1.
    Beat::new(0.0).opacity(1.0),
    Beat::new(1.0).opacity(0.5).easing(Easing::EASE_IN_OUT),
    Beat::new(2.0).opacity(1.0).easing(Easing::EASE_IN_OUT),
];

/// The Dioxus `animate-pulse` curve on a whole surface (`Skeleton`'s base class, and the
/// `animate-pulse` loading cards carry). The loop stops when the element leaves the tree, so a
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

/// A pulsing placeholder block, sized to stand in for the content it replaces.
pub fn skeleton(width: f32, height: f32) -> El {
    pulse(skeleton_still(width, height))
}

/// A skeleton that fills its parent's width.
pub fn skeleton_line(height: f32) -> El {
    pulse(skeleton_still(1.0, height).w_full())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_clamps_to_100() {
        fn view(_: &(), _: &mut rune::Cx<()>) -> El {
            progress(200, ProgressTone::Primary)
        }
        let mut rt = rune::Runtime::new((), view, (300.0, 100.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        let bar = rt
            .elements()
            .into_iter()
            .find(|e| e.test_id.as_deref() == Some("progress"))
            .unwrap();
        assert_eq!(bar.role, "progressbar");
        assert!(!rt.animating, "clamped width should settle");
    }

    #[test]
    fn progress_bar_matches_the_dioxus_metrics() {
        let c = palette();
        fn view(_: &(), _: &mut rune::Cx<()>) -> El {
            col().w_full().child(progress(35, ProgressTone::Primary))
        }
        let mut rt = rune::Runtime::new((), view, (400.0, 100.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        let bar = rt
            .elements()
            .into_iter()
            .find(|e| e.test_id.as_deref() == Some("progress"))
            .expect("progress");
        assert_eq!(bar.rect[2], 400.0, "bar spans the panel width");
        assert_eq!(bar.rect[3], 6.0, "h-1.5");
        assert_eq!(bar.radius, radius::FULL, "rounded-full");
        assert_eq!(bar.fill, c.track, "bg-background/80 track");
    }

    #[test]
    fn warning_panel_uses_the_yellow_ramp() {
        let c = palette();
        fn view(_: &(), _: &mut rune::Cx<()>) -> El {
            col()
                .size(500.0, 200.0)
                .child(progress_panel("Updating", 42, ProgressTone::Warning))
        }
        let mut rt = rune::Runtime::new((), view, (520.0, 220.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        let elements = rt.elements();
        let panel = elements
            .iter()
            .find(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("progress-panel"))
            })
            .expect("panel");
        assert_eq!(panel.border_color, Some(c.warning_text.alpha(0.3)));
        assert_eq!(panel.fill, c.progress_warning_soft);
        let label = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("label"))
            .expect("label");
        assert_eq!(
            label.text_color,
            Some(c.warning_text_soft),
            "text-yellow-100"
        );
        let value = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("value"))
            .expect("value");
        assert_eq!(value.text_color, Some(c.warning_value), "text-yellow-200");
    }

    #[test]
    fn spinner_is_a_32pt_ring_turning_once_a_second() {
        #[derive(Default)]
        struct S {
            show: bool,
        }
        fn view(s: &S, _: &mut rune::Cx<S>) -> El {
            if s.show {
                el().size(64.0, 64.0)
                    .child(spinner(32.0, crate::theme::palette().foreground))
            } else {
                el()
            }
        }
        let mut rt = rune::Runtime::new(
            S { show: true },
            view,
            (80.0, 80.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let ring = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("spinner"))
            .expect("spinner");
        assert_eq!((ring.rect[2], ring.rect[3]), (32.0, 32.0));
        assert!(rt.animating, "the spinner runs on the render clock");

        rt.update(|s, _| s.show = false);
        // Rune fades a removed element out over ~0.24 s; after that the runtime is idle.
        for _ in 0..30 {
            rt.frame(0.016);
        }
        assert!(!rt.animating, "no spinner, no frames");
    }

    #[test]
    fn skeleton_pulses_to_half_opacity_and_stops_when_loading_ends() {
        let c = palette();
        #[derive(Default)]
        struct S {
            show: bool,
        }
        fn view(s: &S, _: &mut rune::Cx<S>) -> El {
            if s.show {
                el().size(200.0, 80.0).child(skeleton(100.0, 16.0))
            } else {
                el()
            }
        }
        let mut rt = rune::Runtime::new(
            S { show: true },
            view,
            (220.0, 100.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let block = |rt: &rune::Runtime<S>| {
            rt.elements()
                .into_iter()
                .find(|e| e.fill == c.muted && e.rect[2] == 100.0)
                .expect("skeleton")
        };
        assert_eq!(block(&rt).opacity, 1.0);
        rt.frame(1.0);
        let mid = block(&rt).opacity;
        assert!(
            (mid - 0.5).abs() < 0.06,
            "halfway through the 2 s pulse: {mid}"
        );
        assert!(rt.animating);

        rt.update(|s, _| s.show = false);
        // Rune fades a removed element out over ~0.24 s; after that the runtime is idle.
        for _ in 0..30 {
            rt.frame(0.016);
        }
        assert!(!rt.animating, "the shimmer stops with the skeleton");
    }
}
