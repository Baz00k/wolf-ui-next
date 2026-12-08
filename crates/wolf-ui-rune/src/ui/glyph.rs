//! Icon strokes that the CPU renderer can paint.
//!
//! A turned element (`El::rotate` on anything but a leaf `Shape`) draws through an isolated
//! layer that only the GPU can turn (`NeedsGpu::TurnedLayer`). One on the first screen makes Rune
//! drop its CPU-first frame and wait for the GPU, which costs ~1.3 s of pipeline builds on
//! software Vulkan. Draw tilted bars as vector lines instead (see `docs/measurements.md`).

use rune::{Color, El, LineCap, Shape, el};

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
