use std::collections::HashMap;

use super::state::Node;

/// One scroll reveal.
#[derive(Debug, Clone)]
pub struct ScrollTarget {
    /// The scroll viewport's key, or its path when unkeyed.
    pub viewport: String,
    /// Target `[x, y]` offsets. Axes the viewport does not scroll keep their current offset.
    pub offset: [f32; 2],
}

/// The nearest scroll viewport ancestor of `element` (`node_at` finds a node by path), and the
/// offsets it needs to reveal it. `None` when there is no scroll viewport.
///
/// Rects and `scrolled` are presented values, so the content position (`rect + scrolled`) is
/// stable while a glide runs. That lets key repeat retarget from the frame on screen without
/// jitter: each press asks from the element's own place, not from a stale offset.
pub(super) fn reveal_target<'a>(
    element: &Node<'a>,
    node_at: impl Fn(&str) -> Option<Node<'a>>,
    margins: &HashMap<String, f32>,
) -> Option<ScrollTarget> {
    let mut path = element.path;
    let viewport = loop {
        path = path.rsplit_once('/')?.0;
        let node = node_at(path)?;
        if node.scroll_axes[0] || node.scroll_axes[1] {
            break node;
        }
    };
    let viewport_key = viewport.key.unwrap_or(viewport.path).to_owned();
    let margin = margins.get(&viewport_key).copied().unwrap_or(0.0);

    let mut offset = [0.0; 2];
    for axis in 0..2 {
        let current = element.scrolled[axis] - viewport.scrolled[axis];
        offset[axis] = current;
        if !viewport.scroll_axes[axis] {
            continue;
        }
        let content = (element.rect[axis] + element.scrolled[axis])
            - (viewport.rect[axis] + viewport.scrolled[axis]);
        let extent = element.rect[axis + 2];
        let viewport_extent = viewport.rect[axis + 2];
        // A card that cannot fit the padded band keeps as much padding as fits, so a tall
        // focused card still shows whole instead of losing its top to the padding.
        let margin = margin.min(((viewport_extent - extent).max(0.0)) / 2.0);
        offset[axis] = reveal_offset(current, content, extent, viewport_extent, margin);
    }
    Some(ScrollTarget {
        viewport: viewport_key,
        offset,
    })
}

/// Nearest placement (already-visible and taller-than-viewport elements stay put; otherwise
/// align to the edge the element crossed, with the viewport's padding). The caller clamps to the
/// content's ends.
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
