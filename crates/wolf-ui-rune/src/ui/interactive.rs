//! The one interactive surface every control is built on: [`super::Button`], the bare
//! [`super::focusable_tx`], grid cards, dialog action rows and the header icon buttons.
//!
//! Product rule: **focus is the only highlight.** A mouse hovering a control moves the one shared
//! focus to it (`focus::hover_at`), so the hovered look *is* the keyboard/gamepad focus look.
//! Nothing here paints a Rune hover style (`hover`, `hover_fill`, `hover_border`,
//! `hover_brightness`): a second, pointer-only highlight is how a hovered icon button used to show
//! a ring *and* an accent wash *and* a white border while the keyboard-focused one showed a ring.
//! Press feedback (scale, brightness, fill) stays; it is the response to a press, not a state.
//!
//! The three states and where they are defined:
//! - **rest**: [`Look`]'s resting fill and border;
//! - **focused** (`:focus-visible`): the [`Ring`] plus [`Look`]'s focus fill/border, painted by
//!   Rune from its own focus state;
//! - **disabled**: not focusable, `disabled:opacity-50`, and *no* focus styles at all. Rune
//!   moves focus off a control that turns disabled onto the enclosing modal panel, and a
//!   focus-visible ancestor lights the focus styles of every non-focusable descendant: a pending
//!   dialog used to show both of its disabled buttons as focused.

use rune::{Color, El, Tx, el};

use super::dialog::PointerHost;
use crate::audio::Sound;
use crate::theme::{border, focus, motion, opacity, palette, radius};

/// A control's surface at rest and when focused. Dioxus classes in the variant docs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    /// A filled action (`bg-primary`, `bg-destructive`, `bg-secondary`); focus lays a dark wash
    /// of `wash` over it (`focus-visible:bg-primary/90` is a 10 % wash).
    Solid { fill: Color, wash: f32 },
    /// `border border-input bg-background`, `focus-visible:bg-accent`.
    Outline,
    /// Transparent, `focus-visible:bg-accent focus-visible:border-foreground`.
    Ghost,
    /// A grid card: `border-2 border-border bg-card`, `focus-visible:bg-accent`.
    Card,
    /// No surface of its own: the caller paints the control and focus shows as the ring only.
    Bare,
}

/// The focus ring a control draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ring {
    /// `outline-3 outline-offset-2`: buttons, rows, icon buttons, bare focusables.
    Control,
    /// `outline-3 outline-offset-4` on a `rounded-xl` card, clear of the poster.
    Card,
    /// A child draws this control's ring (`El::focus_ring_for`), e.g. the app card's poster.
    Child,
}

/// Marks an [`interactive`] element for hover focus. `focus::hover_at` picks the element under
/// the pointer from the presented frame and reads this to know which control it belongs to (a
/// child the pointer is over reports its control's marker) and whether it can take focus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FocusTarget {
    pub key: String,
    pub enabled: bool,
}

/// What Confirm (Enter, gamepad A, a click or tap) does on a control: the footer's Confirm hint
/// while the control has focus, Dioxus's `action_label` (its `data-actions` attribute).
///
/// The control declares it; the footer shows it and knows nothing about the control. Rune hands
/// app data back only to hit-tests, so the verb travels as the control's accessibility
/// description (ARIA `aria-description`, which Rune documents for "the shortcut a button has"),
/// which the focus snapshot records with the control's rect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confirm {
    /// The control's accessible name is its verb ("Start", "Cancel", "Back").
    Name,
    /// A verb of its own, for a control whose name describes what it shows ("Play as Alice" is
    /// a Select, "Change controller type" a Change).
    Verb(&'static str),
    /// Confirm promises nothing (an update already running).
    Nothing,
}

/// What an [`interactive`] control is, apart from its press handler.
pub struct Control {
    /// Stable focus key.
    pub key: String,
    /// Accessible name.
    pub label: String,
    pub confirm: Confirm,
    pub look: Look,
    pub ring: Ring,
    /// Not focusable, `disabled:opacity-50`, silent, and without focus styles.
    pub disabled: bool,
    /// The blip a real pointer/touch activation plays.
    pub sound: Sound,
}

impl Control {
    /// An enabled control whose name is its Confirm verb and whose press sounds like Select.
    pub fn new(key: impl Into<String>, label: impl Into<String>, look: Look, ring: Ring) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            confirm: Confirm::Name,
            look,
            ring,
            disabled: false,
            sound: Sound::Select,
        }
    }

    pub fn confirm(mut self, confirm: Confirm) -> Self {
        self.confirm = confirm;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn sound(mut self, sound: Sound) -> Self {
        self.sound = sound;
        self
    }
}

