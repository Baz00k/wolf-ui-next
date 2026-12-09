use crate::{ApiError, WolfApi, types};

pub type PendingPairRequest = types::PendingPairClient;
pub type PendingPairRequestsResponse = types::PendingPairRequestsResponse;
pub type PairResponse = types::GenericSuccessResponse;

/// Moonlight clients waiting to be paired, and approving one with the PIN it shows.
#[derive(Clone, Copy, Debug)]
pub struct Pairing<'api> {
    api: &'api WolfApi,
}

impl<'api> Pairing<'api> {
    pub(crate) fn new(api: &'api WolfApi) -> Self {
        Self { api }
    }

    /// Clients that asked to pair and are waiting for a PIN.
    pub async fn pending(&self) -> Result<PendingPairRequestsResponse, ApiError> {
        self.api.get_json("/api/v1/pair/pending").await
    }

    /// Hand `pin` to the pairing request behind `pair_secret`.
    ///
    /// Success means Wolf passed the PIN on and dropped the request from the pending list, not
    /// that the PIN was right: Moonlight and Wolf check it in the pairing handshake that follows.
    /// An unknown or already used secret is an HTTP 500 ("Invalid pair secret").
    pub async fn pair(&self, pair_secret: &str, pin: &str) -> Result<PairResponse, ApiError> {
        self.api
            .post_json(
                "/api/v1/pair/client",
                &types::PairRequest {
                    pair_secret: pair_secret.to_string(),
                    pin: pin.to_string(),
                },
            )
            .await
    }
}
