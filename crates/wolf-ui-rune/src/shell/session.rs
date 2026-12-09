//! The End session control in the header. It opens [`Dialog::EndSession`], the confirmation in
//! `dialogs::end_session` (port of `crates/wolf-ui/src/components/session_controls.rs`).

use rune::{El, Tx};

use crate::dialogs::Dialog;
use crate::state::State;
use crate::theme::{bp, palette};
use crate::ui::icon::{Icon, icon};

/// The logout icon button shown on the profiles and apps headers.
///
/// Dioxus sizes the `HiLogout` icon `h-7 w-7 sm:h-8 sm:w-8` (28 → 32 pt) inside the 64 pt
/// `IconLg` button.
pub fn control(s: &State, width: f32) -> El {
    let size = bp::at(width, 28.0, 32.0, 32.0, 32.0);
    super::header::icon_button(
        "shell/session",
        "End session",
        s.domain.stopping_session,
        crate::audio::Sound::Select,
        icon(Icon::Logout, size, palette().foreground),
        |s: &mut State, tx: &mut Tx| {
            crate::dialogs::open(s, tx, Dialog::EndSession { failed: false });
        },
    )
}
