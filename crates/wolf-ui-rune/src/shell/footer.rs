//! The bottom action-hint bar: what Navigate / Back / Sort / Confirm do right now, with glyphs
//! that match the device the user last touched.
//!
//! The hint list is derived from [`State`], one scope per source:
//!
//! * the root scope always offers `Navigate`, plus `Cancel "Back"` once history exists;
//! * the apps grid scope adds `Menu "Sort"`;
//! * an open dialog's scope offers `Cancel "Cancel"`;
//! * the focused control offers `Accept` with its own action label, the Confirm verb it declared
//!   through [`crate::ui::interactive::Confirm`] (captured by [`crate::focus`] with every element
//!   snapshot).
//!
//! Nothing polls.
//!
//! Geometry is fixed, not scaled per breakpoint: a 56 pt bar with 32 pt keycaps and 14 pt mono
//! labels at every window size. Those are design points, so the global UI scale
//! ([`crate::theme::ui_scale`]) draws them at 2× the pixels on a 4K stream and the bar keeps its
//! share of the screen.
//!
//! The hints are informational and take no pointer input, so touch and pointer users go back
//! through the header button. A mouse and a touch screen both show the keyboard chips.

use rune::{Cx, El, Shadow, TextStyle, el, row, text};

use crate::input::{GamepadFamily, InputMode, input_mode};
use crate::state::State;
use crate::theme::{palette, radius, space, type_};

/// Bar height: 56 pt at every window size.
const HEIGHT: f32 = 56.0;
/// Keycap minimum height and width: 32 pt.
const KEY_HEIGHT: f32 = 32.0;
/// Horizontal keycap padding: 10 pt plus the 1 pt border, which Rune paints inside the element's
/// box.
const KEY_PAD: f32 = 11.0;
/// Keycap label: 14 pt bold monospace.
const KEY_FONT: TextStyle = TextStyle::new(14.0, 700.0).lh(14.0).mono();

/// What a footer entry does, so the glyph follows the input source.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Navigate,
    Confirm,
    Cancel,
    Menu,
}

/// One footer entry after the mode has decided what to show.
struct Hint {
    /// Stable key for focus-tree proofs and tests.
    key: &'static str,
    kind: Kind,
    label: String,
}

/// Below this width (a portrait phone) the hints do not fit on one row, so the bar tightens its
/// spacing and keeps only Back/Cancel and the focused control's action: Navigate and Sort are
/// the ones a player can do without being told.
const NARROW_WIDTH: f32 = 640.0;

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let c = palette();
    let mode = input_mode(s);
    let narrow = cx.window_size().0 < NARROW_WIDTH;
    let spacing = if narrow { space::S4 } else { space::S8 };

    let mut bar = row()
        .key("shell/footer")
        .w_full()
        .h(HEIGHT)
        .items_center()
        .justify_end()
        .px(spacing)
        .gap(if narrow { space::S4 } else { space::S6 })
        // Right-aligned hints, so a label change re-lays out every hint to its left. Rune
        // animates layout by default, which slid the whole bar sideways on every focus move;
        // land this bar's layout at once so hints take their final places on the frame they
        // change.
        .instant_changes()
        // A hairline rule above the card fill.
        .border_sides([1.0, 0.0, 0.0, 0.0], c.border.alpha(0.15 * 0.3))
        .fill(c.card.alpha(0.9))
        // Above the dialog scrim and below toasts, so the hints stay readable while a dialog is
        // open.
        .paint_order(500);

    let mut hints = hints(s);
    if narrow {
        hints.retain(|hint| matches!(hint.kind, Kind::Cancel | Kind::Confirm));
    }
    for hint in hints {
        bar = bar.child(hint_el(hint, mode));
    }
    bar
}

