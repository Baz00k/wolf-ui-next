//! Modal dialog shell, its header parts and the close affordance.
//!
//! Port of `crates/wolf-ui/src/components/primitives/dialog.rs` plus the `ActionDialog` card
//! wrapper (`card.rs` + `action_dialog.rs`). Rune owns the modal stack: mounting the layer traps
//! focus, makes the background inert, and returns focus to the opener on unmount. The panel
//! swallows presses so clicking inside never closes it by accident.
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
//! ```ignore
//! DialogShell::new("dialog", "Launch game?", body)
//!     .description("Starts a new Wolf session")
//!     .footer(footer)
//!     .modal(|s: &mut State, _tx: &mut Tx| s.confirm_open = false)
//! ```

use std::rc::Rc;

use rune::{El, KeyEvent, PointerButton, Tx, col, el, row, text};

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
pub const BODY_PAD: [f32; 2] = [space::S4, space::S4];
/// The roomier `px-8 py-6` body of a question or confirmation.
pub const BODY_PAD_WIDE: [f32; 2] = [space::S8, space::S6];

/// Pointer moves and presses over a dialog, forwarded to the app state.
///
/// An open modal owns the pointer inside it, so the window-wide handlers on the root
/// (`input::track_root`) never hear a move or press over a dialog: hovering a dialog's controls
/// used to leave focus where it was. Every dialog panel forwards them here instead; the app's
/// state routes them to the same paths as the root.
pub trait PointerHost: 'static {
    fn pointer_moved(&mut self, _p: rune::PointerEvent, _tx: &mut Tx) {}
    fn pointer_pressed(&mut self, _button: PointerButton, _p: rune::PointerEvent, _tx: &mut Tx) {}

    /// A pointer action the dialog performs itself (a scrim dismissal) requests a UI sound here.
    /// The app's state plays it; test and scene states ignore it.
    fn play_sound(&mut self, _sound: Sound) {}
}

/// The primitives' own tests run on `()`: no pointer routing, no sound.
#[cfg(test)]
impl PointerHost for () {}

/// A dialog's way back out, shared by its scrim, mouse Back and Escape handlers.
type Back<S> = dyn Fn(&mut S, &mut Tx);

/// One dialog card: heading, body and an optional pinned footer. [`DialogShell::modal`] puts it
/// on a scrim as a modal layer; [`DialogShell::panel`] is the bare card for stories.
pub struct DialogShell<S> {
    key: String,
    title: String,
    description: Option<String>,
    width: f32,
    body_pad: [f32; 2],
    center_heading: bool,
    on_key: Option<fn(&mut S, &KeyEvent, &mut Tx) -> bool>,
    body: El,
    footer: Option<El>,
}

