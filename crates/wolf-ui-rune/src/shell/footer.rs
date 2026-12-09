//! The bottom action-hint bar: what Navigate / Back / Sort / Confirm do right now, with glyphs
//! that match the device the user last touched.
//!
//! Port of `crates/wolf-ui/src/components/action_footer.rs` and the keyboard/gamepad label maps in
//! `crates/wolf-ui/src/input/`. The browser resolves hints from DOM attributes:
//!
//! * the root scope always promises `Navigate`, plus `Cancel "Back"` once history exists;
//! * the apps grid scope adds `Menu "Sort"`;
//! * an open dialog's scope promises `Cancel "Cancel"`;
//! * the focused control promises `Accept` with its own action label.
//!
//! Here the same list is derived from `State`: the Confirm verb the focused control declared
//! ([`crate::ui::interactive::Confirm`], captured by [`crate::focus`] with every element snapshot)
//! replaces the `data-actions` attribute, and the scopes above are the screen/state checks in
//! [`hints`]. Nothing polls.
//!
//! Geometry is **not** scaled per breakpoint: the Dioxus footer is a fixed 56 pt bar
//! with 32 pt keycaps and 14 pt mono labels at every window size, and 1:1 fidelity is the point.
//! Those are design points: the global UI scale ([`crate::theme::ui_scale`]) draws them at 2×
//! the pixels on a 4K stream, so the bar keeps its share of the screen.
//! The hints are informational; in Dioxus the bar is `pointer-events-none`, so touch and pointer
//! users go back through the header button, and every input mode keeps the same chip labels
//! (a mouse and a touch screen both count as `MouseKeyboard` there).

use rune::{Cx, El, Shadow, TextStyle, el, row, text};

use crate::input::{GamepadFamily, InputMode, input_mode};
use crate::state::State;
use crate::theme::{palette, radius, space, type_};

/// Dioxus `h-14`.
const HEIGHT: f32 = 56.0;
/// Dioxus `min-h-8`.
const KEY_HEIGHT: f32 = 32.0;
/// Dioxus `px-2.5` (10 pt each side). The extra 1 pt is the border: the browser draws it
/// outside the padding box, while Rune's border paints inside the element's box.
const KEY_PAD: f32 = 11.0;
/// Dioxus `text-sm font-bold` in a monospace family.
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

pub fn view(s: &State, _cx: &mut Cx<State>) -> El {
    let c = palette();
    let mode = input_mode(s);

    let mut bar = row()
        .key("shell/footer")
        .w_full()
        .h(HEIGHT)
        .items_center()
        .justify_end()
        .px(space::S8)
        .gap(space::S6)
        // The hints are right-aligned, so a label change or a hint appearing/disappearing
        // re-lays out every hint to its left. Rune animates layout by default, which slid the
        // whole bar in peripheral vision on every focus move. Land this bar's layout at once:
        // hints take their final places on the frame they change. Delete this line to bring the
        // slide back.
        .instant_changes()
        // Dioxus `border-t border-border/30`: 1 px of 15 % white at 30 %.
        .border_sides([1.0, 0.0, 0.0, 0.0], c.border.alpha(0.15 * 0.3))
        // Dioxus `bg-card/90`.
        .fill(c.card.alpha(0.9))
        // Dioxus `z-500`: the footer paints over the dialog scrim (`z-100`) and under toasts
        // (`z-1000`), so its hints stay readable while a dialog is open.
        .paint_order(500);

    for hint in hints(s) {
        bar = bar.child(hint_el(hint, mode));
    }
    bar
}

/// The hint list, in the order the Dioxus footer collects it: root scope, focused scope, then the
/// focused control. A hint keyed by action replaces an earlier one in place (`Cancel` takes the
/// `Back` slot while a dialog is open), which is why the order below is root → dialog → accept.
fn hints(s: &State) -> Vec<Hint> {
    let modal = s.dialogs.open.is_some();
    let mut hints = Vec::with_capacity(4);

    hints.push(Hint {
        key: "shell/footer/navigate",
        kind: Kind::Navigate,
        label: "Navigate".to_owned(),
    });
    if modal {
        // Every Dioxus dialog scope promises `Cancel "Cancel"`.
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
        // `apps.rs` puts `data-scope-actions` on the grid section only: the filter buttons and
        // header controls live in the top-bar scope and show no Sort hint.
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
                // Dioxus `text-base font-medium leading-none text-muted-foreground`.
                .font(type_::BUTTON)
                .color(c.muted_foreground),
        )
}

/// Dioxus `kbd`: 32 pt tall, 10 pt side padding, 1 px border at 80 % of the border token, card
/// fill, a 14 pt bold uppercase monospace label and a 1 px inset highlight at the bottom.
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

/// Dioxus glyph labels per source. Pointer and touch use the keyboard labels: the browser treats
/// both as `MouseKeyboard`, and a touch screen has no buttons to name.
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
