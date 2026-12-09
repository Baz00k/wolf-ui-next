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
pub mod icon;
pub mod interactive;
pub mod list;
pub mod numpad;
pub mod progress;
pub mod scene;
pub mod status_alert;
pub mod toast;

#[allow(unused_imports)]
pub use badge::{BadgeVariant, badge, badge_with_icon};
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

#[cfg(test)]
mod tests {
    /// Guard for the launch regression (rune#4540): `El::rotate` on anything but a leaf `Shape`
    /// makes the first frame wait ~1.3 s for the GPU on software Vulkan. Draw tilted strokes as
    /// vector lines instead (see `docs/measurements.md`). The spinner's `Beat::rotate` is the one
    /// allowed turn: it never shows on the first screen (profiles loads with skeletons).
    #[test]
    fn no_element_rotation_outside_the_spinner() {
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
