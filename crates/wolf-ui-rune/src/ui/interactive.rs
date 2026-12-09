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

use rune::{Color, El, TxHandler, el};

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

/// The shared pointer-activation blip: a real click/tap asks for `sound`, keyboard, gamepad and
/// assistive-technology activation do not (their sound belongs to `input::dispatch`, so playing
/// one here would double it). The handler is state-erased so [`interactive`] stays usable by the
/// primitives' own test states; only the app's [`crate::state::State`] has audio.
fn pointer_press_sound(sound: Sound) -> TxHandler {
    TxHandler::from_erased(move |state, tx| {
        if tx.press_point().is_none() {
            return;
        }
        if let Some(s) = state.cast::<crate::state::State>() {
            crate::audio::play(s, sound);
        }
    })
}

/// The shared interactive element: a stable `key`, a `button` role with `label`, focusable
/// (unless `disabled`), focused by a pointer press, pressed by Space/Enter, with the one focus
/// look for its [`Look`] and [`Ring`]. Callers add size, layout, content, press feedback and the
/// press handler.
///
/// `sound` is the blip a real pointer/touch activation plays (the keyboard/gamepad path already
/// plays its sound in `input::dispatch`). The handler is installed here so every control built on
/// this surface sounds the same without its owner remembering to ask; callers must attach their
/// own press handler with `chain_on_press_tx` to keep it.
pub fn interactive(
    key: impl Into<String>,
    label: impl Into<String>,
    look: Look,
    ring: Ring,
    disabled: bool,
    sound: Sound,
) -> El {
    let c = palette();
    let key = key.into();
    let mut b = el()
        .data(FocusTarget {
            key: key.clone(),
            enabled: !disabled,
        })
        .key(key)
        .role("button")
        .label(label)
        .focusable(!disabled)
        .focus_on_press()
        .press_on_return()
        .motion(motion::STATE);
    // A disabled control is inert, so it must not sound like it did something.
    if !disabled {
        b = b.chain_on_press_handler(pointer_press_sound(sound));
    }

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
                    interactive("on", "On", Look::Ghost, Ring::Control, false, Sound::Select)
                        .size(80.0, 40.0),
                )
                .child(
                    interactive(
                        "off",
                        "Off",
                        Look::Ghost,
                        Ring::Control,
                        true,
                        Sound::Select,
                    )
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
