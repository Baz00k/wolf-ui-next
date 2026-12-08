//! Full-screen text dump of [`crate::state::State`]'s domain data.
//!
//! Used by the `fixtures-dump` scene: the snapshot proves the fixtures (and therefore the domain
//! models) parse, and it doubles as a quick state inspector while debugging.

use rune::tok::{self, type_};
use rune::{Cx, El, col, text};

use crate::state::State;

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let theme = tok::theme(cx.system_dark());
    let lines = crate::fixtures::dump_lines(s);

    col()
        .w_full()
        .h_full()
        .px(20.0)
        .py(14.0)
        .gap(1.0)
        .fill(theme.bg)
        .children(lines.into_iter().map(|line| {
            let secondary = line.starts_with("  ");
            text(line).font(type_::BODY.mono()).color(if secondary {
                theme.text_secondary
            } else {
                theme.text
            })
        }))
}
