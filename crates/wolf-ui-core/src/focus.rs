//! Spatial focus navigation: nearest-neighbour movement between focusable controls for gamepad,
//! arrow keys and the remote. No wrapping at an edge, and focus is trapped in an open modal.
//!
//! Candidates are the shown focusables (nonzero rect, enabled, not inert) of the screen on show
//! that lie at least a quarter of the smaller control's size into a 60° cone of the arrow. The
//! frame has two ordered areas, header above body: an arrow searches the origin's area, then
//! crosses to the next area that way with an 85° cone, then retries the origin's area the same
//! way.
//!
//! [`Focus`] decides from a snapshot of the frame on screen. The caller stores layout reads into it
//! and applies what it returns: a key to focus (with the [`ScrollTarget`] that reveals it), a page
//! to scroll, or a request to read the frame again first.

mod activation;
mod scroll;
mod search;
mod state;

pub use activation::ActivationEcho;
pub use scroll::ScrollTarget;
pub use state::{Focus, Navigation, Node, PageTarget, Pointer, PointerFocus, Scope};

/// A box on screen: `[x, y, width, height]` in logical points.
pub type Rect = [f32; 4];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavDirection {
    Up,
    Down,
    Left,
    Right,
}

#[cfg(test)]
mod tests;
