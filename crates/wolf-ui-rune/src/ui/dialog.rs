//! Modal dialog shell, its header parts and the close affordance.
//!
//! Port of `crates/wolf-ui/src/components/primitives/dialog.rs` plus the `ActionDialog` card
//! wrapper (`card.rs` + `action_dialog.rs`). Rune owns the modal stack: mounting the layer traps
//! focus, makes the background inert, and returns focus to the opener on unmount. The scrim
//! dismisses on press and Escape; the panel swallows presses so clicking inside never closes it
//! by accident.
//!
//! Dioxus layout, reproduced here section by section rather than through a uniform panel padding:
//!
//! * card `rounded-xl` (11.2), `border-2 border-border`, `bg-card`, `max-w-lg` default,
//! * header `px-8 py-6` with a `border-b-2 border-border/70` rule, title `text-3xl` truncating,
//! * body `px-4 py-4` (dialogs that widen it pass their own padding),
//! * footer `border-t-2 border-border/70 p-4`.
//!
//! Dioxus dialogs have no header close button; the footer Cancel button (with its X glyph) and
//! Escape are the dismissals. Keeping the same chrome is what makes the screenshots line up.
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

use rune::{El, col, el, row, text};

use crate::audio::Sound;
use crate::theme::{border, palette, radius, space, type_};

use super::button::{Button, ButtonSize, ButtonVariant};
use super::icon::{Icon, icon};

/// Tailwind `max-w-md` (28rem): the PIN keypad dialog.
pub const WIDTH_MD: f32 = 448.0;
/// Tailwind `max-w-lg` (32rem): action menus and confirmations.
pub const WIDTH_LG: f32 = 512.0;
/// Tailwind `max-w-xl` (36rem): the End session confirmation.
pub const WIDTH_XL: f32 = 576.0;

/// Body padding from Dioxus `CardContent` (`px-4 py-4`).
const BODY_PAD: [f32; 2] = [space::S4, space::S4];

/// Pointer moves and presses over a dialog, forwarded to the app state.
///
/// An open modal owns the pointer inside it, so the window-wide handlers on the root
/// (`input::track_root`) never hear a move or press over a dialog: hovering a dialog's controls
/// used to leave focus where it was. Every dialog panel forwards them here instead; the app's
/// state routes them to the same paths as the root.
pub trait PointerHost: 'static {
    fn pointer_moved(&mut self, _p: rune::PointerEvent, _tx: &mut rune::Tx) {}
    fn pointer_pressed(
        &mut self,
        _button: rune::PointerButton,
        _p: rune::PointerEvent,
        _tx: &mut rune::Tx,
    ) {
    }

    /// A pointer action the dialog performs itself (a scrim dismissal) requests a UI sound here.
    /// The app's state plays it; test and scene states ignore it.
    fn play_sound(&mut self, _sound: Sound) {}
}

/// [`dialog`] with a pinned footer row (actions).
pub fn dialog_with_footer<S: PointerHost>(
    key: impl Into<String>,
    title: impl Into<String>,
    description: Option<String>,
    dismiss: impl Fn(&mut S) + Clone + 'static,
    body: El,
    footer: Option<El>,
) -> El {
    let c = palette();
    let key = key.into();
    // The mouse's back side button means Back here too: an open modal owns the presses inside
    // it, so the dialog carries the handler on its panel and Back dismisses like Escape.
    let back_dismiss = dismiss.clone();
    let sound_dismiss = dismiss.clone();
    let back = move |s: &mut S, button: rune::PointerButton, _tx: &mut rune::Tx| {
        if button != rune::PointerButton::Back {
            return false;
        }
        back_dismiss(s);
        s.play_sound(Sound::Back);
        true
    };
    // A pointer/touch dismissal (a scrim press) is a "back" action; Escape is consumed by
    // `input::dispatch` before the modal sees it, so it never plays a second Back here.
    let dismiss_with_sound = move |s: &mut S| {
        sound_dismiss(s);
        s.play_sound(Sound::Back);
    };
    let panel = dialog_panel_sized(
        key.clone(),
        title,
        description,
        WIDTH_LG,
        BODY_PAD,
        dismiss.clone(),
        body,
        footer,
    )
    .modal(true, dismiss_with_sound)
    .on_button(back.clone());
    dialog_scrim(key, panel, c, back)
}

