//! Shared primitives: button, card, badge, dialog shell, toast, progress, numpad.
//!
//! Every interactive primitive:
//! - takes a stable `key` (focus, tests and scenes target elements by it),
//! - is `.focusable(true)` with a `button` role and an accessible label,
//! - activates from pointer, touch, Space and Enter,
//! - is built on [`interactive::interactive`], which defines the rest, focused and disabled
//!   looks once. Focus is the only highlight: hovering a control focuses it, so no control
//!   paints a separate hover style. Press feedback (a spring scale) answers the press, not a
//!   state.
//!
//! Call [`crate::theme::apply`] once at the top of the root view for the global text colour,
//! default focus ring and Return activation.

pub mod badge;
pub mod button;
pub mod card;
pub mod card_grid;
pub mod dialog;
pub mod icon;
pub mod interactive;
pub mod list;
pub mod numpad;
pub mod progress;
pub mod status_alert;
pub mod toast;

pub use badge::{BadgeVariant, badge};
pub use button::{Button, ButtonSize, ButtonVariant};
pub use card::{card, card_trigger};
pub use numpad::numpad;
pub use progress::{glyph_or_spinner, percent, progress, pulse, skeleton_still, spinner};
pub use status_alert::{StatusAlertVariant, status_alert};
