//! The End session control in the header. It opens [`Dialog::EndSession`], the confirmation in
//! `dialogs::end_session`.

use rune::{El, Tx};

use crate::dialogs::Dialog;
use crate::state::State;
use crate::theme::{bp, palette};
use crate::ui::icon::{Icon, icon};

/// The logout icon button shown on the profiles and apps headers, with a 28 → 32 pt icon inside
/// the 64 pt button.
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
