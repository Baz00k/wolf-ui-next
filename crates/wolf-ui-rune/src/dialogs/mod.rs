//! Modal dialogs: app actions, lobby actions, profile PIN. OWNER: wave-2 dialogs agent.
//! Signatures below are a contract other agents code against — keep them.
use rune::{Cx, El, Tx};
use crate::state::State;

/// Which dialog is open. Dialogs look up their data in `s.domain` by id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dialog {
    /// Opened from an app card on the Apps screen (start / connect / co-op / stop / download / update).
    AppActions { profile_id: String, app_id: String },
    /// Opened from a multi-user lobby on the Profiles screen (join with optional PIN / stop).
    LobbyActions { lobby_id: String },
    /// PIN gate before entering a PIN-protected profile; on success navigates to its apps.
    ProfilePin { profile_id: String },
}

#[derive(Default)]
pub struct DialogState {
    pub open: Option<Dialog>,
}

/// Open a dialog (replaces any open one) and move focus into it.
pub fn open(s: &mut State, _tx: &mut Tx, dialog: Dialog) { s.dialogs.open = Some(dialog); }

/// Close the open dialog; returns false if none was open. Used by Back.
pub fn close(s: &mut State, _tx: &mut Tx) -> bool { s.dialogs.open.take().is_some() }

/// Modal overlay drawn by `screens::view` above the current screen, or `None`.
pub fn view(_s: &State, _cx: &mut Cx<State>) -> Option<El> { None }