/// The hint list in display order: root scope, dialog scope, then the focused control. A hint
/// keyed by action replaces an earlier one in place (`Cancel` takes the `Back` slot while a
/// dialog is open), which is why the order below is root → dialog → accept.
fn hints(s: &State) -> Vec<Hint> {
    let modal = s.dialogs.open.is_some();
    let mut hints = Vec::with_capacity(4);

    hints.push(Hint {
        key: "shell/footer/navigate",
        kind: Kind::Navigate,
        label: "Navigate".to_owned(),
    });
    if modal {
        // An open dialog offers `Cancel "Cancel"`.
        hints.push(Hint {
            key: "shell/footer/back",
            kind: Kind::Cancel,
            label: "Cancel".to_owned(),
        });
    } else if crate::shell::can_go_back(s) {
        hints.push(Hint {
            key: "shell/footer/back",
            kind: Kind::Cancel,
            label: "Back".to_owned(),
        });
    }
    if !modal && crate::screens::apps::sort_in_scope(s) {
        // Sort applies to the app grid only: the filter buttons and header controls live in the
        // top-bar scope and show no Sort hint.
        hints.push(Hint {
            key: "shell/footer/sort",
            kind: Kind::Menu,
            label: "Sort".to_owned(),
        });
    }
    if let Some(label) = s.focus.current().and_then(|key| s.focus.confirm_of(key)) {
        hints.push(Hint {
            key: "shell/footer/select",
            kind: Kind::Confirm,
            label: label.to_owned(),
        });
    }
    hints
}

fn hint_el(hint: Hint, mode: InputMode) -> El {
    let c = palette();

    row()
        .key(hint.key)
        .items_center()
        .gap(space::S2)
        .child(keycap(glyph(mode, hint.kind)))
        .child(
            text(hint.label)
                .key("label")
                .font(type_::BUTTON)
                .color(c.muted_foreground),
        )
}

/// A keycap: 32 pt tall, card fill, hairline border and a 1 px inset highlight along the bottom.
fn keycap(label: &'static str) -> El {
    let c = palette();

    el().key("keycap")
        .h(KEY_HEIGHT)
        .min_w(KEY_HEIGHT)
        .center()
        .px(KEY_PAD)
        .radius(radius::MD)
        .border(1.0, c.border.alpha(0.15 * 0.8))
        .fill(c.card)
        .box_shadow(Shadow {
            x: 0.0,
            y: -1.0,
            blur: 0.0,
            spread: 0.0,
            color: rune::Color::WHITE.alpha(0.12),
            inset: true,
        })
        .child(
            text(label)
                .key("text")
                .font(KEY_FONT)
                .color(c.card_foreground)
                .text_case(rune::TextCase::Uppercase),
        )
}

/// Chip labels per input source. Pointer and touch use the keyboard labels: a touch screen has no
/// buttons to name.
fn glyph(mode: InputMode, kind: Kind) -> &'static str {
    match mode {
        InputMode::Keyboard | InputMode::Pointer | InputMode::Touch => keyboard_label(kind),
        InputMode::Gamepad(GamepadFamily::PlayStation) => playstation_label(kind),
        InputMode::Gamepad(GamepadFamily::Switch) => switch_label(kind),
        InputMode::Gamepad(GamepadFamily::Xbox | GamepadFamily::Generic) => xbox_label(kind),
    }
}

fn keyboard_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Confirm => "Enter",
        Kind::Cancel => "Esc",
        Kind::Menu => "F",
        Kind::Navigate => "Arrows",
    }
}

fn xbox_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Confirm => "A",
        Kind::Cancel => "B",
        Kind::Menu => "Y",
        Kind::Navigate => "D-pad",
    }
}

fn playstation_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Confirm => "Cross",
        Kind::Cancel => "Circle",
        Kind::Menu => "Triangle",
        Kind::Navigate => "D-pad",
    }
}

fn switch_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Confirm => "A",
        Kind::Cancel => "B",
        Kind::Menu => "X",
        Kind::Navigate => "D-pad",
    }
}

#[cfg(test)]
mod tests;
