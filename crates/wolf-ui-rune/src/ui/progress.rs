//! Loading and progress feedback: progress bars, the indeterminate spinner and skeletons.
//!
//! Port of `crates/wolf-ui/src/components/primitives/{progress,spinner,skeleton}.rs`. The
//! spinner and skeleton animate on Rune's shared render clock (a repeating keyframe sequence,
//! display-rate paced, reduced-motion aware); nothing polls while the screen is idle.

use std::sync::LazyLock;

use rune::{Beat, Color, Easing, El, Sequence, Shape, col, el, row, text};

use crate::theme::{motion, palette, radius, space, type_};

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
            ProgressTone::Warning => c.warning.alpha(0.3),
        }
    }

    fn panel_fill(self) -> Color {
        let c = palette();
        match self {
            ProgressTone::Primary => c.primary.alpha(0.1),
            ProgressTone::Warning => c.warning.alpha(0.1),
        }
    }

    fn text(self) -> Color {
        let c = palette();
        match self {
            ProgressTone::Primary => c.foreground,
            ProgressTone::Warning => c.warning_text,
        }
    }

    fn fill(self) -> Color {
        let c = palette();
        match self {
            ProgressTone::Primary => c.primary,
            ProgressTone::Warning => c.warning,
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
    let c = palette();
    let label = label.into();
    col().key(format!("progress-panel-{label}"))
        .w_full()
        .radius(radius::LG)
        .border(1.0, tone.border())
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
                        .color(tone.text())
                        .truncate(),
                )
                .child(
                    text(format!("{value}%"))
                        .key("value")
                        .font(type_::PROGRESS)
                        .color(if tone == ProgressTone::Warning {
                            c.warning_text
                        } else {
                            c.foreground
                        }),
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

static SPIN_ARC: LazyLock<Vec<[f32; 2]>> = LazyLock::new(|| {
    // A 3/4 circle at radius 9 in a 24 pt box, round caps.
    let n = 48;
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32 * (TAU * 0.75);
            [12.0 + 9.0 * t.cos(), 12.0 + 9.0 * t.sin()]
        })
        .collect()
});

const SPIN: &[Beat] = &[
    Beat::new(0.0),
    Beat::new(0.9).rotate(TAU).easing(Easing::LINEAR),
];

/// An indeterminate spinner: a 3/4 arc turning once per 900 ms on the render clock.
pub fn spinner(size: f32, color: Color) -> El {
    el().key("spinner")
        .size(size, size)
        .a11y_hidden()
        .sequence(Sequence::new(SPIN).repeating())
        .child(el().key("arc").size(size, size).shape(Shape::new().stroke(
            SPIN_ARC.clone(),
            (size / 8.0).max(2.0),
            color,
        )))
}

const PULSE: &[Beat] = &[
    Beat::new(0.0).opacity(1.0),
    Beat::new(0.7).opacity(0.45).easing(Easing::EASE_IN_OUT),
    Beat::new(1.4).opacity(1.0).easing(Easing::EASE_IN_OUT),
];

/// A pulsing placeholder block, sized to stand in for the content it replaces.
pub fn skeleton(width: f32, height: f32) -> El {
    let c = palette();
    el().a11y_hidden()
        .w(width)
        .h(height)
        .radius(radius::MD)
        .fill(c.muted)
        .sequence(Sequence::new(PULSE).repeating())
}

/// A skeleton that fills its parent's width.
pub fn skeleton_line(height: f32) -> El {
    let c = palette();
    el().a11y_hidden()
        .w_full()
        .h(height)
        .radius(radius::MD)
        .fill(c.muted)
        .sequence(Sequence::new(PULSE).repeating())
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
}
