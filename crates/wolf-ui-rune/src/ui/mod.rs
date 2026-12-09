//! Shared primitives (button, card, badge, dialog shell, toast, progress, numpad...).
//! OWNER: theme agent.
//!
//! Every interactive primitive:
//! - takes a stable `key` (focus, tests and scenes target elements by it),
//! - is `.focusable(true)` with a `button` role and an accessible label,
//! - activates from pointer, touch, Space and Enter,
//! - is built on [`interactive::interactive`], which defines the rest, focused and disabled
//!   looks once. Focus is the only highlight: hovering a control focuses it, so nothing paints
//!   a separate hover style. Press feedback (a spring scale) stays.
//!
//! Call [`crate::theme::apply`] once at the top of the root view for the global text colour,
//! default focus ring, pointer cursor and Return activation.

pub mod badge;
pub mod button;
pub mod card;
pub mod dialog;
pub mod focusable;
pub mod glyph;
pub mod interactive;
pub mod numpad;
pub mod progress;
pub mod scene;
pub mod status_alert;
pub mod toast;

#[allow(unused_imports)]
pub use badge::{BadgeVariant, badge};
#[allow(unused_imports)]
pub use button::{Button, ButtonSize, ButtonVariant};
#[allow(unused_imports)]
pub use card::{card, card_trigger, card_trigger_tx};
#[allow(unused_imports)]
pub use dialog::{dialog_panel, dialog_with_footer};
#[allow(unused_imports)]
pub use focusable::focusable_tx;
#[allow(unused_imports)]
pub use numpad::numpad;
#[allow(unused_imports)]
pub use progress::{
    ProgressTone, progress, progress_panel, pulse, skeleton, skeleton_line, skeleton_still,
    spinner, spinner_keyed,
};
#[allow(unused_imports)]
pub use status_alert::{StatusAlertVariant, status_alert};
#[allow(unused_imports)]
pub use toast::{ToastKind, ToastMessage, Toasts, viewport};
