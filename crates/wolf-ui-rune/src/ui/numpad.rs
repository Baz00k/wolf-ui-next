//! PIN / numeric entry keypad (`crates/wolf-ui/src/components/primitives/numpad.rs`).
//!
//! Keys are `<prefix>-1` … `<prefix>-0`, `<prefix>-backspace`, `<prefix>-clear`, so two keypads
//! never collide and the focus system can target digits by key.
//!
//! Layout mirrors the Dioxus `Numpad`: a 3-column grid with `gap-2 sm:gap-3`, digits 1–9 then
//! Delete / 0 / Clear in Ghost rows. Digit `1` autofocuses (as in the Dioxus app).

use rune::{Color, El, col, el, row, text};

use crate::theme::{palette, space, type_};

use super::button::{Button, ButtonSize, ButtonVariant};

/// A 3×4 keypad: digits 1–9, Delete, 0, Clear. Digit `1` autofocuses.
pub fn numpad<S: 'static>(
    key_prefix: impl Into<String>,
    on_digit: impl Fn(&mut S, i64) + Clone + 'static,
    on_backspace: impl Fn(&mut S) + Clone + 'static,
    on_clear: impl Fn(&mut S) + Clone + 'static,
) -> El {
    let prefix = key_prefix.into();
    let mut pad = col()
        .key(format!("{prefix}-numpad"))
        .w_full()
        .gap(space::S3);

    for digits in [[1, 2, 3], [4, 5, 6], [7, 8, 9]] {
        let mut line = row()
            .key(format!("{prefix}-row-{}", digits[0] / 3))
            .w_full()
            .gap(space::S3);
        for digit in digits {
            line = line.child(digit_key(&prefix, digit, on_digit.clone()));
        }
        pad = pad.child(line);
    }

    let c = palette();
    let delete = Button::new("Delete")
        .key(format!("{prefix}-backspace"))
        .action_label("Delete digit")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Lg)
        .grow()
        .content(action_label(
            backspace_glyph(c.foreground, 20.0),
            "Delete",
            false,
        ))
        .on_press(on_backspace);
    let clear = Button::new("Clear")
        .key(format!("{prefix}-clear"))
        .action_label("Clear input")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Lg)
        .grow()
        .content(action_label(
            trash_glyph(c.foreground, 20.0),
            "Clear",
            false,
        ))
        .on_press(on_clear);

    pad.child(
        row()
            .key(format!("{prefix}-row-4"))
            .w_full()
            .gap(space::S3)
            .child(delete)
            .child(digit_key(&prefix, 0, on_digit))
            .child(clear),
    )
}

fn digit_key<S: 'static>(prefix: &str, digit: i64, on_digit: impl Fn(&mut S, i64) + 'static) -> El {
    Button::new(digit.to_string())
        .key(format!("{prefix}-{digit}"))
        .action_label(format!("Enter {digit}"))
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Lg)
        .font(type_::NUMPAD)
        .grow()
        .autofocus(digit == 1)
        .on_press(move |s: &mut S| on_digit(s, digit))
}

/// Icon + label content in the Button's own `gap-3` rhythm (Dioxus `Button` children).
fn action_label(icon: El, label: &str, muted: bool) -> El {
    let c = palette();
    let color = if muted {
        c.muted_foreground
    } else {
        c.foreground
    };
    row()
        .key("content")
        .items_center()
        .gap(space::S3)
        .child(icon)
        .child(
            text(label.to_owned())
                .key("label")
                .font(type_::BUTTON_LG)
                .color(color)
                .a11y_hidden(),
        )
}

fn svg_glyph(key: &'static str, path: &'static str, color: Color, size: f32) -> El {
    el().key(key).size(size, size).a11y_hidden().child(
        el().key("glyph").size(size, size).a11y_hidden().shape(
            rune::Shape::new()
                .view_box(24.0, 24.0)
                .fill_svg(path, color),
        ),
    )
}

/// Material `backspace` glyph on a 24×24 view box, the Dioxus `HiBackspace` stand-in.
fn backspace_glyph(color: Color, size: f32) -> El {
    svg_glyph(
        "backspace",
        "M22 3H7c-.69 0-1.23.35-1.59.88L0 12l5.41 8.11c.36.53.9.89 1.59.89h15c1.1 0 2-.9 2-2V5c0-1.1-.9-2-2-2zm-3 12.59L17.59 17 14 13.41 10.41 17 9 15.59 12.59 12 9 8.41 10.41 7 14 10.59 17.59 7 19 8.41 15.41 12 19 15.59z",
        color,
        size,
    )
}

/// Material `delete` glyph on a 24×24 view box, the Dioxus `HiTrash` stand-in.
fn trash_glyph(color: Color, size: f32) -> El {
    svg_glyph(
        "trash",
        "M6 19c0 1.1.9 2 2 2h8c1.1 0 2-.9 2-2V7H6v12zM19 4h-3.5l-1-1h-5l-1 1H5v2h14V4z",
        color,
        size,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numpad_builds_ten_digits_and_actions() {
        #[derive(Default)]
        struct S {
            digits: Vec<i64>,
        }
        fn view(_: &S, _: &mut rune::Cx<S>) -> El {
            numpad(
                "pin",
                |s: &mut S, d| s.digits.push(d),
                |_s: &mut S| {},
                |_s: &mut S| {},
            )
        }
        let mut rt = rune::Runtime::new(
            S::default(),
            view,
            (400.0, 500.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        for i in (1..=9).chain(0..=0) {
            let (x, y) = rt
                .find(&format!("pin-{i}"))
                .unwrap_or_else(|| panic!("digit {i}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.digits, (1..=9).chain(0..=0).collect::<Vec<i64>>());
        assert!(rt.find("pin-backspace").is_some());
        assert!(rt.find("pin-clear").is_some());
        // The action keys draw their Dioxus icons + labels.
        let labels: Vec<_> = rt.elements().into_iter().filter_map(|e| e.text).collect();
        assert!(
            labels.iter().any(|t| t == "Delete"),
            "Delete label: {labels:?}"
        );
        assert!(
            labels.iter().any(|t| t == "Clear"),
            "Clear label: {labels:?}"
        );
    }
}