impl<S: PointerHost> DialogShell<S> {
    /// A `max-w-lg` card keyed `key` (the scrim) / `<key>-panel` (the card).
    pub fn new(key: impl Into<String>, title: impl Into<String>, body: El) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            description: None,
            width: WIDTH_LG,
            body_pad: BODY_PAD,
            center_heading: false,
            on_key: None,
            body,
            footer: None,
        }
    }

    /// The muted uppercase line under the title.
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Max width (`WIDTH_MD` … `WIDTH_XL`).
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Body padding `[x, y]` (a Dioxus `class` override on `CardContent`).
    pub fn body_pad(mut self, body_pad: [f32; 2]) -> Self {
        self.body_pad = body_pad;
        self
    }

    /// Centre the title and description (the End session confirmation).
    pub fn center_heading(mut self) -> Self {
        self.center_heading = true;
        self
    }

    /// A key handler on the modal panel itself. `El::on_key` handlers live on the focused element
    /// or its ancestors, and Rune's modal membership stops at the panel, so this is the one place
    /// a dialog-wide key (a PIN digit) can be heard.
    pub fn on_key(mut self, on_key: fn(&mut S, &KeyEvent, &mut Tx) -> bool) -> Self {
        self.on_key = Some(on_key);
        self
    }

    /// The pinned action row.
    pub fn footer(mut self, footer: El) -> Self {
        self.footer = Some(footer);
        self
    }

    /// The card as a modal over a scrim. `back` is every way out that is not a footer button:
    /// Escape when it reaches the modal, a scrim press, and the mouse's back side button anywhere
    /// in the window. Pointer dismissals play the Back blip; Escape is consumed by
    /// `input::dispatch` before the modal sees it, so it never plays a second one here.
    pub fn modal(self, back: impl Fn(&mut S, &mut Tx) + 'static) -> El {
        let c = palette();
        let key = self.key.clone();
        let pointer_back: Rc<Back<S>> = Rc::new(move |s: &mut S, tx: &mut Tx| {
            back(s, tx);
            s.play_sound(Sound::Back);
        });
        // An open modal owns the presses inside it, so the root's Back handler never hears the
        // back button over the panel: the panel takes it. Outside the panel Rune drops every
        // non-primary button before any `on_button` runs, but passive press observers still see
        // it, so the panel's observer takes the back button over the scrim.
        let inside = {
            let pointer_back = pointer_back.clone();
            move |s: &mut S, button: PointerButton, tx: &mut Tx| {
                if button != PointerButton::Back {
                    return false;
                }
                pointer_back(s, tx);
                true
            }
        };
        let panel = self
            .card(Some(pointer_back.clone()))
            .modal_tx(true, move |s: &mut S, tx: &mut Tx| pointer_back(s, tx))
            .on_button(inside);
        el().key(key)
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .padding(space::S5)
            .fill(c.scrim)
            .child(panel)
    }

    /// The card alone, with no scrim or modal behaviour.
    #[cfg(any(test, feature = "dev-scenes"))]
    pub fn panel(self) -> El {
        self.card(None)
    }

    /// The card. `back_outside` runs for the mouse's back button pressed off the card.
    fn card(self, back_outside: Option<Rc<Back<S>>>) -> El {
        let c = palette();
        let dialog_label = self.title.clone();

        let mut title = text(self.title)
            .key("dialog-title")
            .font(type_::DIALOG_TITLE)
            .color(c.card_foreground)
            .truncate();
        if self.center_heading {
            title = title.align(rune::Align::Center);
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
            .child(title);
        if let Some(description) = self.description {
            let mut description = text(description)
                .key("dialog-description")
                .font(type_::LABEL)
                .color(c.muted_foreground)
                .text_case(rune::TextCase::Uppercase)
                .wrap();
            if self.center_heading {
                description = description.align(rune::Align::Center);
            }
            header = header.child(description);
        }

        let body = col()
            .key("dialog-body")
            .w_full()
            .px(self.body_pad[0])
            .py(self.body_pad[1])
            .child(self.body);

        let mut panel = col()
            .key(format!("{}-panel", self.key))
            .on_pointer_move_local(|s: &mut S, p, tx| s.pointer_moved(p, tx))
            .on_any_press(move |s: &mut S, button, p: rune::PointerEvent, tx| {
                s.pointer_pressed(button, p, tx);
                let off_card = p.x < 0.0 || p.y < 0.0 || p.x > p.w || p.y > p.h;
                if button == PointerButton::Back
                    && off_card
                    && let Some(back) = &back_outside
                {
                    back(s, tx);
                }
            })
            .role("dialog")
            .label(dialog_label)
            .w_full()
            .max_w(self.width)
            .radius(radius::XL)
            .border(border::THICK, c.border)
            .fill(c.card)
            .child(header)
            .child(body);
        if let Some(on_key) = self.on_key {
            panel = panel.on_key(on_key);
        }
        if let Some(footer) = self.footer {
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
}

/// A footer button's content: a 20 pt glyph and its `BUTTON_XL` label, both in `color`.
pub fn icon_label(glyph: El, label: &str, color: rune::Color) -> El {
    row()
        .key("content")
        .items_center()
        .gap(space::S3)
        .child(glyph)
        .child(
            text(label.to_owned())
                .key("label")
                .font(type_::BUTTON_XL)
                .color(color)
                .a11y_hidden(),
        )
}

/// Dioxus `DialogCancelButton`: Ghost/Xl, grows, the muted X glyph. A Cancel is a pointer
/// "back", so it plays the Back blip, not Select. Finish it with `on_press_tx`.
pub fn cancel_button(key: impl Into<String>, disabled: bool) -> Button {
    let muted = palette().muted_foreground;
    Button::new("Cancel")
        .key(key)
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Xl)
        .grow()
        .disabled(disabled)
        .sound(Sound::Back)
        .content(icon_label(icon(Icon::X, 20.0, muted), "Cancel", muted))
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
            DialogShell::new("dlg", "Title", el().size(10.0, 10.0))
                .modal(|s: &mut S, _: &mut rune::Tx| s.open = false)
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
