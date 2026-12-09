//! Approving a new Moonlight client by PIN from the couch. OWNER: settings agent.
//!
//! Moonlight on a new device asks Wolf to pair and shows a four-digit PIN. Wolf lists the request
//! (`GET /api/v1/pair/pending`, the client's IP and a one-time secret) and waits for someone to
//! hand it the PIN (`POST /api/v1/pair/client`). Wolf answers that call as soon as it has passed
//! the PIN on, before Moonlight and Wolf have checked it in the handshake that follows, so a
//! wrong PIN looks like a success at first. [`pair_and_confirm`] therefore notes the paired
//! clients before sending the PIN and looks for a new one afterwards, for a few seconds at most.
//!
//! Every entry point takes a [`PairingGrant`]: nothing here runs unless the admin enabled
//! `pairing`. Nothing polls while idle. The list loads when the settings page opens, again when
//! Wolf's event stream says a client asked to pair (`PairSignal`) while the page is open, and
//! after each attempt.

use std::collections::HashSet;
use std::time::Duration;

use crate::domain::Loadable;
use crate::permissions::PairingGrant;
use crate::state::{Screen, State};
use crate::ui::toast::ToastKind;

/// Moonlight's pairing PIN is always four digits.
pub const PIN_DIGITS: usize = 4;
/// How long to wait for Wolf to list the new client after it accepted the PIN.
const CONFIRM_WINDOW: Duration = Duration::from_secs(6);
const CONFIRM_STEP: Duration = Duration::from_millis(500);

/// A Moonlight client waiting for its PIN.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairRequest {
    pub secret: String,
    pub client_ip: String,
}

/// How an attempt ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairOutcome {
    /// Wolf lists a new paired client: the device can stream now.
    Paired,
    /// Wolf took the PIN but no new client appeared: almost always a wrong PIN. Wolf has dropped
    /// the request, so Moonlight has to start over.
    NotConfirmed,
    /// Wolf no longer knows the request (pairing was cancelled, or someone else answered it).
    Expired,
    /// Wolf could not be reached; nothing was paired.
    Unreachable,
}

#[derive(Debug, Default)]
pub struct PairingData {
    pub requests: Loadable<Vec<PairRequest>>,
    requesting: bool,
    /// The request whose PIN is being checked (its secret).
    pub submitting: Option<String>,
}

impl PairingData {
    pub fn is_submitting(&self) -> bool {
        self.submitting.is_some()
    }
}

pub const LOAD_ERROR: &str = "Couldn't check for devices waiting to pair.";

/// Load (or refresh) the pending requests. A refresh keeps the rows on screen; never stacks.
pub fn load_requests(s: &mut State, _grant: PairingGrant) {
    if s.domain.pairing.requesting {
        return;
    }
    let Some(api) = s.api.clone() else {
        return;
    };
    if !matches!(s.domain.pairing.requests, Loadable::Ready(_)) {
        s.domain.pairing.requests.set_loading();
    }
    s.domain.pairing.requesting = true;
    api.run(
        |client| async move { client.pairing().pending().await },
        |s, tx, result| {
            s.domain.pairing.requesting = false;
            match result {
                Ok(response) => s.domain.pairing.requests.set_ready(
                    response
                        .requests
                        .into_iter()
                        .map(|request| PairRequest {
                            secret: request.pair_secret,
                            client_ip: request.client_ip,
                        })
                        .collect(),
                ),
                Err(error) => {
                    tracing::warn!(%error, "failed to load pending pair requests");
                    if !matches!(s.domain.pairing.requests, Loadable::Ready(_)) {
                        s.domain.pairing.requests.set_failed(LOAD_ERROR);
                    }
                }
            }
            tx.instant();
        },
    );
}

/// Wolf's event stream says a client asked to pair: refresh the list if the page shows it.
pub fn on_pair_requested(s: &mut State) {
    if s.screen != Screen::Settings {
        return;
    }
    if let Some(grant) = s.domain.permissions.pairing {
        load_requests(s, grant);
    }
}

