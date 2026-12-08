//! Profile PIN gate: the keypad shown before entering a PIN-protected profile
//! (`crates/wolf-ui/src/components/pin_dialog.rs` + `profiles_grid.rs`'s `PinInputDialog`).
//!
//! A right PIN navigates into the profile; a wrong one closes the prompt and shows an error
//! toast, matching `profiles_grid.rs` (the Dioxus `PinInputDialog` has no inline error slot).

use rune::{Cx, El, Tx};

use crate::state::State;

use super::{close, pin};

pub(super) fn view(s: &State, _cx: &mut Cx<State>, profile_id: &str) -> El {
    let description = s
        .domain
        .profiles_ready()
        .and_then(|data| data.find(profile_id))
        .map(|profile| format!("Enter the PIN for {}", profile.name))
        .unwrap_or_else(|| "Enter the profile PIN".to_string());

    let footer = pin::buttons(
        s,
        "Unlock",
        |s: &mut State, tx: &mut Tx| {
            close(s, tx);
        },
        super::submit_pin,
    );
    pin::pin_dialog(
        "Profile PIN required",
        Some(description),
        |s: &mut State, tx: &mut Tx| {
            close(s, tx);
        },
        pin::body(s),
        footer,
    )
}
