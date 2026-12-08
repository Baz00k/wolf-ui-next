//! Icon strokes that the CPU renderer can paint.
//!
//! A turned element (`El::rotate` on anything but a leaf `Shape`) draws through an isolated
//! layer that only the GPU can turn (`NeedsGpu::TurnedLayer`). One on the first screen makes Rune
//! drop its CPU-first frame and wait for the GPU, which costs ~1.3 s of pipeline builds on
//! software Vulkan. Draw tilted bars as vector lines instead (see `docs/measurements.md`).

use rune::{Color, El, LineCap, Shape, el};

/// A Heroicons solid glyph drawn verbatim from its SVG `d` on the icon's own 20×20 view box and
/// scaled to `size`, the shape Dioxus renders through `dioxus-free-icons` (`hi_solid_icons`).
///
/// Sub-paths share an even-odd fill, matching the icon's `fill_rule="evenodd"`, so cut-outs (the
/// play wedge, the cog hub) stay transparent instead of painting over what is behind them.
pub fn heroicon(paths: &[&str], size: f32, color: Color) -> El {
    let mut shape = Shape::new().view_box(20.0, 20.0);
    for path in paths {
        shape = shape.fill_svg_with(path, rune::FillRule::EvenOdd, color);
    }
    el().key("icon").size(size, size).a11y_hidden().child(
        el().key("glyph")
            .size(size, size)
            .a11y_hidden()
            .shape(shape),
    )
}

/// A pill `length` long and `width` thick, centred on (`cx`, `cy`) and turned `angle` radians
/// clockwise: what `el().size(length, width).radius(width / 2).rotate(angle)` drew.
pub fn bar(
    shape: Shape,
    (cx, cy): (f32, f32),
    length: f32,
    width: f32,
    angle: f32,
    color: Color,
) -> Shape {
    let half = (length - width).max(0.0) * 0.5;
    let (dx, dy) = (half * angle.cos(), half * angle.sin());
    shape.line(
        [cx - dx, cy - dy],
        [cx + dx, cy + dy],
        width,
        LineCap::Round,
        color,
    )
}

/// A leaf element of `size`×`size` that paints `shape` in its own points.
pub fn layer(key: &'static str, size: f32, shape: Shape) -> El {
    el().key(key)
        .absolute(0.0, 0.0)
        .size(size, size)
        .shape(shape)
}

#[cfg(test)]
mod tests {
    /// Guard for the launch regression (rune#4540): `El::rotate` on anything but a leaf `Shape`
    /// makes the first frame wait ~1.3 s for the GPU on software Vulkan. Draw tilted strokes with
    /// [`super::bar`]. The spinner's `Beat::rotate` is the one allowed turn: it never shows on the
    /// first screen (profiles loads with skeletons).
    #[test]
    fn no_element_rotation_outside_the_spinner() {
        // Concatenated at compile time so this test's own scan line never contains the needle
        // (rustfmt splits long conditions onto their own lines).
        let needle = concat!(".rot", "ate(");
        let mut offenders = Vec::new();
        let mut stack = vec![std::path::PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src"
        ))];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                // Built at runtime so this guard's own source does not match itself.
                let needle = [".ro", "tate("].concat();
                for (n, line) in text.lines().enumerate() {
                    if line.contains(&needle)
                        && !line.contains("Beat::new")
                        && !line.trim_start().starts_with("//")
                    {
                        offenders.push(format!("{}:{}", path.display(), n + 1));
                    }
                }
            }
        }
        assert!(
            offenders.is_empty(),
            "El::rotate forces the GPU first frame: {offenders:?}"
        );
    }
}
