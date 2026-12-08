//! Product logic ported from crates/wolf-ui/src/domain without Dioxus. OWNER: domain agent.
use crate::state::State;

#[derive(Default)]
pub struct DomainState {}

/// Called once when the API is available (first load, event listener, ...).
pub fn on_services_started(_s: &mut State) {}
