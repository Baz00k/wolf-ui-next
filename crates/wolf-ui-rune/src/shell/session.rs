//! The End session control and its confirmation dialog.
//!
//! Port of `crates/wolf-ui/src/components/session_controls.rs`. The dialog is shell-owned state
//! (`ShellState::session_dialog`), not one of the app-action dialogs.

use rune::{El, Tx, el, row, text};

use crate::state::State;
use crate::theme::{palette, type_};
use crate::ui::{Button, ButtonSize, ButtonVariant, dialog_with_footer, spinner};

/// Focus key of the confirmation's primary action.
pub const CONFIRM_KEY: &str = "shell/session/confirm";

/// The logout icon button shown on the profiles and apps headers.
pub fn control(s: &State) -> El {
    Button::new("End session")
        .key("shell/session")
        .action_label("End session")
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::IconLg)
        .disabled(s.domain.stopping_session)
        .content(logout_glyph(palette().foreground, 26.0))
        .on_press_tx(|s: &mut State, tx: &mut Tx| {
            if s.shell.session_dialog {
                return;
            }
            s.shell.session_opener = tx
                .focused()
                .map(str::to_owned)
                .or_else(|| s.focus.current().map(str::to_owned));
            s.shell.session_focus_pending = true;
            s.shell.session_dialog = true;
        })
}

/// Close the confirmation and give focus back to the control that opened it. Returns false when
/// the dialog was not open (Back then falls through to the screen underneath).
pub fn close(s: &mut State, tx: &mut Tx) -> bool {
    if !s.shell.session_dialog {
        return false;
    }
    let opener = s.shell.session_opener.take();
    dismiss(s);
    if let Some(opener) = opener {
        crate::focus::focus_key(s, tx, opener);
    }
    true
}

/// The state-only half of [`close`], for the modal's own dismiss callbacks (Escape, scrim, the
/// header close button). Rune restores focus to the opener when the modal layer unmounts; this
/// mirrors the key into [`crate::focus::FocusState`] so the opener is styled immediately.
pub fn dismiss(s: &mut State) {
    s.shell.session_dialog = false;
    s.shell.session_focus_pending = false;
    if let Some(opener) = s.shell.session_opener.take() {
        s.focus.seed(opener);
    }
}

/// The "End session?" confirmation, or `None` when it is closed.
pub fn dialog(s: &State) -> Option<El> {
    if !s.shell.session_dialog {
        return None;
    }
    let c = palette();
    let pending = s.domain.stopping_session;

    let cancel = Button::new("Cancel")
        .key("shell/session/cancel")
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Xl)
        .disabled(pending)
        .on_press_tx(|s: &mut State, tx: &mut Tx| {
            close(s, tx);
        });

    let confirm = Button::new("End session")
        .key(CONFIRM_KEY)
        .variant(ButtonVariant::Destructive)
        .size(ButtonSize::Xl)
        .autofocus(true)
        .disabled(pending)
        .content(if pending {
            spinner(20.0, c.destructive_foreground)
        } else {
            text("End session")
                .key("label")
                .font(type_::BUTTON_XL)
                .color(c.destructive_foreground)
                .a11y_hidden()
        })
        .on_press(crate::domain::stop_current_session);

    Some(
        dialog_with_footer(
            "shell/session-dialog",
            "End session?",
            None,
            dismiss,
            text("Are you sure you want to end this session? This will disconnect your stream.")
                .key("shell/session/body")
                .font(type_::STATUS_BODY)
                .color(c.muted_foreground)
                .wrap(),
            Some(row().gap(12.0).child(cancel).child(confirm)),
        )
        // Focus the destructive action like the Dioxus dialog's autofocus, once layout exists.
        .on_layout_tx(|s: &mut State, _rect, tx: &mut Tx| {
            if s.shell.session_dialog && s.shell.session_focus_pending {
                s.shell.session_focus_pending = false;
                crate::focus::focus_key(s, tx, CONFIRM_KEY);
            }
        }),
    )
}

/// A door with an arrow leaving it: the Dioxus `HiLogout` glyph.
fn logout_glyph(color: rune::Color, size: f32) -> El {
    let mut glyph = el().size(size, size).a11y_hidden();
    // Door frame (open on the right).
    glyph = glyph
        .child(
            el().key("door-left")
                .absolute(size * 0.16, size * 0.18)
                .size(size * 0.1, size * 0.64)
                .radius(size * 0.05)
                .fill(color),
        )
        .child(
            el().key("door-top")
                .absolute(size * 0.16, size * 0.18)
                .size(size * 0.3, size * 0.1)
                .radius(size * 0.05)
                .fill(color),
        )
        .child(
            el().key("door-bottom")
                .absolute(size * 0.16, size * 0.72)
                .size(size * 0.3, size * 0.1)
                .radius(size * 0.05)
                .fill(color),
        )
        // Arrow shaft and head.
        .child(
            el().key("shaft")
                .absolute(size * 0.38, size * 0.45)
                .size(size * 0.42, size * 0.1)
                .radius(size * 0.05)
                .fill(color),
        )
        .child(
            el().key("head-top")
                .absolute(size * 0.62, size * 0.34)
                .size(size * 0.28, size * 0.1)
                .radius(size * 0.05)
                .fill(color)
                .rotate(0.72),
        )
        .child(
            el().key("head-bottom")
                .absolute(size * 0.62, size * 0.56)
                .size(size * 0.28, size * 0.1)
                .radius(size * 0.05)
                .fill(color)
                .rotate(-0.72),
        );
    glyph
}
