//! Button: the single interactive text/icon action used by every screen.
//!
//! Port of `crates/wolf-ui/src/components/primitives/button.rs`. Every button is focusable,
//! has a button role and label, activates on pointer/touch, Space and Enter, and shows the
//! shared `outline-3 outline-offset-2` focus ring from `theme::apply`.
//!
//! ```
//! ui::Button::new("Play").key("play").on_press(|s: &mut State| s.launch());
//! ui::Button::new("Delete").variant(ui::ButtonVariant::Destructive)
//!     .on_press_tx(|s: &mut State, tx| { ... });
//! ```

use rune::{El, Tx, el, text};

use crate::theme::{border, focus, motion, palette, radius, space, type_};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonVariant {
    /// Solid primary action.
    #[default]
    Default,
    Secondary,
    Outline,
    Destructive,
    Ghost,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(dead_code)]
pub enum ButtonSize {
    /// `h-14 px-6 text-base` (the `sm:` value of `h-12`).
    #[default]
    Default,
    /// `sm:h-12 px-4`.
    Sm,
    /// `sm:h-16 px-8 text-lg`.
    Lg,
    /// `h-16 px-8 text-xl font-semibold`.
    Xl,
    /// Square `sm:h-12 w-12`, round.
    IconSm,
    /// Square `sm:h-14 w-14`, rounded-lg.
    Icon,
    /// Square `sm:h-16 w-16`, rounded-lg.
    #[allow(dead_code)]
    IconLg,
}

/// Height, horizontal padding, type style and corner radius for one size.
fn metrics(size: ButtonSize) -> (f32, f32, rune::TextStyle, f32, bool) {
    match size {
        ButtonSize::Default => (56.0, space::S6, type_::BUTTON, radius::LG, false),
        ButtonSize::Sm => (48.0, space::S4, type_::BUTTON, radius::LG, false),
        ButtonSize::Lg => (64.0, space::S8, type_::BUTTON_LG, radius::LG, false),
        ButtonSize::Xl => (64.0, space::S8, type_::BUTTON_XL, radius::LG, false),
        ButtonSize::IconSm => (48.0, 0.0, type_::BUTTON, radius::FULL, true),
        ButtonSize::Icon => (56.0, 0.0, type_::BUTTON, radius::LG, true),
        ButtonSize::IconLg => (64.0, 0.0, type_::BUTTON_LG, radius::LG, true),
    }
}

/// A button under construction. `on_press` / `on_press_tx` finishes it.
pub struct Button {
    key: String,
    label: String,
    action_label: Option<String>,
    variant: ButtonVariant,
    size: ButtonSize,
    disabled: bool,
    autofocus: bool,
    content: Option<El>,
    font: Option<rune::TextStyle>,
    grow: bool,
}

impl Button {
    /// `label` is both the visible text and the accessible name unless [`Self::content`] or
    /// [`Self::action_label`] replaces one of them.
    pub fn new(label: impl Into<String>) -> Self {
        Button {
            key: String::new(),
            label: label.into(),
            action_label: None,
            variant: ButtonVariant::Default,
            size: ButtonSize::Default,
            disabled: false,
            autofocus: false,
            content: None,
            font: None,
            grow: false,
        }
    }

    /// A stable key. Required in practice: focus, tests and scenes target buttons by key.
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = key.into();
        self
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn autofocus(mut self, autofocus: bool) -> Self {
        self.autofocus = autofocus;
        self
    }

    /// Accessible name when the visible content is an icon.
    pub fn action_label(mut self, label: impl Into<String>) -> Self {
        self.action_label = Some(label.into());
        self
    }

    /// Replace the label with custom content (an icon drawn from elements). The accessible name
    /// still comes from [`Self::new`] / [`Self::action_label`].
    pub fn content(mut self, content: El) -> Self {
        self.content = Some(content);
        self
    }

    /// Override the size's type style (numpad digits, keycaps).
    pub fn font(mut self, font: rune::TextStyle) -> Self {
        self.font = Some(font);
        self
    }

    /// Fill the free space of a row (equal-width keypad cells).
    pub fn grow(mut self) -> Self {
        self.grow = true;
        self
    }

