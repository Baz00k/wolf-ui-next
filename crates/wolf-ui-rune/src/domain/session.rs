//! The Moonlight stream session this UI runs inside. Ported from
//! `crates/wolf-ui/src/domain/session.rs` without Dioxus.

use rune::Tx;

use crate::state::State;
use crate::ui::toast::ToastKind;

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

/// Ends this stream session ("End session" on the profiles screen).
pub fn stop_current_session(s: &mut State, tx: &mut Tx) {
    if s.domain.stopping_session {
        return;
    }
    s.shell.session_failed = false;
    let Ok(session_id) = session_id(s).map(str::to_string) else {
        s.shell.session_failed = true;
        s.toasts
            .push(tx, ToastKind::Error, STOP_SESSION_ERROR, None);
        return;
    };
    let Some(api) = s.api.clone() else {
        return;
    };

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
        |s, tx, result| {
            s.domain.stopping_session = false;
            match result {
                Ok(()) => {
                    s.shell.session_failed = false;
                    tracing::info!("stream session stopped");
                }
                Err(error) => {
                    s.shell.session_failed = true;
                    tracing::warn!(%error, "failed to end session");
                    s.toasts
                        .push(tx, ToastKind::Error, STOP_SESSION_ERROR, None);
                }
            }
            tx.instant();
            crate::api::Update::Changed
        },
    );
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
