use std::collections::HashMap;

use super::state::Control;

#[derive(Debug, Clone)]
pub struct ScrollTarget {
    /// The scroll viewport's key.
    pub viewport: String,
    /// Target `[x, y]` offsets. Axes the viewport does not scroll keep their current offset.
    pub offset: [f32; 2],
}

/// The offsets of `control`'s scroll viewport that reveal it, or `None` outside one.
///
/// Rects and `scrolled` are presented values, so `rect + scrolled` is stable while a glide runs
/// and key repeat can retarget from the frame on screen without jitter.
pub(super) fn reveal_target(
    control: &Control<'_>,
    margins: &HashMap<String, f32>,
) -> Option<ScrollTarget> {
    let viewport = control.viewport.as_ref()?;
    let margin = margins.get(viewport.key).copied().unwrap_or(0.0);

    let mut offset = [0.0; 2];
    for axis in 0..2 {
        let current = control.scrolled[axis] - viewport.scrolled[axis];
        offset[axis] = current;
        if !viewport.axes[axis] {
            continue;
        }
        let content = (control.rect[axis] + control.scrolled[axis])
            - (viewport.rect[axis] + viewport.scrolled[axis]);
        let extent = control.rect[axis + 2];
        let viewport_extent = viewport.rect[axis + 2];
        // A card that cannot fit the padded band keeps as much padding as fits, so a tall
        // focused card still shows whole instead of losing its top to the padding.
        let margin = margin.min(((viewport_extent - extent).max(0.0)) / 2.0);
        offset[axis] = reveal_offset(current, content, extent, viewport_extent, margin);
    }
    Some(ScrollTarget {
        viewport: viewport.key.to_owned(),
        offset,
    })
}

/// Nearest placement: an already-visible or taller-than-viewport element stays put; otherwise
/// align the edge it crossed, inside the viewport's padding. The caller clamps to content ends.
pub(super) fn reveal_offset(current: f32, top: f32, size: f32, viewport: f32, margin: f32) -> f32 {
    let margin = margin.max(0.0);
    let start = current + margin;
    let end = current + viewport - margin;
    let bottom = top + size;
    if top >= start && bottom <= end {
        return current;
    }
    if top <= start && bottom >= end {
        return current;
    }
    if top < start {
        top - margin
    } else {
        bottom - viewport + margin
    }
}
