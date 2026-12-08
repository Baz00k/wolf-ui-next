//! Profile PIN gate: the keypad shown before entering a PIN-protected profile
//! (`crates/wolf-ui/src/components/pin_dialog.rs` + `profiles_grid.rs`'s `PinInputDialog`).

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
        super::dismiss,
        pin::body(s),
        footer,
    )
}
