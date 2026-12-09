use crate::{ApiError, WolfApi, types};

pub type PairedClient = types::PairedClient;
pub type PairedClientsResponse = types::PairedClientsResponse;
pub type ClientSettings = types::ClientSettings;
pub type PartialClientSettings = types::PartialClientSettings;
pub type ControllerType = types::PartialClientSettingsControllersOverrideItem;
pub type UpdateClientSettingsResponse = types::GenericSuccessResponse;

/// Paired Moonlight clients and their per-device settings.
#[derive(Clone, Copy, Debug)]
pub struct Clients<'api> {
    api: &'api WolfApi,
}

impl<'api> Clients<'api> {
    pub(crate) fn new(api: &'api WolfApi) -> Self {
        Self { api }
    }

    pub async fn list(&self) -> Result<PairedClientsResponse, ApiError> {
        self.api.get_json("/api/v1/clients").await
    }

    pub async fn by_id(&self, client_id: &str) -> Result<Option<PairedClient>, ApiError> {
        Ok(self
            .list()
            .await?
            .clients
            .into_iter()
            .find(|client| client.client_id == client_id))
    }

    /// Update only the given fields of a client's settings. Wolf saves them to its config; a
    /// running session keeps the settings it started with.
    pub async fn update_settings(
        &self,
        client_id: &str,
        settings: PartialClientSettings,
    ) -> Result<UpdateClientSettingsResponse, ApiError> {
        self.api
            .post_json(
                "/api/v1/clients/settings",
                &types::UpdateClientSettingsRequest {
                    app_state_folder: None,
                    client_id: client_id.to_string(),
                    settings: Some(settings),
                },
            )
            .await
    }
}
