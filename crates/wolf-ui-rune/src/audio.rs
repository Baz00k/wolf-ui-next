//! UI sounds (navigate / select / back). OWNER: audio agent. Signatures are a contract — keep them.
use rune::AppHandle;
use crate::state::State;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound { Navigate, Select, Back }

#[derive(Default)]
pub struct AudioState {}

/// Called once from `state::start_services`.
pub fn start(_handle: AppHandle<State>) {}

/// Fire-and-forget; silently does nothing headless or without an audio device.
pub fn play(_s: &State, _sound: Sound) {}
