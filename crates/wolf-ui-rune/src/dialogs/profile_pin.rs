//! Profile PIN gate: the keypad shown before entering a PIN-protected profile
//! (`crates/wolf-ui/src/components/pin_dialog.rs` + `profiles_grid.rs`'s `PinInputDialog`).
//!
//! A right PIN navigates into the profile; a wrong one closes the prompt and shows an error
//! toast, matching `profiles_grid.rs` (the Dioxus `PinInputDialog` has no inline error slot).

use rune::{El, Tx};

use crate::state::{Screen, State};

use super::{Dialog, close, pin};

pub(super) fn view(s: &State, profile_id: &str, digits: &[i64]) -> El {
    let description = s
        .domain
        .profiles_ready()
        .and_then(|data| data.find(profile_id))
        .map(|profile| format!("Enter the PIN for {}", profile.name))
        .unwrap_or_else(|| "Enter the profile PIN".to_string());

    let footer = pin::buttons(digits, "Unlock", cancel, submit);
    pin::pin_dialog(
        "Profile PIN required",
        description,
        cancel,
        pin::body(digits.len()),
        footer,
    )
}

fn cancel(s: &mut State, tx: &mut Tx) {
    close(s, tx);
}

/// Unlock: a right PIN enters the profile, a wrong one closes the gate with an error toast.
fn submit(s: &mut State, tx: &mut Tx) {
    let Some(Dialog::ProfilePin { profile_id, pin }) = &s.dialogs.open else {
        return;
    };
    if pin.is_empty() {
        return;
    }
    let profile_id = profile_id.clone();
    let matches = crate::domain::app_actions::profile_pin_matches(
        s.domain.profile_pin(&profile_id).as_ref(),
        pin,
    );
    close(s, tx);
    if matches {
        crate::screens::navigate(s, tx, Screen::ProfileApps { profile_id });
    } else {
        // Dioxus (`profiles_grid.rs`): a wrong profile PIN closes the prompt and shows an error
        // toast, rather than keeping the keypad open with inline feedback.
        s.toasts.push(
            tx,
            crate::ui::toast::ToastKind::Error,
            crate::domain::app_actions::INCORRECT_PIN_MESSAGE,
            None,
        );
    }
}
