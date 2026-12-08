//! The bottom action-hint bar: what Confirm / Back / Navigate do right now, with glyphs that
//! match the device the user last touched.
//!
//! Port of `crates/wolf-ui/src/components/action_footer.rs` and the keyboard/gamepad label maps in
//! `crates/wolf-ui/src/input/`. Differences from the browser version:
//!
//! * The hints are computed from state instead of a DOM event, so nothing polls.
//! * The Back hint is tappable. Touch screens need a way back and the Dioxus app only has the
//!   header button; here the chip itself goes back too. Hints are not focusable, so they never
//!   enter spatial navigation (matching the Dioxus footer's `pointer-events-none` role).
//! * Touch mode hides the navigate/select keyboard hints (a finger taps the control directly) and
//!   keeps one big Back chip. Pointer mode keeps the keyboard labels, since a mouse is paired
//!   with a keyboard.

use rune::{Cx, El, TextStyle, el, row, text};

use crate::audio::Sound;
use crate::input::{GamepadFamily, InputMode, input_mode};
use crate::state::State;
use crate::theme::{palette, radius, space, type_};

/// Dioxus `h-14`.
const HEIGHT: f32 = 56.0;

/// One footer entry after the mode has decided what to show.
struct Hint {
    key: &'static str,
    glyph: Option<&'static str>,
    label: &'static str,
    /// Back goes back when tapped; the others are informational.
    back: bool,
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let scale = crate::theme::scale(cx);
    let c = palette();
    let mode = input_mode(s);

    let mut bar = row()
        .key("shell/footer")
        .w_full()
        .h(HEIGHT * scale)
        .items_center()
        .justify_end()
        .px(space::S8 * scale)
        .gap(space::S6 * scale)
        .border_sides([1.0, 0.0, 0.0, 0.0], c.border.alpha(0.3))
        .fill(c.card.alpha(0.9));

    for hint in hints(s, mode) {
        bar = bar.child(hint_el(hint, scale));
    }
    bar
}

fn hints(s: &State, mode: InputMode) -> Vec<Hint> {
    let back = crate::shell::can_go_back(s);
    let has_focus = s.focus.current().is_some();

    if mode == InputMode::Touch {
        return if back {
            vec![Hint {
                key: "shell/footer/back",
                glyph: None,
                label: "Back",
                back: true,
            }]
        } else {
            Vec::new()
        };
    }

    let mut hints = Vec::with_capacity(3);
    hints.push(Hint {
        key: "shell/footer/navigate",
        glyph: Some(glyph(mode, Kind::Navigate)),
        label: "Navigate",
        back: false,
    });
    if back {
        hints.push(Hint {
            key: "shell/footer/back",
            glyph: Some(glyph(mode, Kind::Back)),
            label: "Back",
            back: true,
        });
    }
    if has_focus {
        hints.push(Hint {
            key: "shell/footer/select",
            glyph: Some(glyph(mode, Kind::Confirm)),
            label: "Select",
            back: false,
        });
    }
    hints
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Confirm,
    Back,
    Navigate,
}

/// Dioxus glyph labels per source. Pointer uses the keyboard labels (a mouse is paired with one).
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
        Kind::Back => "Esc",
        Kind::Navigate => "Arrows",
    }
}

fn xbox_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Confirm => "A",
        Kind::Back => "B",
        Kind::Navigate => "D-pad",
    }
}

fn playstation_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Confirm => "Cross",
        Kind::Back => "Circle",
        Kind::Navigate => "D-pad",
    }
}

fn switch_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Confirm => "A",
        Kind::Back => "B",
        Kind::Navigate => "D-pad",
    }
}

fn hint_el(hint: Hint, scale: f32) -> El {
    let c = palette();
    let mut item = row()
        .key(hint.key)
        .items_center()
        .gap(space::S2 * scale)
        .padding(space::S1 * scale);

    match hint.glyph {
        Some(glyph) => {
            item = item.child(keycap(glyph, scale));
        }
        None => {
            // Touch Back: a full-size tap target instead of a keycap.
            item = item
                .h(HEIGHT * scale - space::S3 * scale)
                .px(space::S5 * scale)
                .radius(radius::LG)
                .border(2.0, c.input)
                .fill(c.card);
        }
    }

    item = item.child(
        text(hint.label.to_owned())
            .key("label")
            .font(type_::BUTTON)
            .color(c.muted_foreground),
    );

    if hint.back {
        item = item
            .cursor(rune::Cursor::Pointer)
            .radius(radius::MD)
            .on_press_tx(|s: &mut State, tx: &mut rune::Tx| {
                if crate::screens::on_back(s, tx) {
                    crate::audio::play(s, Sound::Back);
                }
            });
    }
    item
}

fn keycap(label: &str, scale: f32) -> El {
    let c = palette();
    el().key("keycap")
        .h(32.0 * scale)
        .min_w(32.0 * scale)
        .center()
        .px(space::S2 * scale)
        .radius(radius::MD)
        .border(1.0, c.border.alpha(0.8))
        .fill(c.card)
        .child(
            text(label.to_owned())
                .key("text")
                .font(TextStyle::new(14.0, 700.0).mono())
                .color(c.card_foreground)
                .text_case(rune::TextCase::Uppercase),
        )
}
