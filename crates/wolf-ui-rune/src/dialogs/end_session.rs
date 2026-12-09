//! The "End session?" confirmation behind the header's End session control
//! (`crates/wolf-ui/src/components/session_controls.rs`, `SessionShutdownDialog`).
//!
//! Matching Dioxus: `max-w-xl` card with a centred heading, Cancel focused (the trap's first
//! control) and disabled while the request is pending, and a failed request keeps the dialog open
//! with an inline error alert and turns the confirm label into "Retry".

use rune::{El, Tx, row, text, tok::TextStyle};

use crate::domain::session::STOP_SESSION_ERROR;
use crate::state::State;
use crate::theme::{palette, space};
use crate::ui::dialog::{BODY_PAD_WIDE, DialogShell, WIDTH_XL, cancel_button};
use crate::ui::{Button, ButtonSize, ButtonVariant, StatusAlertVariant, spinner, status_alert};

use super::Dialog;

/// Focus key of the confirmation's dismissal. Dioxus's `ActionDialog` focuses the first control
/// inside the trap before the confirm's `autofocus` effect runs, and that effect keeps the
/// already-focused control, so the dialog starts on Cancel: ending the session takes a deliberate
/// move right.
pub const CANCEL_KEY: &str = "shell/session/cancel";
/// Focus key of the confirmation's primary action.
pub const CONFIRM_KEY: &str = "shell/session/confirm";

/// Dioxus `text-lg leading-8` on the confirmation copy.
const SESSION_BODY: TextStyle = TextStyle::new(18.0, 400.0).lh(32.0);

/// The End session request settled. A failure keeps the confirmation open with its inline alert
/// and Retry; success leaves it as it is while Wolf tears the stream down.
pub fn stop_settled(s: &mut State, ok: bool) {
    if let Some(Dialog::EndSession { failed }) = &mut s.dialogs.open {
        *failed = !ok;
    }
}

/// End session (or Retry): a new attempt clears the last failure until it settles.
fn confirm_press(s: &mut State, tx: &mut Tx) {
    if s.domain.stopping_session {
        return;
    }
    stop_settled(s, true);
    if let Some(outcome) = crate::domain::stop_current_session(s) {
        crate::state::react(s, tx, outcome);
    }
}

pub(super) fn view(s: &State, failed: bool) -> El {
    let c = palette();
    let pending = s.domain.stopping_session;
    let confirm_label = if failed { "Retry" } else { "End session" };

    let cancel = cancel_button(CANCEL_KEY, pending)
        .autofocus(true)
        .on_press_tx(super::back_press);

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
    let confirm = confirm.on_press_tx(confirm_press);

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

    DialogShell::new("shell/session-dialog", "End session?", body)
        .width(WIDTH_XL)
        .body_pad(BODY_PAD_WIDE)
        .center_heading()
        .footer(
            row()
                .key("shell/session-footer")
                .w_full()
                .gap(space::S3)
                .child(cancel)
                .child(confirm),
        )
        .modal(super::back_press)
}

#[cfg(test)]
mod tests {
    use rune::{Cx, El, Env, Runtime, Tx, col};

    use crate::dialogs::Dialog;
    use crate::state::State;

    fn view(s: &State, _cx: &mut Cx<State>) -> El {
        let mut root = col().key("root").w_full().h_full();
        if let Some(dialog) = crate::dialogs::view(s) {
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
        crate::dialogs::open(&mut s, &mut Tx::default(), Dialog::EndSession { failed });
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
        let mut rt = runtime(state(false));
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
}
