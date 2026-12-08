//! The ONE focus system: spatial (2D) navigation between focusable elements for gamepad,
//! arrow keys and remote. OWNER: focus agent. Signatures below are a contract — keep them.
use rune::Tx;
use crate::state::State;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavDirection { Up, Down, Left, Right }

#[derive(Default)]
pub struct FocusState {}

/// Move focus to the geometric neighbour in `dir`. Returns false at an edge (nothing moved).
pub fn move_focus(_s: &mut State, _tx: &mut Tx, _dir: NavDirection) -> bool { false }

/// Activate (press) the focused element, as Enter / gamepad A would. Returns false if none.
pub fn activate_focused(_s: &mut State, _tx: &mut Tx) -> bool { false }

/// Call after changing `State::screen`: restores remembered focus or focuses the screen's default.
pub fn on_screen_changed(_s: &mut State, _tx: &mut Tx) {}
