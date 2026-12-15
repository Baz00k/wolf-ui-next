use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

const DEFAULT_BASE_URL: &str = "http://wolf.local";
const DEFAULT_UNIX_SOCKET_PATH: &str = "/var/run/wolf/wolf.sock";
const WOLF_API_BASE_URL_ENV: &str = "WOLF_API_BASE_URL";
const WOLF_SOCKET_PATH_ENV: &str = "WOLF_SOCKET_PATH";
const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const DEFAULT_READ_TIMEOUT: Duration = Duration::from_hours(12);
const DEFAULT_MAX_RETRIES: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApiTransport {
    UnixSocket,
    Tcp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientConfig {
    pub(crate) base_url: String,
    pub(crate) unix_socket_path: PathBuf,
    pub(crate) transport: ApiTransport,
    pub(crate) connect_timeout: Duration,
    pub(crate) request_timeout: Duration,
    pub(crate) read_timeout: Duration,
    pub(crate) max_retries: u32,
}

impl Default for ClientConfig {
    fn default() -> Self {
        let base_url_env = std::env::var(WOLF_API_BASE_URL_ENV).ok();

        Self {
            transport: transport_from_base_url_env(base_url_env.as_deref()),
            base_url: base_url_from_env(base_url_env.as_deref()),
            unix_socket_path: socket_path_from_env(std::env::var_os(WOLF_SOCKET_PATH_ENV)),
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            read_timeout: DEFAULT_READ_TIMEOUT,
            max_retries: DEFAULT_MAX_RETRIES,
        }
    }
}

impl ClientConfig {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    #[must_use]
    pub fn transport(mut self, transport: ApiTransport) -> Self {
        self.transport = transport;
        self
    }

    #[must_use]
    pub fn request_timeout(mut self, timeout: Duration) -> Self {
        self.request_timeout = timeout;
        self
    }
}

fn socket_path_from_env(value: Option<OsString>) -> PathBuf {
    value.map_or_else(|| PathBuf::from(DEFAULT_UNIX_SOCKET_PATH), PathBuf::from)
}

fn base_url_from_env(value: Option<&str>) -> String {
    value
        .filter(|base_url| !base_url.is_empty())
        .map_or_else(|| DEFAULT_BASE_URL.to_owned(), ToOwned::to_owned)
}

fn transport_from_base_url_env(value: Option<&str>) -> ApiTransport {
    if value.is_some_and(|base_url| !base_url.is_empty()) {
        ApiTransport::Tcp
    } else {
        ApiTransport::UnixSocket
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_url_env_selects_tcp_otherwise_socket_default() {
        assert_eq!(
            base_url_from_env(Some("http://localhost:8080")),
            "http://localhost:8080"
        );
        assert_eq!(base_url_from_env(None), DEFAULT_BASE_URL);
        assert_eq!(base_url_from_env(Some("")), DEFAULT_BASE_URL);

        assert_eq!(
            transport_from_base_url_env(Some("http://localhost:8080")),
            ApiTransport::Tcp
        );
        assert_eq!(transport_from_base_url_env(None), ApiTransport::UnixSocket);
        assert_eq!(
            transport_from_base_url_env(Some("")),
            ApiTransport::UnixSocket
        );
    }
}
