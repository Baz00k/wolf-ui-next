//! The End session control and its confirmation dialog.
//!
//! Port of `crates/wolf-ui/src/components/session_controls.rs`. The dialog is shell-owned state
//! (`ShellState::session_dialog`), not one of the app-action dialogs.
//!
//! Matching Dioxus: `max-w-xl` card, Cancel focused (the trap's first control) and disabled while the
//! request is pending, and a failed request keeps the dialog open with an inline error alert and
//! turns the confirm label into "Retry" (`SessionShutdownDialog`'s `failed` state).

use rune::{El, Tx, el, row, text, tok::TextStyle};

use crate::domain::session::STOP_SESSION_ERROR;
use crate::state::State;
use crate::theme::{palette, space};
use crate::ui::dialog::{WIDTH_XL, cancel_content, dialog_with_footer_sized_centered};
use crate::ui::{Button, ButtonSize, ButtonVariant, StatusAlertVariant, spinner, status_alert};

/// Focus key of the confirmation's dismissal. Dioxus's `ActionDialog` focuses the first control
/// inside the trap before the confirm's `autofocus` effect runs, and that effect keeps the
/// already-focused control, so the dialog starts on Cancel: ending the session takes a deliberate
/// move right.
pub const CANCEL_KEY: &str = "shell/session/cancel";
/// Focus key of the confirmation's primary action.
pub const CONFIRM_KEY: &str = "shell/session/confirm";

/// Dioxus `text-lg leading-8` on the confirmation copy.
const SESSION_BODY: TextStyle = TextStyle::new(18.0, 400.0).lh(32.0);

/// The logout icon button shown on the profiles and apps headers.
pub fn control(s: &State) -> El {
    super::header::icon_button(
        "shell/session",
        "End session",
        s.domain.stopping_session,
        logout_glyph(palette().foreground, 32.0),
        |s: &mut State, tx: &mut Tx| {
            if s.shell.session_dialog {
                return;
            }
            s.shell.session_opener = tx
                .focused()
                .map(str::to_owned)
                .or_else(|| s.focus.current().map(str::to_owned));
            s.shell.session_focus_pending = true;
            s.shell.session_failed = false;
            s.shell.session_dialog = true;
        },
    )
}

/// Close the confirmation and give focus back to the control that opened it. Returns false when
/// the dialog was not open (Back then falls through to the screen underneath). A pending stop is
/// not cancellable, like the Dioxus `Cancel` command which only runs on `!pending`.
pub fn close(s: &mut State, tx: &mut Tx) -> bool {
    if !s.shell.session_dialog {
        return false;
    }
    if s.domain.stopping_session {
        return true;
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
    s.shell.session_failed = false;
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
    let failed = s.shell.session_failed;
    let confirm_label = if failed { "Retry" } else { "End session" };

    let cancel = Button::new("Cancel")
        .key(CANCEL_KEY)
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Xl)
        .grow()
        .autofocus(true)
        .disabled(pending)
        .content(cancel_content())
        .on_press_tx(|s: &mut State, tx: &mut Tx| {
            close(s, tx);
        });

    let mut confirm = Button::new(confirm_label)
        .key(CONFIRM_KEY)
        .action_label(confirm_label)
        .variant(ButtonVariant::Destructive)
        .size(ButtonSize::Xl)
        .grow()
        .disabled(pending);
    if pending {
        confirm = confirm.content(spinner(20.0, c.destructive_foreground));
    }
    let confirm = confirm.on_press(crate::domain::stop_current_session);

    let mut body = rune::col()
        .key("shell/session-body")
        .w_full()
        .items_center()
        .gap(space::S4)
        // Dioxus puts `min-h-48` (192 pt) on the *padded* CardContent, so the content box above
        // the py-6 padding only needs 192 − 48 = 144. Rune's wrapper draws the padding, so the
        // inner column carries the remainder to reach the same 192 pt body.
        .min_h(144.0)
        .child(
            text("Are you sure you want to end this session? This will disconnect your stream.")
                .key("shell/session/body")
                .font(SESSION_BODY)
                .color(c.muted_foreground)
                .align(rune::Align::Center)
                .wrap(),
        );
    if failed {
        body = body.child(status_alert(
            None,
            STOP_SESSION_ERROR,
            StatusAlertVariant::Error,
            None,
        ));
    }

    Some(
        dialog_with_footer_sized_centered(
            "shell/session-dialog",
            "End session?",
            None,
            WIDTH_XL,
            [space::S8, space::S6],
            |s: &mut State, tx: &mut Tx| {
                if !s.domain.stopping_session {
                    close(s, tx);
                }
            },
            body,
            Some(
                row()
                    .key("shell/session-footer")
                    .w_full()
                    .gap(space::S3)
                    .child(cancel)
                    .child(confirm),
            ),
        )
        // Start on Cancel like the Dioxus dialog, once layout exists.
        .on_layout_tx(|s: &mut State, _rect, tx: &mut Tx| {
            if s.shell.session_dialog && s.shell.session_focus_pending {
                s.shell.session_focus_pending = false;
                crate::focus::focus_key(s, tx, CANCEL_KEY);
            }
        }),
    )
}