    /// The non-handler half, shared by both endings.
    fn base(self) -> El {
        let c = palette();
        let (height, pad, size_font, corner, icon_only) = metrics(self.size);
        let font = self.font.unwrap_or(size_font);
        let focus = c.ring;

        let mut b = el()
            .key(if self.key.is_empty() {
                self.label.clone()
            } else {
                self.key
            })
            .role("button")
            .label(
                self.action_label
                    .clone()
                    .unwrap_or_else(|| self.label.clone()),
            )
            .focusable(!self.disabled)
            .focus_on_press()
            .press_on_return()
            .motion(motion::STATE)
            .h(height)
            .center()
            .gap(space::S3)
            .radius(corner)
            // Dioxus `focus-visible:outline-3 focus-visible:outline-offset-2`.
            .focus_ring(focus::WIDTH, focus::OFFSET, focus)
            .press_scale(0.97);

        b = if icon_only {
            b.w(height)
        } else if self.grow {
            b.grow(1.0)
        } else {
            b.px(pad).w_fit().min_w(height)
        };

        // Every Dioxus button carries `border` (1 px), transparent on the filled variants, so
        // the content box is the same width in every variant.
        b = b.border(border::HAIRLINE, rune::Color::TRANSPARENT);

        b = match self.variant {
            // Dioxus focus-visible:bg-primary/90.
            ButtonVariant::Default => b
                .fill(c.primary)
                .focus_fill(c.background.alpha(0.10))
                .hover_brightness(0.92)
                .press_brightness(0.82),
            // Dioxus focus-visible:bg-secondary/80.
            ButtonVariant::Secondary => b
                .fill(c.secondary)
                .focus_fill(c.background.alpha(0.20))
                .hover(c.foreground.alpha(0.06))
                .press(c.foreground.alpha(0.12)),
            // Dioxus `border border-input bg-background`, focus-visible:bg-accent.
            ButtonVariant::Outline => b
                .fill(c.background)
                .border(border::HAIRLINE, c.input)
                .focus_fill(c.accent)
                .hover_fill(c.accent)
                .press_fill(c.accent)
                .hover_border(c.foreground),
            // Dioxus focus-visible:bg-destructive/90.
            ButtonVariant::Destructive => b
                .fill(c.destructive)
                .focus_fill(c.background.alpha(0.10))
                .hover_brightness(0.9)
                .press_brightness(0.8),
            // Dioxus `focus-visible:border-foreground focus-visible:bg-accent`.
            ButtonVariant::Ghost => b
                .fill(rune::Color::TRANSPARENT)
                .focus_fill(c.accent)
                .hover_fill(c.accent)
                .press_fill(c.accent)
                .focus_border(c.foreground)
                .hover_border(c.foreground),
        };

        let color = match self.variant {
            ButtonVariant::Default => c.primary_foreground,
            ButtonVariant::Destructive => c.destructive_foreground,
            _ => c.foreground,
        };

        if self.disabled {
            b = b.disabled(true).layer_opacity(0.5);
        }
        if self.autofocus {
            b = b.autofocus();
        }

        match self.content {
            Some(content) => b.child(content),
            None => b.child(
                text(self.label)
                    .key("label")
                    .font(font)
                    .color(color)
                    .a11y_hidden(),
            ),
        }
    }

    /// Finish with a plain handler (`&mut State`).
    pub fn on_press<S: 'static>(self, f: impl Fn(&mut S) + 'static) -> El {
        self.base().on_press(f)
    }

    /// Finish with a handler that also gets [`Tx`] (toasts, focus moves, instant commits).
    pub fn on_press_tx<S: 'static>(self, f: impl Fn(&mut S, &mut Tx) + 'static) -> El {
        self.base().on_press_tx(f)
    }

    /// Finish a disabled or purely decorative button: no handler, not a Tab stop.
    pub fn build(self) -> El {
        self.base()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_activates_from_pointer_enter_and_space() {
        #[derive(Default)]
        struct S {
            presses: usize,
        }
        fn view(_: &S, _: &mut rune::Cx<S>) -> El {
            Button::new("Play")
                .key("play")
                .on_press(|s: &mut S| s.presses += 1)
        }
        let mut rt = rune::Runtime::new(
            S::default(),
            view,
            (400.0, 200.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);

        // Pointer tap (mouse or touch) presses.
        let (x, y) = rt.find("play").expect("play button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.presses, 1, "pointer tap");

        // Focused + Enter and Space press too (gamepad Confirm routes to the same handler).
        rt.update(|_, tx| tx.focus("play", true));
        rt.frame(0.0);
        assert_eq!(
            rt.elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some("play"))
                .map(|e| e.focused),
            Some(true),
            "tx.focus moves focus"
        );
        rt.key(rune::KeyEvent {
            key: rune::Key::Enter,
            mods: rune::Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.presses, 2, "Enter");
        rt.key(rune::KeyEvent {
            key: rune::Key::Text(" ".into()),
            mods: rune::Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.presses, 3, "Space");
    }

    #[test]
    fn button_sizes_match_the_dioxus_metrics() {
        use crate::theme::{radius, space};
        // (size, height, horizontal padding, corner radius, square/icon-only)
        let expected = [
            (ButtonSize::Default, 56.0, space::S6, radius::LG, false),
            (ButtonSize::Sm, 48.0, space::S4, radius::LG, false),
            (ButtonSize::Lg, 64.0, space::S8, radius::LG, false),
            (ButtonSize::Xl, 64.0, space::S8, radius::LG, false),
            (ButtonSize::IconSm, 48.0, 0.0, radius::FULL, true),
            (ButtonSize::Icon, 56.0, 0.0, radius::LG, true),
            (ButtonSize::IconLg, 64.0, 0.0, radius::LG, true),
        ];
        for (size, height, pad, corner, icon_only) in expected {
            let (h, p, _, r, icon) = metrics(size);
            assert_eq!(
                (h, p, r, icon),
                (height, pad, corner, icon_only),
                "{size:?}"
            );
        }
    }

    #[test]
    fn button_renders_role_label_and_press_contract() {
        #[derive(Default)]
        struct S {
            presses: usize,
        }
        fn view(_: &S, _: &mut rune::Cx<S>) -> El {
            Button::new("Play")
                .key("play")
                .on_press(|s: &mut S| s.presses += 1)
        }
        let mut rt = rune::Runtime::new(
            S::default(),
            view,
            (400.0, 200.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let node = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("play"))
            .expect("button");
        assert!(node.focusable);
        assert_eq!(node.role, "button");
        assert_eq!(node.label.as_deref(), Some("Play"));
    }
}