/// The shared interactive element: a stable `key`, a `button` role with `label`, focusable
/// (unless `disabled`), focused by a pointer press, pressed by Space/Enter, with the one focus
/// look for its [`Look`] and [`Ring`], its declared [`Confirm`] and `on_press`. Callers add size,
/// layout, content and press feedback.
///
/// A real pointer/touch activation plays the control's sound before `on_press` runs (through the
/// state's [`PointerHost`], so test states stay silent); keyboard, gamepad and assistive-technology
/// activation do not, because `input::dispatch` already played theirs. Installed here so every
/// control sounds the same without its owner remembering to ask. Rune never presses a disabled
/// control, so it stays silent.
pub fn interactive<S: PointerHost>(
    control: Control,
    on_press: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let sound = control.sound;
    surface(control).chain_on_press_tx(move |s: &mut S, tx: &mut Tx| {
        if tx.press_point().is_some() {
            s.play_sound(sound);
        }
        on_press(s, tx);
    })
}

/// [`interactive`] without a press handler: a disabled or purely decorative control.
pub fn surface(control: Control) -> El {
    let Control {
        key,
        label,
        confirm,
        look,
        ring,
        disabled,
        sound: _,
    } = control;
    let c = palette();
    let mut b = el()
        .data(FocusTarget {
            key: key.clone(),
            enabled: !disabled,
        })
        .key(key);
    b = match confirm {
        Confirm::Name => b.description(label.clone()),
        Confirm::Verb(verb) => b.description_static(verb),
        Confirm::Nothing => b,
    };
    let mut b = b
        .role("button")
        .label(label)
        .focusable(!disabled)
        .focus_on_press()
        .press_on_return()
        .motion(motion::STATE);

    // Rest. Every button-like look carries a 1 pt border (transparent when filled) so the
    // content box is the same width in every variant, as the Dioxus `border` class does.
    b = match look {
        Look::Solid { fill, .. } => b
            .fill(fill)
            .border(border::HAIRLINE, Color::TRANSPARENT)
            .press_brightness(0.82),
        Look::Outline => b
            .fill(c.background)
            .border(border::HAIRLINE, c.input)
            .press_fill(c.accent),
        Look::Ghost => b
            .fill(Color::TRANSPARENT)
            .border(border::HAIRLINE, Color::TRANSPARENT)
            .press_fill(c.accent),
        Look::Card => b.fill(c.card).border(border::THICK, c.border),
        Look::Bare => b,
    };

    if disabled {
        // No focus styles: see the module docs for how a disabled control lit up as focused.
        return b
            .disabled(true)
            .no_focus_ring()
            .layer_opacity(opacity::DISABLED);
    }

    b = match look {
        Look::Solid { wash, .. } => b.focus_fill(c.background.alpha(wash)),
        Look::Outline | Look::Card => b.focus_fill(c.accent),
        Look::Ghost => b.focus_fill(c.accent).focus_border(c.foreground),
        Look::Bare => b,
    };
    match ring {
        Ring::Control => b.focus_ring(focus::WIDTH, focus::OFFSET, c.ring),
        Ring::Card => b
            .focus_ring(focus::CARD_WIDTH, focus::CARD_OFFSET, c.ring)
            .focus_ring_radius(radius::XL + focus::CARD_OFFSET + focus::CARD_WIDTH),
        Ring::Child => b.no_focus_ring(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disabled_control_is_not_focusable() {
        fn view(_: &(), _: &mut rune::Cx<()>) -> El {
            rune::row()
                .size(300.0, 80.0)
                .child(
                    surface(Control::new("on", "On", Look::Ghost, Ring::Control)).size(80.0, 40.0),
                )
                .child(
                    surface(Control::new("off", "Off", Look::Ghost, Ring::Control).disabled(true))
                        .size(80.0, 40.0),
                )
        }
        let mut rt = rune::Runtime::new((), view, (300.0, 80.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        let node = |key: &str| {
            rt.elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap()
        };
        assert!(node("on").focusable);
        assert_eq!(node("on").role, "button");
        assert!(!node("off").focusable);
        assert_eq!(node("off").layer_opacity, opacity::DISABLED);
    }
}
