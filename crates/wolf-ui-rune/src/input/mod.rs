//! Input: gamepad (gilrs), keyboard mapping, key repeat, current input mode. OWNER: input agent.
//! Signatures below are a contract — keep them.
use rune::{AppHandle, KeyEvent, Tx};
use crate::state::State;

/// Abstract UI action, produced by every input device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action { Up, Down, Left, Right, Confirm, Back }

#[derive(Default)]
pub struct InputState {}

/// Spawn the gamepad reader (called once from `state::start_services`).
pub fn start_gamepad(_handle: AppHandle<State>) {}

/// Window-wide key hook registered in main.rs. Return true when consumed.
pub fn on_key_capture(_s: &mut State, _key: &KeyEvent, _tx: &mut Tx) -> bool { false }

/// Route an action: directions → focus::move_focus, Confirm → focus::activate_focused,
/// Back → screens::on_back. Plays the matching sound.
pub fn dispatch(_s: &mut State, _tx: &mut Tx, _action: Action) -> bool { false }
