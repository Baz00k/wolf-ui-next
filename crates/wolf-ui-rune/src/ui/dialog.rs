//! Modal dialog shell, its header parts and the close affordance.
//!
//! Port of `crates/wolf-ui/src/components/primitives/dialog.rs`. Rune owns the modal stack:
//! mounting the layer traps focus, makes the background inert, and returns focus to the opener
//! on unmount. The scrim dismisses on press and Escape; the panel swallows presses so clicking
//! inside never closes it by accident.
//!
//! ```
//! if s.dialogs.confirm_open {
//!     ui::dialog(
//!         "confirm",
//!         "Launch game?",
//!         Some("Starts a new Wolf session.".into()),
//!         |s: &mut State| s.dialogs.confirm_open = false,
//!         ui::Button::new("Launch").key("confirm-launch").on_press(|s: &mut State| { ... }),
//!     )
//! }
//! ```

use rune::{Color, El, col, el, row, text};

use crate::theme::{palette, radius, space, type_};

use super::button::{Button, ButtonSize, ButtonVariant};

/// [`dialog`] with a pinned footer row (actions).
pub fn dialog_with_footer<S: 'static>(
    key: impl Into<String>,
    title: impl Into<String>,
    description: Option<String>,
    dismiss: impl Fn(&mut S) + Clone + 'static,
    body: El,
    footer: Option<El>,
) -> El {
    let c = palette();
    let title = title.into();
    let key = key.into();

    let close_dismiss = dismiss.clone();
    let close = Button::new("Close")
        .key(format!("{key}-close"))
        .action_label("Close")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::IconSm)
        .content(close_icon(c.foreground))
        .on_press(move |s: &mut S| close_dismiss(s));

    // The mouse's back side button means Back here too. `input::track_root` hears it everywhere
    // outside a modal, but an open modal owns the presses inside it, so the dialog carries the
    // same handler on its scrim and panel: Back dismisses, exactly like Escape.
    let back_dismiss = dismiss.clone();
    let back = move |s: &mut S, button: rune::PointerButton, _tx: &mut rune::Tx| {
        if button != rune::PointerButton::Back {
            return false;
        }
        back_dismiss(s);
        true
    };

    let panel = panel_body(
        format!("{key}-panel"),
        title.clone(),
        description,
        close,
        body,
        footer,
    )
    .modal(true, move |s: &mut S| dismiss(s))
    .on_button(back.clone());

    el().key(key)
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .padding(space::S5)
        .fill(c.scrim)
        .on_button(back)
        .child(panel)
}

/// The dialog card without a scrim or modal behaviour, for stories and side panels.
pub fn dialog_panel<S: 'static>(
    key: impl Into<String>,
    title: impl Into<String>,
    description: Option<String>,
    dismiss: impl Fn(&mut S) + Clone + 'static,
    body: El,
    footer: Option<El>,
) -> El {
    let close_dismiss = dismiss.clone();
    let key = key.into();
    let close = Button::new("Close")
        .key(format!("{key}-close"))
        .action_label("Close")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::IconSm)
        .content(close_icon(palette().foreground))
        .on_press(move |s: &mut S| close_dismiss(s));
    panel_body(key, title.into(), description, close, body, footer)
}

fn panel_body(
    key: impl Into<String>,
    title: String,
    description: Option<String>,
    close: El,
    body: El,
    footer: Option<El>,
) -> El {
    let c = palette();
    let dialog_label = title.clone();
    let mut header = col()
        .key("dialog-header")
        .grow(1.0)
        .min_w(0.0)
        .gap(space::S1)
        .child(
            text(title)
                .key("dialog-title")
                .font(type_::DIALOG_TITLE)
                .color(c.card_foreground)
                .wrap(),
        );
    if let Some(description) = description {
        header = header.child(
            text(description)
                .key("dialog-description")
                .font(type_::LABEL)
                .color(c.muted_foreground)
                .text_case(rune::TextCase::Uppercase)
                .wrap(),
        );
    }

    let mut panel = col()
        .key(key)
        .role("dialog")
        .label(dialog_label)
        .w_full()
        .max_w(640.0)
        .radius(radius::R2XL)
        .border(2.0, c.border)
        .fill(c.card)
        .shadow(24.0, 48.0, Color::BLACK.alpha(0.45))
        .padding(space::S8)
        .gap(space::S6)
        .child(
            row()
                .key("dialog-heading")
                .w_full()
                .items_start()
                .gap(space::S4)
                .child(header)
                .child(close),
        )
        .child(el().key("dialog-body").w_full().child(body));
    if let Some(footer) = footer {
        panel = panel.child(
            row()
                .key("dialog-footer")
                .w_full()
                .justify_end()
                .gap(space::S3)
                .border_sides([2.0, 0.0, 0.0, 0.0], c.border.alpha(0.7))
                .pt(space::S4)
                .child(footer),
        );
    }
    panel
}

/// Two crossed bars: an ASCII-free close glyph that needs no icon font.
fn close_icon(color: Color) -> El {
    el().key("glyph")
        .size(18.0, 18.0)
        .a11y_hidden()
        .child(
            el().key("bar-a")
                .absolute(8.0, 1.0)
                .size(2.0, 16.0)
                .radius(1.0)
                .fill(color)
                .rotate(0.785_398_2),
        )
        .child(
            el().key("bar-b")
                .absolute(8.0, 1.0)
                .size(2.0, 16.0)
                .radius(1.0)
                .fill(color)
                .rotate(-0.785_398_2),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct S {
        open: bool,
    }

    fn view(s: &S, _: &mut rune::Cx<S>) -> El {
        if s.open {
            dialog_with_footer(
                "dlg",
                "Title",
                None,
                |s: &mut S| s.open = false,
                el().size(10.0, 10.0),
                None,
            )
        } else {
            el().key("root").size(100.0, 100.0)
        }
    }

    #[test]
    fn dialog_traps_focus_and_closes_on_escape() {
        let mut rt = rune::Runtime::new(
            S { open: true },
            view,
            (800.0, 600.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        assert!(rt.elements().iter().any(|e| e.role == "dialog"));
        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: rune::Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.open, "Escape closes the dialog");
    }

    #[test]
    fn dialog_panel_swallows_presses_and_the_scrim_dismisses() {
        let mut rt = rune::Runtime::new(
            S { open: true },
            view,
            (800.0, 600.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let panel = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("dlg-panel"))
            .unwrap();
        let [x, y, w, h] = panel.rect;
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.open, "pressing inside the panel must not dismiss");
        rt.pointer_down(8.0, 8.0);
        rt.pointer_up(8.0, 8.0);
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.open, "pressing the scrim dismisses");
    }

    #[test]
    fn the_mouse_back_button_dismisses_like_escape() {
        let mut rt = rune::Runtime::new(
            S { open: true },
            view,
            (800.0, 600.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let panel = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("dlg-panel"))
            .unwrap();
        let [x, y, w, h] = panel.rect;

        // Over the panel: an open modal owns the presses inside it, so the dialog itself takes
        // the back button (the window-wide root handler never hears it).
        rt.button_down(x + w / 2.0, y + h / 2.0, rune::PointerButton::Back);
        rt.button_up(x + w / 2.0, y + h / 2.0, rune::PointerButton::Back);
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.open, "the back side button dismisses the dialog");
    }
}
