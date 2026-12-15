//! Helpers shared by the headless test modules.

use crate::state::State;

/// The key of the element Rune shows focused, if any.
pub fn focused(rt: &rune::Runtime<State>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}
