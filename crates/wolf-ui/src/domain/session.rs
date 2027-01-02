//! The Moonlight stream session this UI runs inside.

use super::Outcome;
use crate::state::State;

const WOLF_SESSION_ID_ENV: &str = "WOLF_SESSION_ID";

pub const STOP_SESSION_ERROR: &str = "The session could not be ended. Try again.";

/// Reads the session id through an injectable env getter so it is testable.
pub(super) fn session_id_from_env(
    get_env: impl FnOnce(&str) -> Option<String>,
) -> Result<String, String> {
    get_env(WOLF_SESSION_ID_ENV)
        .filter(|session_id| !session_id.trim().is_empty())
        .ok_or_else(|| format!("{WOLF_SESSION_ID_ENV} is not set."))
}

/// The session id of this process (headless scenes and tests usually have none).
pub fn current_session_id() -> Result<String, String> {
    session_id_from_env(|key| std::env::var(key).ok())
}

/// Ends this stream session ("End session" on the profiles screen). Returns the outcome at once
/// when there is no session to end; otherwise [`Outcome::SessionStopped`] arrives when Wolf
/// answers. Does nothing while a stop is already in flight.
pub fn stop_current_session(s: &mut State) -> Option<Outcome> {
    if s.domain.stopping_session {
        return None;
    }
    let session_id = match s.domain.session_id.clone() {
        Ok(session_id) => session_id,
        Err(error) => return Some(Outcome::SessionStopped(Err(error))),
    };
    let api = s.api.clone()?;

    s.domain.stopping_session = true;
    api.run(
        move |client| async move {
            let response = client
                .sessions()
                .stop(&session_id)
                .await
                .map_err(|error| error.to_string())?;
            if !response.success {
                return Err("Wolf did not stop the session.".to_string());
            }
            Ok(())
        },
        |s, _tx, result| {
            s.domain.stopping_session = false;
            crate::api::Update::Done(Outcome::SessionStopped(result))
        },
    );
    None
}

#[cfg(test)]
mod tests {
    use super::{WOLF_SESSION_ID_ENV, session_id_from_env};

    #[test]
    fn session_id_from_env_reads_wolf_session_id() {
        let session_id = session_id_from_env(|key| {
            assert_eq!(key, WOLF_SESSION_ID_ENV);
            Some("moonlight-session-7".to_string())
        })
        .expect("session id is present");

        assert_eq!(session_id, "moonlight-session-7");
    }

    #[test]
    fn session_id_from_env_rejects_blank_or_missing_values() {
        for value in [Some("   ".to_string()), None] {
            let error = session_id_from_env(move |_| value)
                .expect_err("a blank or missing session id is rejected");
            assert_eq!(error, "WOLF_SESSION_ID is not set.");
        }
    }
}
