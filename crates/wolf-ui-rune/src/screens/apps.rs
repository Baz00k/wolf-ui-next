use rune::{Cx, El};
use crate::state::State;

#[derive(Default)]
pub struct AppsState {}

pub fn view(_s: &State, _profile_id: &str, _cx: &mut Cx<State>) -> El { super::todo_screen("apps") }
