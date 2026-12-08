//! Input: gamepad (gilrs), keyboard mapping, key repeat, current input mode. OWNER: focus/input agent.
use rune::AppHandle;
use crate::state::State;

#[derive(Default)]
pub struct InputState {}

pub fn start_gamepad(_handle: AppHandle<State>) {}