/// Send `pin` for `request` and confirm the pairing. One attempt at a time; [`finish`] runs on
/// the UI thread with the outcome.
pub fn submit_pin(s: &mut State, _grant: PairingGrant, request: PairRequest, pin: String) {
    if s.domain.pairing.is_submitting() || pin.len() != PIN_DIGITS {
        return;
    }
    let Some(api) = s.api.clone() else {
        return;
    };
    s.domain.pairing.submitting = Some(request.secret.clone());
    let secret = request.secret.clone();
    api.run(
        move |client| async move { pair_and_confirm(&client, &secret, &pin).await },
        move |s, tx, outcome| finish(s, tx, &request, outcome),
    );
}

/// An attempt ended: report it, close the PIN dialog and refresh the list (Wolf dropped the
/// request whatever the outcome, unless it was never reached).
pub fn finish(s: &mut State, tx: &mut rune::Tx, request: &PairRequest, outcome: PairOutcome) {
    s.domain.pairing.submitting = None;
    report(s, tx, request, &outcome);
    crate::dialogs::pair_complete(s, tx);
    if let Some(grant) = s.domain.permissions.pairing {
        load_requests(s, grant);
    }
    tx.instant();
}

/// Report an outcome as a toast (the app's one way of reporting a finished action).
fn report(s: &mut State, tx: &mut rune::Tx, request: &PairRequest, outcome: &PairOutcome) {
    let (kind, title, description) = match outcome {
        PairOutcome::Paired => (
            ToastKind::Success,
            "Device paired",
            format!("{} can start streaming now.", request.client_ip),
        ),
        PairOutcome::NotConfirmed => (
            ToastKind::Error,
            "Pairing didn't finish",
            "Check the PIN and pair again from Moonlight.".to_string(),
        ),
        PairOutcome::Expired => (
            ToastKind::Error,
            "That request has expired",
            "Pair again from Moonlight.".to_string(),
        ),
        PairOutcome::Unreachable => (
            ToastKind::Error,
            "Couldn't reach Wolf",
            "Nothing was paired. Try again.".to_string(),
        ),
    };
    s.toasts.push(tx, kind, title, Some(description));
}

/// Note the paired clients, hand Wolf the PIN, then wait (bounded) for a new paired client.
async fn pair_and_confirm(api: &wolf_api::WolfApi, secret: &str, pin: &str) -> PairOutcome {
    let Ok(before) = paired_ids(api).await else {
        return PairOutcome::Unreachable;
    };
    match api.pairing().pair(secret, pin).await {
        Ok(response) if response.success => {}
        Ok(_) => return PairOutcome::Expired,
        Err(wolf_api::ApiError::Wolf { message, .. }) => {
            tracing::warn!(%message, "Wolf refused the pairing PIN");
            return PairOutcome::Expired;
        }
        Err(error) => {
            tracing::warn!(%error, "pairing request failed");
            return PairOutcome::Unreachable;
        }
    }
    let mut waited = Duration::ZERO;
    while waited < CONFIRM_WINDOW {
        tokio::time::sleep(CONFIRM_STEP).await;
        waited += CONFIRM_STEP;
        if let Ok(after) = paired_ids(api).await
            && after.iter().any(|id| !before.contains(id))
        {
            return PairOutcome::Paired;
        }
    }
    PairOutcome::NotConfirmed
}

async fn paired_ids(api: &wolf_api::WolfApi) -> Result<HashSet<String>, wolf_api::ApiError> {
    Ok(api
        .clients()
        .list()
        .await?
        .clients
        .into_iter()
        .map(|client| client.client_id)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::permissions::Permissions;

    #[test]
    fn nothing_loads_or_submits_without_an_api() {
        let mut s = State::default();
        let grant = Permissions::all().pairing.unwrap();
        load_requests(&mut s, grant);
        assert!(s.domain.pairing.requests.is_not_loaded());
        let request = PairRequest {
            secret: "s".into(),
            client_ip: "1.2.3.4".into(),
        };
        submit_pin(&mut s, grant, request, "1234".into());
        assert!(!s.domain.pairing.is_submitting());
    }
}
