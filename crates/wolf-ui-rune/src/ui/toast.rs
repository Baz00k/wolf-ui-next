//! Toast notifications. OWNER: theme agent. The signatures below are a contract other agents
//! code against — keep them.
use rune::El;
use crate::state::State;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind { Info, Success, Error }

#[derive(Default)]
pub struct Toasts {}

impl Toasts {
    /// Show a toast; returns its id. Auto-dismisses (no polling timer while idle).
    pub fn push(&mut self, _kind: ToastKind, _title: impl Into<String>, _description: Option<String>) -> u64 { 0 }
    pub fn dismiss(&mut self, _id: u64) {}
}

/// Overlay layer drawn above every screen by `screens::view`.
pub fn viewport(_s: &State) -> El { rune::el() }