/// [`dialog_with_footer`] with an explicit max width and body padding (a Dioxus `class` override
/// such as `max-w-xl` / `px-8 py-6` on `CardContent`). The dismissal gets [`Tx`] so a step inside
/// the dialog (a PIN prompt, the "Protect lobby?" question) can back out to where it came from
/// and move focus, exactly like Dioxus's nested prompts.
#[allow(clippy::too_many_arguments)]
pub fn dialog_with_footer_sized<S: PointerHost>(
    key: impl Into<String>,
    title: impl Into<String>,
    description: Option<String>,
    width: f32,
    body_pad: [f32; 2],
    dismiss: impl Fn(&mut S, &mut rune::Tx) + Clone + 'static,
    body: El,
    footer: Option<El>,
) -> El {
    dialog_with_footer_sized_opts(
        key,
        title,
        description,
        width,
        body_pad,
        false,
        dismiss,
        body,
        footer,
    )
}

/// [`dialog_with_footer_sized`] with a centred heading. The End session confirmation centres its
/// title (and its copy, which the caller aligns) in the Dioxus app.
#[allow(clippy::too_many_arguments)]
pub fn dialog_with_footer_sized_centered<S: PointerHost>(
    key: impl Into<String>,
    title: impl Into<String>,
    description: Option<String>,
    width: f32,
    body_pad: [f32; 2],
    dismiss: impl Fn(&mut S, &mut rune::Tx) + Clone + 'static,
    body: El,
    footer: Option<El>,
) -> El {
    dialog_with_footer_sized_opts(
        key,
        title,
        description,
        width,
        body_pad,
        true,
        dismiss,
        body,
        footer,
    )
}

#[allow(clippy::too_many_arguments)]
fn dialog_with_footer_sized_opts<S: PointerHost>(
    key: impl Into<String>,
    title: impl Into<String>,
    description: Option<String>,
    width: f32,
    body_pad: [f32; 2],
    center_heading: bool,
    dismiss: impl Fn(&mut S, &mut rune::Tx) + Clone + 'static,
    body: El,
    footer: Option<El>,
) -> El {
    let c = palette();
    let key = key.into();
    let back_dismiss = dismiss.clone();
    let sound_dismiss = dismiss.clone();
    let back = move |s: &mut S, button: rune::PointerButton, tx: &mut rune::Tx| {
        if button != rune::PointerButton::Back {
            return false;
        }
        back_dismiss(s, tx);
        s.play_sound(Sound::Back);
        true
    };
    let dismiss_with_sound = move |s: &mut S, tx: &mut rune::Tx| {
        sound_dismiss(s, tx);
        s.play_sound(Sound::Back);
    };
    let panel = dialog_panel_sized_with(
        key.clone(),
        title,
        description,
        width,
        body_pad,
        center_heading,
        |_: &mut S| {},
        body,
        footer,
    )
    .modal_tx(true, dismiss_with_sound)
    .on_button(back.clone());
    dialog_scrim(key, panel, c, back)
}

