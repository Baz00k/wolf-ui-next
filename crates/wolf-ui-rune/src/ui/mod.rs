//! Shared primitives (button, card, badge, dialog shell, toast, progress, numpad...).
//! OWNER: theme agent.
//!
//! Every interactive primitive:
//! - takes a stable `key` (focus, tests and scenes target elements by it),
//! - is `.focusable(true)` with a `button` role and an accessible label,
//! - activates from pointer, touch, Space and Enter,
//! - shows the shared couch-distance focus ring (3–4 pt, 3–4 pt offset) driven by Rune's own
//!   focus state, plus a hover wash and a spring press scale.
//!
//! Call [`crate::theme::apply`] once at the top of the root view for the global text colour,
//! default focus ring, pointer cursor and Return activation.

pub mod badge;
pub mod button;
pub mod card;
pub mod dialog;
pub mod focusable;
pub mod numpad;
pub mod progress;
pub mod scene;
pub mod status_alert;
pub mod toast;

#[allow(unused_imports)]
pub use badge::{BadgeVariant, badge};
#[allow(unused_imports)]
pub use button::{Button, ButtonSize, ButtonVariant, button};
#[allow(unused_imports)]
pub use card::{
    card, card_content, card_footer, card_grid, card_header, card_trigger, card_trigger_disabled,
    card_trigger_tx,
};
#[allow(unused_imports)]
pub use dialog::{dialog, dialog_header, dialog_panel, dialog_with_footer};
#[allow(unused_imports)]
pub use focusable::{focusable, focusable_disabled, focusable_tx};
#[allow(unused_imports)]
pub use numpad::numpad;
#[allow(unused_imports)]
pub use progress::{ProgressTone, progress, progress_panel, skeleton, skeleton_line, spinner};
#[allow(unused_imports)]
pub use status_alert::{StatusAlertVariant, status_alert};
#[allow(unused_imports)]
pub use toast::{ToastKind, ToastMessage, Toasts, viewport};