/// `HiLogout` at 32 pt: a tall left bar and a right-pointing arrow — the same mark the Dioxus
/// app renders in its 64 pt end-session button.
fn logout_glyph(color: rune::Color, size: f32) -> El {
    let bar_w = size * 0.15;
    let shaft_h = size * 0.10;
    let head_w = size * 0.30;
    let head_h = size * 0.48;
    el().size(size, size)
        .a11y_hidden()
        .child(
            el().key("bar")
                .absolute(size * 0.09, size * 0.16)
                .size(bar_w, size * 0.68)
                .radius(bar_w * 0.5)
                .fill(color),
        )
        .child(
            el().key("shaft")
                .absolute(size * 0.31, size * 0.45)
                .size(size * 0.38, shaft_h)
                .radius(shaft_h * 0.5)
                .fill(color),
        )
        .child(
            el().key("head")
                .absolute(size * 0.57, (size - head_h) * 0.5)
                .size(head_w, head_h)
                .a11y_hidden()
                // Absolute coordinates span the head's own box (Shape has no view box here).
                .shape(rune::Shape::new().fill(
                    vec![[0.0, 0.0], [head_w, head_h * 0.5], [0.0, head_h]],
                    color,
                )),
        )
}

#[cfg(test)]
mod tests {
    use rune::{Cx, El, Env, Runtime, col};

    use crate::state::State;

    fn view(s: &State, _: &mut Cx<State>) -> El {
        let mut root = col().key("root").w_full().h_full();
        if let Some(dialog) = super::dialog(s) {
            root = root.child(dialog);
        }
        root
    }

    fn runtime(state: State) -> Runtime<State> {
        let mut rt = Runtime::new(state, view, (1000.0, 700.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }

    fn state(failed: bool) -> State {
        let mut s = State::default();
        s.shell.session_dialog = true;
        s.shell.session_failed = failed;
        s
    }

    #[test]
    fn dialog_matches_the_session_confirmation() {
        let rt = runtime(state(false));
        let elements = rt.elements();
        let panel = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("shell/session-dialog-panel"))
            .expect("panel");
        assert!(
            (panel.rect[2] - crate::ui::dialog::WIDTH_XL).abs() < 0.5,
            "session confirmation is max-w-xl: {:?}",
            panel.rect
        );
        assert!(
            elements
                .iter()
                .any(|e| e.text.as_deref() == Some("End session"))
        );
        assert!(
            !elements.iter().any(|e| e.role == "alert"),
            "no error alert before a failure"
        );
    }

    #[test]
    fn the_confirmation_opens_on_cancel_with_the_dioxus_body_height() {
        let mut s = state(false);
        s.shell.session_focus_pending = true;
        let mut rt = runtime(s);
        // `focus_key` resolves against the laid-out elements on the next frame.
        rt.frame(1.0 / 60.0);

        assert_eq!(
            rt.state.focus.current(),
            Some(super::CANCEL_KEY),
            "Dioxus opens End session with Cancel focused"
        );
        let elements = rt.elements();
        let cancel = elements
            .iter()
            .find(|e| e.key.as_deref() == Some(super::CANCEL_KEY))
            .expect("cancel");
        let confirm = elements
            .iter()
            .find(|e| e.key.as_deref() == Some(super::CONFIRM_KEY))
            .expect("confirm");
        assert!(cancel.focused, "Cancel owns the initial focus");
        assert!(!confirm.focused, "the destructive action is not focused");

        let body = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("dialog-body"))
            .expect("dialog body");
        assert!(
            (body.rect[3] - 192.0).abs() < 0.5,
            "Dioxus min-h-48 keeps the body 192 pt tall: {:?}",
            body.rect
        );
    }

    #[test]
    fn a_failed_stop_shows_the_alert_and_retry_label() {
        let rt = runtime(state(true));
        let elements = rt.elements();
        assert!(
            elements.iter().any(|e| e.role == "alert"),
            "the inline error alert is drawn"
        );
        assert!(
            elements
                .iter()
                .any(|e| e.text.as_deref() == Some(crate::domain::session::STOP_SESSION_ERROR)),
            "the failure copy is on screen"
        );
        let confirm = elements
            .iter()
            .find(|e| e.key.as_deref() == Some(super::CONFIRM_KEY))
            .expect("confirm");
        assert_eq!(
            confirm.label.as_deref(),
            Some("Retry"),
            "the confirm button reads Retry after a failure"
        );
    }

    #[test]
    fn pending_disables_cancel_and_shows_a_spinner() {
        let mut s = state(false);
        s.domain.stopping_session = true;
        let rt = runtime(s);
        let elements = rt.elements();
        assert!(
            elements.iter().any(|e| e.key.as_deref() == Some("spinner")),
            "the confirm button spins while stopping"
        );
        let cancel = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("shell/session/cancel"))
            .expect("cancel");
        assert!(!cancel.focusable, "Cancel is disabled while stopping");
    }

    #[test]
    fn dismissing_resets_the_failed_state_for_the_next_open() {
        let mut s = state(true);
        super::dismiss(&mut s);
        assert!(!s.shell.session_dialog);
        assert!(!s.shell.session_failed, "a fresh open starts unfailed");
    }
}
