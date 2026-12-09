//! The Moonlight stream session this UI runs inside. Ported from
//! `crates/wolf-ui/src/domain/session.rs` without Dioxus.

use super::Outcome;
use crate::state::State;

pub const WOLF_SESSION_ID_ENV: &str = "WOLF_SESSION_ID";

pub const STOP_SESSION_ERROR: &str = "The session could not be ended. Try again.";

/// Reads the session id through an injectable env getter so it is testable.
pub fn session_id_from_env(get_env: impl FnOnce(&str) -> Option<String>) -> Result<String, String> {
    get_env(WOLF_SESSION_ID_ENV)
        .filter(|session_id| !session_id.trim().is_empty())
        .ok_or_else(|| format!("{WOLF_SESSION_ID_ENV} is not set."))
}

/// The session id of this process (headless scenes and tests usually have none).
pub fn current_session_id() -> Result<String, String> {
    session_id_from_env(|key| std::env::var(key).ok())
}

/// The session id recorded in state, set once when services start.
pub fn session_id(s: &State) -> Result<&str, String> {
    match &s.domain.session_id {
        Ok(session_id) => Ok(session_id.as_str()),
        Err(error) => Err(error.clone()),
    }
}

/// Ends this stream session ("End session" on the profiles screen). Returns the outcome at once
/// when there is no session to end; otherwise [`Outcome::SessionStopped`] arrives when Wolf
/// answers. Does nothing while a stop is already in flight.
pub fn stop_current_session(s: &mut State) -> Option<Outcome> {
    if s.domain.stopping_session {
        return None;
    }
    let session_id = match session_id(s) {
        Ok(session_id) => session_id.to_string(),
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
    fn session_id_from_env_rejects_empty_values() {
        let error = session_id_from_env(|_| Some("   ".to_string()))
            .expect_err("blank session id is rejected");

        assert_eq!(error, "WOLF_SESSION_ID is not set.");
    }

    #[test]
    fn session_id_from_env_rejects_missing_values() {
        let error = session_id_from_env(|_| None).expect_err("missing session id is rejected");

        assert_eq!(error, "WOLF_SESSION_ID is not set.");
    }
}
