use crate::{ApiError, WolfApi};

#[derive(Clone, Copy, Debug)]
pub struct Utils<'api> {
    api: &'api WolfApi,
}

impl<'api> Utils<'api> {
    pub(crate) fn new(api: &'api WolfApi) -> Self {
        Self { api }
    }

    /// Fetch an app or profile icon by the path (or URL) Wolf has configured for it.
    ///
    /// The query is sent raw, on purpose. Wolf's `endpoint_GetIcon` splits the query string on
    /// `=` and uses the right-hand side as is, with no percent-decoding, so encoding the path
    /// would break every path with an encoded character (`/` included). `&` reaches Wolf as is;
    /// a `#`, a second `=`, or a character the URL parser must escape cannot be expressed until
    /// Wolf decodes its query.
    pub async fn icon(&self, icon_path: &str) -> Result<Vec<u8>, ApiError> {
        self.api
            .get_bytes_with_raw_query("/api/v1/utils/get-icon", &format!("icon_path={icon_path}"))
            .await
    }
}
