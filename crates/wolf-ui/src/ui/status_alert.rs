//! Full-screen-ish status alert: the error/info card used for recoverable failures and empty
//! states.

use rune::{El, col, text};

use crate::theme::{border, palette, radius, space, type_};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StatusAlertVariant {
    #[default]
    Info,
    Error,
}

/// A centered alert with an optional heading, a message and an action slot.
pub fn status_alert(
    title: Option<String>,
    message: impl rune::IntoTextStr,
    variant: StatusAlertVariant,
    children: Option<El>,
) -> El {
    let c = palette();
    let (border, fill, ink) = match variant {
        StatusAlertVariant::Error => (
            c.destructive.alpha(0.4),
            c.destructive.alpha(0.1),
            c.destructive_foreground,
        ),
        StatusAlertVariant::Info => (c.border, c.card, c.card_foreground),
    };
    let mut card = col()
        .key("status-alert")
        .role("alert")
        .self_center()
        .w_full()
        .max_w(672.0)
        .items_center()
        .justify_center()
        .gap(space::S4)
        .radius(radius::XL)
        .border(border::HAIRLINE, border)
        .fill(fill)
        .px(space::S8)
        .py(space::S8);
    if let Some(title) = title {
        card = card.child(
            text(title)
                .key("title")
                .font(type_::STATUS_TITLE)
                .color(ink)
                .align(rune::Align::Center)
                .wrap(),
        );
    }
    card = card.child(
        text(message)
            .key("message")
            .font(type_::STATUS_BODY)
            .color(c.muted_foreground)
            .max_w(576.0)
            .align(rune::Align::Center)
            .wrap(),
    );
    if let Some(children) = children {
        card = card.child(children);
    }
    card
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alert_has_alert_role_and_message() {
        fn view(_: &(), _: &mut rune::Cx<()>) -> El {
            status_alert(
                Some("Wolf is offline".into()),
                "Check the server and retry.",
                StatusAlertVariant::Error,
                None,
            )
        }
        let mut rt = rune::Runtime::new((), view, (800.0, 400.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.elements().iter().any(|e| e.role == "alert"));
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some("Check the server and retry."))
        );
    }
}
