use rune::{Cx, El};
use crate::state::State;

pub fn view(_s: &State, _cx: &mut Cx<State>) -> El { super::todo_screen("image_updates") }
