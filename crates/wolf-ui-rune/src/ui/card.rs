//! Card shell, its parts, the focusable grid trigger and the responsive card grid.
//!
//! Port of `crates/wolf-ui/src/components/primitives/{card,card_grid}.rs`. The trigger is the
//! product-critical one: a poster card must read as focused from a couch. It gets a 4 pt ring
//! at a 4 pt offset, a warm fill wash, a spring `press_scale`, and a keyboard/gamepad press
//! path identical to the pointer path.

use rune::{Cx, El, Tx, col, el, row, text};

use crate::theme::{motion, palette, radius, space, type_};

/// A static card surface with the shared border and radius.
pub fn card(key: impl Into<String>, content: El) -> El {
    let c = palette();
    el().key(key)
        .radius(radius::XL)
        .border(2.0, c.border)
        .fill(c.card)
        .motion(motion::STATE)
        .child(content)
}

/// Card header: title, optional description and optional trailing action.
pub fn card_header(
    title: impl Into<String>,
    description: Option<String>,
    action: Option<El>,
) -> El {
    let c = palette();
    let mut heading = col().key("heading").grow(1.0).min_w(0.0).gap(space::S1);
    heading = heading.child(
        text(title)
            .key("title")
            .font(type_::CARD_TITLE)
            .color(c.card_foreground),
    );
    if let Some(description) = description {
        heading = heading.child(
            text(description)
                .key("description")
                .font(type_::BODY_SM)
                .color(c.muted_foreground)
                .wrap(),
        );
    }
    let mut header = row()
        .key("card-header")
        .w_full()
        .items_center()
        .gap(space::S3)
        .px(space::S6)
        .py(space::S6)
        .border_sides([0.0, 0.0, 2.0, 0.0], c.border.alpha(0.7))
        .child(heading);
    if let Some(action) = action {
        header = header.child(action);
    }
    header
}

/// Padded card body.
pub fn card_content(content: El) -> El {
    el().key("card-content")
        .w_full()
        .px(space::S4)
        .py(space::S4)
        .child(content)
}

/// Card footer with the top hairline.
pub fn card_footer(content: El) -> El {
    let c = palette();
    el().key("card-footer")
        .w_full()
        .padding(space::S4)
        .border_sides([2.0, 0.0, 0.0, 0.0], c.border.alpha(0.7))
        .child(content)
}

/// The focus/press behaviour shared by every grid card.
fn trigger_base(key: impl Into<String>, action_label: impl Into<String>, disabled: bool) -> El {
    let c = palette();
    el().key(key)
        .role("button")
        .label(action_label)
        .focusable(!disabled)
        .focus_on_press()
        .press_on_return()
        .motion(motion::LIFT)
        .w_full()
        .aspect_ratio(0.75)
        .radius(radius::XL)
        .border(2.0, c.border)
        .fill(c.card)
        .hover(c.foreground.alpha(0.06))
        .hover_brightness(1.08)
        .press_scale(0.985)
        // A couch-distance ring: 4 pt wide, 4 pt clear of the poster.
        .focus_ring(4.0, 4.0, c.ring)
        .focus_ring_radius(radius::XL + 4.0)
}

/// A focusable poster/grid card.
pub fn card_trigger<S: 'static>(
    key: impl Into<String>,
    action_label: impl Into<String>,
    on_press: impl Fn(&mut S) + 'static,
    content: El,
) -> El {
    trigger_base(key, action_label, false)
        .on_press(on_press)
        .child(content)
}

/// [`card_trigger`] with [`Tx`] (open a dialog, push a toast, move focus).
pub fn card_trigger_tx<S: 'static>(
    key: impl Into<String>,
    action_label: impl Into<String>,
    on_press: impl Fn(&mut S, &mut Tx) + 'static,
    content: El,
) -> El {
    trigger_base(key, action_label, false)
        .on_press_tx(on_press)
        .child(content)
}

/// A card that cannot be pressed (loading placeholder, disabled app). Not a Tab stop.
pub fn card_trigger_disabled(
    key: impl Into<String>,
    action_label: impl Into<String>,
    content: El,
) -> El {
    trigger_base(key, action_label, true)
        .disabled(true)
        .layer_opacity(0.5)
        .child(content)
}

/// Responsive, centered card grid: `flex-wrap` tracks sized like Dioxus's
/// `repeat(auto-fit, minmax(min(100%, 14rem), 18rem))` / `sm:minmax(18rem, 22rem)`.
///
/// `columns` caps the row so it stays centered on ultra-wide screens; `fit` is accepted for
/// parity with the Dioxus API (Rune's flex-wrap already collapses empty tracks).
pub fn card_grid<S>(
    cx: &mut Cx<S>,
    columns: usize,
    fit: bool,
    cards: impl IntoIterator<Item = El>,
) -> El {
    let _ = fit;
    let width = cx.window_size().0;
    let column_width = crate::theme::card_width(width, columns);
    let gap = if width >= 1280.0 {
        space::S6
    } else {
        space::S4
    };
    row()
        .key("card-grid")
        .w_full()
        .flex_wrap()
        .justify_center()
        .gap(gap)
        .padding(space::S2)
        .children(
            cards
                .into_iter()
                .map(|c| col().key("cell").w(column_width).child(c)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trigger_is_focusable_and_presses() {
        #[derive(Default)]
        struct S {
            n: usize,
        }
        fn view(_: &S, cx: &mut Cx<S>) -> El {
            el().key("root").size(400.0, 400.0).child(card_grid(
                cx,
                4,
                true,
                (0..4).map(|i| {
                    card_trigger(format!("card-{i}"), "Launch", |s: &mut S| s.n += 1, el())
                }),
            ))
        }
        let mut rt = rune::Runtime::new(
            S::default(),
            view,
            (800.0, 600.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let (x, y) = rt.find("card-1").expect("card");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.n, 1);
    }
}