fn dialog_scrim<S: PointerHost>(
    key: String,
    panel: El,
    c: &crate::theme::Palette,
    back: impl Fn(&mut S, rune::PointerButton, &mut rune::Tx) -> bool + 'static,
) -> El {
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

/// The dialog card without a scrim or modal behaviour, for stories, side panels and the PIN
/// dialog (which installs its own key handler on the panel).
pub fn dialog_panel<S: PointerHost>(
    key: impl Into<String>,
    title: impl Into<String>,
    description: Option<String>,
    dismiss: impl Fn(&mut S) + Clone + 'static,
    body: El,
    footer: Option<El>,
) -> El {
    dialog_panel_sized(
        key,
        title,
        description,
        WIDTH_LG,
        BODY_PAD,
        dismiss,
        body,
        footer,
    )
}

/// [`dialog_panel`] with an explicit max width (`max-w-md` … `max-w-xl`).
#[allow(clippy::too_many_arguments)]
pub fn dialog_panel_sized<S: PointerHost>(
    key: impl Into<String>,
    title: impl Into<String>,
    description: Option<String>,
    width: f32,
    body_pad: [f32; 2],
    dismiss: impl Fn(&mut S) + Clone + 'static,
    body: El,
    footer: Option<El>,
) -> El {
    dialog_panel_sized_with(
        key,
        title,
        description,
        width,
        body_pad,
        false,
        dismiss,
        body,
        footer,
    )
}

#[allow(clippy::too_many_arguments)]
fn dialog_panel_sized_with<S: PointerHost>(
    key: impl Into<String>,
    title: impl Into<String>,
    description: Option<String>,
    width: f32,
    body_pad: [f32; 2],
    center_heading: bool,
    _dismiss: impl Fn(&mut S) + Clone + 'static,
    body: El,
    footer: Option<El>,
) -> El {
    let c = palette();
    let title = title.into();
    let key = key.into();
    let dialog_label = title.clone();

    let mut title_el = text(title)
        .key("dialog-title")
        .font(type_::DIALOG_TITLE)
        .color(c.card_foreground)
        .truncate();
    if center_heading {
        title_el = title_el.align(rune::Align::Center);
    }
    let mut header = col()
        .key("dialog-heading")
        .w_full()
        .min_w(0.0)
        .gap(space::S1)
        .px(space::S8)
        .py(space::S6)
        // Dioxus `border-b-2 border-border/70`: the token already carries the `/70` alpha.
        // `Color::alpha` replaces alpha instead of multiplying, so the pre-multiplied
        // `border_soft` is the match (the raw border would draw a near-white rule).
        .border_sides([0.0, 0.0, 2.0, 0.0], c.border_soft)
        .child(title_el);
    if let Some(description) = description {
        let mut description_el = text(description)
            .key("dialog-description")
            .font(type_::LABEL)
            .color(c.muted_foreground)
            .text_case(rune::TextCase::Uppercase)
            .wrap();
        if center_heading {
            description_el = description_el.align(rune::Align::Center);
        }
        header = header.child(description_el);
    }

    let body = col()
        .key("dialog-body")
        .w_full()
        .px(body_pad[0])
        .py(body_pad[1])
        .child(body);

    let mut panel = col()
        .key(format!("{key}-panel"))
        .on_pointer_move_local(|s: &mut S, p, tx| s.pointer_moved(p, tx))
        .on_any_press(|s: &mut S, button, p, tx| s.pointer_pressed(button, p, tx))
        .role("dialog")
        .label(dialog_label)
        .w_full()
        .max_w(width)
        .radius(radius::XL)
        .border(border::THICK, c.border)
        .fill(c.card)
        .child(header)
        .child(body);
    if let Some(footer) = footer {
        panel = panel.child(
            el().key("dialog-footer")
                .w_full()
                .px(space::S4)
                .py(space::S4)
                .border_sides([border::THICK, 0.0, 0.0, 0.0], c.border_soft)
                .child(footer),
        );
    }
    panel
}

/// The visible half of Dioxus `DialogCancelButton`: the muted X glyph and its label. Pair with
/// [`Button`] (`Ghost` + `Xl` + grow) for the footer dismissal.
pub fn cancel_content() -> El {
    let c = palette();
    row()
        .key("dialog-cancel-content")
        .items_center()
        .gap(space::S3)
        .child(icon(Icon::X, 20.0, c.muted_foreground))
        .child(
            text("Cancel")
                .key("label")
                .font(type_::BUTTON_XL)
                .color(c.muted_foreground)
                .a11y_hidden(),
        )
}

/// Builder convenience: the shared Ghost/Xl Cancel button with the Dioxus X glyph.
pub fn cancel_button<S: 'static>(
    key: impl Into<String>,
    disabled: bool,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    Button::new("Cancel")
        .key(key)
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Xl)
        .grow()
        .disabled(disabled)
        // A Cancel is a pointer "back": the Back blip, not Select.
        .sound(crate::audio::Sound::Back)
        .content(cancel_content())
        .on_press(on_press)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct S {
        open: bool,
    }

    impl PointerHost for S {}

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
    fn chrome_matches_dioxus_without_a_header_close_button() {
        let mut rt = rune::Runtime::new(
            S { open: true },
            view,
            (1000.0, 700.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let elements = rt.elements();
        assert!(
            !elements
                .iter()
                .any(|e| e.key.as_deref() == Some("dlg-close")),
            "Dioxus dialogs have no header close button"
        );
        let panel = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("dlg-panel"))
            .expect("panel");
        assert!(
            (panel.rect[2] - WIDTH_LG).abs() < 0.5,
            "action menu panel is max-w-lg: {:?}",
            panel.rect
        );
        let heading = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("dialog-heading"))
            .expect("heading");
        assert!(
            (heading.rect[2] - WIDTH_LG).abs() < 1.0,
            "header spans the card"
        );
        let title = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("dialog-title"))
            .expect("title");
        // Header px-8 leaves the title 32 pt from the card edge.
        assert!(
            (title.rect[0] - heading.rect[0] - space::S8).abs() < 1.0,
            "title is inset by px-8: title {:?} heading {:?}",
            title.rect,
            heading.rect
        );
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
