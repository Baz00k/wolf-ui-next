//! Generated Wolf API data bindings and a configured client for the local Wolf daemon.
//!
//! The Rust data model in [`types`] is generated from Wolf's vendored OpenAPI 3.1 schema.
//! The hand-written [`WolfApi`] facade is the stable API application code should use.

mod client;
mod config;
mod endpoints;
mod error;

pub mod types;

pub use endpoints::{apps, clients, docker, events, lobbies, pairing, profiles, sessions};

pub use client::WolfApi;
pub use config::{ApiTransport, ClientConfig};
pub use error::{ApiError, ClientBuildError};

pub fn client() -> Result<WolfApi, ClientBuildError> {
    client_with_config(ClientConfig::default())
}

pub fn client_with_config(config: ClientConfig) -> Result<WolfApi, ClientBuildError> {
    let transport = config.transport;
    match transport {
        ApiTransport::UnixSocket => tracing::debug!(
            "Wolf API client connecting via Unix socket: {} (base URL: {})",
            config.unix_socket_path.display(),
            config.base_url
        ),
        ApiTransport::Tcp => {
            tracing::debug!("Wolf API client connecting via TCP: {}", config.base_url)
        }
    }

    let http_client = reqwest_client(&config)?;
    let unix_socket_path =
        (transport == ApiTransport::UnixSocket).then(|| config.unix_socket_path.clone());
    Ok(WolfApi::with_transport(
        config.base_url,
        http_client,
        transport,
        unix_socket_path,
    ))
}

fn reqwest_client(config: &ClientConfig) -> Result<reqwest::Client, reqwest::Error> {
    let builder = reqwest::ClientBuilder::new()
        .connect_timeout(config.connect_timeout)
        .timeout(config.request_timeout)
        .read_timeout(config.read_timeout)
        .retry(retry_policy(config));

    match config.transport {
        ApiTransport::UnixSocket => builder
            .unix_socket(config.unix_socket_path.as_path())
            .build(),
        ApiTransport::Tcp => builder.build(),
    }
}

fn retry_policy(config: &ClientConfig) -> reqwest::retry::Builder {
    reqwest::retry::for_host(host_for_retry_scope(&config.base_url))
        .max_retries_per_request(config.max_retries)
        .classify_fn(|req_rep| match (req_rep.method(), req_rep.status()) {
            (&reqwest::Method::GET, Some(status)) if status.is_server_error() => {
                req_rep.retryable()
            }
            (&reqwest::Method::GET, None) => req_rep.retryable(),
            _ => req_rep.success(),
        })
}

fn host_for_retry_scope(base_url: &str) -> String {
    reqwest::Url::parse(base_url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_default()
}
