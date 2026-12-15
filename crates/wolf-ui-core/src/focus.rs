//! Spatial focus navigation between focusable controls for gamepad, arrow keys and the remote.
//! Focus does not wrap at an edge and is trapped in an open modal.
//!
//! Candidates are the shown focusables (nonzero rect, enabled, not inert) of the current screen
//! at least a quarter of the smaller control's size into a 60° cone of the arrow. The frame has
//! two ordered areas, header above body: an arrow searches the origin's area, then crosses to the
//! next area that way with an 85° cone, then retries the origin's area the same way.
//!
//! [`Focus`] decides from a snapshot of the frame on screen; the caller stores reads of it as
//! [`Control`]s and applies the returned focus key, scroll page, or reread request.

mod activation;
mod screen;
mod scroll;
mod search;
mod state;

pub use activation::ActivationEcho;
pub use screen::{OwedEntry, StandIn};
pub use scroll::ScrollTarget;
pub use search::Area;
pub use state::{Control, Focus, Navigation, PageTarget, Pointer, PointerFocus, Viewport};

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
