use rune::{Cx, El};
use crate::state::State;

#[derive(Default)]
pub struct SettingsState {}

pub fn view(_s: &State, _cx: &mut Cx<State>) -> El { super::todo_screen("settings") }
