//! The real providers: Incus for containers and VMs, Wings for game servers.
//!
//! Both need the node itself: Incus answers on its unix socket, and Wings needs
//! a shim standing in for the panel. This module is the one place that knows
//! those concrete types; `main` only asks for a registry.

use std::path::PathBuf;
use std::sync::Arc;

use agent_core::{ProviderRegistry, ShimEventSink};
use anyhow::Context;
use futures::{SinkExt, StreamExt};
use leaf_config::AgentConfig;
use node_config::ConfigHandle;
use provider_wings::{WingsError, WingsSink, WingsSocket, WingsStream, WingsTransport};
use tokio_tungstenite::tungstenite::Message;

/// The node-local credential file Wings reads and the shim accepts.
fn credential_path(config: &AgentConfig, config_handle: &ConfigHandle) -> PathBuf {
    if let Ok(path) = std::env::var("LEAF_WINGS_CREDENTIAL_FILE")
        && !path.trim().is_empty()
    {
        return PathBuf::from(path);
    }
    if !config.wings_credential_file.trim().is_empty() {
        return PathBuf::from(&config.wings_credential_file);
    }
    config_handle
        .current()
        .bootstrap()
        .state_dir()
        .join("wings-credential")
}

/// Load or generate the node-local credential, refusing panel credentials.
fn node_local_credential(
    config: &AgentConfig,
    config_handle: &ConfigHandle,
) -> anyhow::Result<(wings_shim::NodeLocalCredential, PathBuf)> {
    let path = credential_path(config, config_handle);
    let credential =
        wings_shim::NodeLocalCredential::load_or_generate(&path).with_context(|| {
            format!(
                "loading the node-local Wings credential from {}",
                path.display()
            )
        })?;
    credential
        .reject_panel_values(&[config.credential.as_str()])
        .context("the node-local Wings credential must differ from the panel node credential")?;
    Ok((credential, path))
}

/// Build the registry the real providers serve.
///
/// # Errors
///
/// Returns an error when a provider cannot be registered.
pub fn registry(
    config: &AgentConfig,
    config_handle: &ConfigHandle,
    events: Arc<dyn ShimEventSink>,
) -> anyhow::Result<ProviderRegistry> {
    let mut registry = ProviderRegistry::new();

    #[cfg(unix)]
    {
        let transport = provider_incus::ConfigSocketTransport::new(config_handle.clone());
        let api = Arc::new(provider_incus::IncusApi::new(Arc::new(transport)));
        // The address the panel dials for a VM's VNC websocket. Loopback only
        // works when the panel and node share a host, so a deployment names
        // the node's reachable address here. Node configuration has no VNC
        // host field, so this stays a construction setting.
        let vnc_host = std::env::var("INCUS_VNC_HOST").unwrap_or_else(|_| "127.0.0.1".to_owned());

        let provider = provider_incus::IncusProvider::new(api)
            .with_vnc_host(vnc_host)
            .with_config(config_handle.clone());
        let declaration = provider.declaration();
        registry
            .register_declared(Arc::new(provider), declaration)
            .context("registering the incus provider")?;
    }

    // The shim answers Wings' remote calls, so Wings must be pointed at it
    // (`remote: http://<host>:<port>` in `/etc/pelican/config.yml`). It runs in
    // this process: the agent is the panel's stand-in on the node.
    let (credential, credential_file) = node_local_credential(config, config_handle)?;
    let token = credential.expose_secret().to_owned();
    let shim_credentials = wings_shim::Credentials::node_local(config.node_id.clone(), credential)
        .context("configuring the wings shim credential")?;
    let shim = wings_shim::Shim::new(shim_credentials).with_event_sink(events);
    tracing::info!(
        credential_file = %credential_file.display(),
        "loaded the node-local wings credential"
    );
    let transport: Arc<dyn WingsTransport> =
        Arc::new(HttpTransport::new(config_handle.clone(), token));
    let provider = provider_wings::WingsProvider::new(
        provider_wings::WingsClient::new(transport),
        shim.clone(),
    )
    .with_config(config_handle.clone());
    let declaration = provider.declaration();
    registry
        .register_declared(Arc::new(provider), declaration)
        .context("registering the wings provider")?;

    // The shim's listener is spawned once, so a node with real providers serves
    // Wings' remote contract for as long as the agent runs.
    let bind = config_handle
        .current()
        .bootstrap()
        .providers()
        .shim_bind()
        .to_owned();
    tokio::spawn(async move {
        tracing::info!(%bind, "starting the wings shim");

        if let Err(error) = wings_shim::serve(shim, &bind).await {
            tracing::error!(%bind, %error, "the wings shim stopped");
        }
    });

    Ok(registry)
}

/// The transport the Wings provider uses: HTTP and WebSocket to the fork on
/// this host.
struct HttpTransport {
    config: ConfigHandle,
    client: reqwest::Client,
    token: String,
}

impl HttpTransport {
    fn new(config_handle: ConfigHandle, token: impl Into<String>) -> Self {
        Self {
            config: config_handle,
            client: reqwest::Client::new(),
            token: token.into(),
        }
    }

    fn base_url(&self) -> String {
        self.config
            .current()
            .bootstrap()
            .providers()
            .wings_url()
            .trim_end_matches('/')
            .to_owned()
    }

    // Wings only upgrades a console socket whose Origin matches the panel
    // location it was configured with, which is the shim here.
    fn origin(&self) -> String {
        format!(
            "http://{}",
            self.config.current().bootstrap().providers().shim_bind()
        )
    }

    fn websocket_url(&self, uuid: &str) -> String {
        let base = self
            .base_url()
            .replace("http://", "ws://")
            .replace("https://", "wss://");
        format!("{base}/api/servers/{uuid}/ws")
    }
}

#[async_trait::async_trait]
impl WingsTransport for HttpTransport {
    async fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<&str>,
    ) -> Result<String, WingsError> {
        let method = method
            .parse::<reqwest::Method>()
            .map_err(|error| WingsError::Transport(error.to_string()))?;
        let mut request = self
            .client
            .request(method, format!("{}{path}", self.base_url()))
            .header("authorization", format!("Bearer {}", self.token));

        if let Some(body) = body {
            request = request
                .header("content-type", "application/json")
                .body(body.to_owned());
        }

        let response = request
            .send()
            .await
            .map_err(|error| WingsError::Transport(error.to_string()))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|error| WingsError::Transport(error.to_string()))?;

        if status.is_success() {
            Ok(text)
        } else {
            Err(WingsError::Refused {
                status: status.as_u16(),
                detail: text,
            })
        }
    }

    fn token(&self) -> String {
        self.token.clone()
    }

    async fn connect_websocket(&self, uuid: &str) -> Result<Box<dyn WingsSocket>, WingsError> {
        let uri = self
            .websocket_url(uuid)
            .parse::<tokio_tungstenite::tungstenite::http::Uri>()
            .map_err(|error| WingsError::Transport(error.to_string()))?;
        let request = tokio_tungstenite::tungstenite::ClientRequestBuilder::new(uri)
            .with_header("Origin", self.origin());
        let (stream, _response) = tokio_tungstenite::connect_async(request)
            .await
            .map_err(|error| WingsError::Transport(error.to_string()))?;
        Ok(Box::new(WsSocket { stream }))
    }
}

type WsStream =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// A live console websocket to the fork.
struct WsSocket {
    stream: WsStream,
}

#[async_trait::async_trait]
impl WingsSocket for WsSocket {
    async fn send(&mut self, text: String) -> Result<(), WingsError> {
        self.stream
            .send(Message::text(text))
            .await
            .map_err(|error| WingsError::Transport(error.to_string()))
    }

    async fn recv(&mut self) -> Result<Option<String>, WingsError> {
        loop {
            match self.stream.next().await {
                Some(Ok(Message::Text(text))) => return Ok(Some(text.to_string())),
                Some(Ok(Message::Binary(bytes))) => {
                    return Ok(Some(String::from_utf8_lossy(&bytes).into_owned()));
                }
                Some(Ok(Message::Close(_))) | None => return Ok(None),
                Some(Ok(_)) => {}
                Some(Err(error)) => return Err(WingsError::Transport(error.to_string())),
            }
        }
    }

    fn split(self: Box<Self>) -> (Box<dyn WingsSink>, Box<dyn WingsStream>) {
        let (sink, stream) = self.stream.split();
        (Box::new(WsSink { sink }), Box::new(WsRead { stream }))
    }
}

struct WsSink {
    sink: futures::stream::SplitSink<WsStream, Message>,
}

#[async_trait::async_trait]
impl WingsSink for WsSink {
    async fn send(&mut self, text: String) -> Result<(), WingsError> {
        self.sink
            .send(Message::text(text))
            .await
            .map_err(|error| WingsError::Transport(error.to_string()))
    }
}

struct WsRead {
    stream: futures::stream::SplitStream<WsStream>,
}

#[async_trait::async_trait]
impl WingsStream for WsRead {
    async fn recv(&mut self) -> Result<Option<String>, WingsError> {
        loop {
            match self.stream.next().await {
                Some(Ok(Message::Text(text))) => return Ok(Some(text.to_string())),
                Some(Ok(Message::Binary(bytes))) => {
                    return Ok(Some(String::from_utf8_lossy(&bytes).into_owned()));
                }
                Some(Ok(Message::Close(_))) | None => return Ok(None),
                Some(Ok(_)) => {}
                Some(Err(error)) => return Err(WingsError::Transport(error.to_string())),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use node_config::{
        BootstrapConfig, ConfigHandle, ConfigSnapshot, DesiredConfig, FeaturesConfig,
        FirewallConfig, FirewallToggles, ProviderEndpoints, UpnpConfig,
    };

    fn snapshot(revision: u64, wings_url: &str, shim_bind: &str) -> ConfigSnapshot {
        let bootstrap = BootstrapConfig::new(
            "node-1",
            "0.0.0.0:7171",
            "/etc/leaf/pki",
            "/var/lib/leaf",
            "http://127.0.0.1:8080",
            "/etc/leaf/node-credential",
            ProviderEndpoints::new(
                "/var/lib/incus/unix.socket",
                wings_url,
                shim_bind,
                "/var/lib/leaf/firewall-state.json",
            )
            .expect("valid endpoints"),
        )
        .expect("valid bootstrap");
        let desired = DesiredConfig::new(
            revision,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            FirewallConfig::new("eth0", false, FirewallToggles::new(false, false))
                .expect("valid firewall"),
            FeaturesConfig::new(UpnpConfig::new(false, 0).expect("valid upnp")),
        )
        .expect("valid desired");
        ConfigSnapshot::from_bootstrap(bootstrap).with_desired(desired)
    }

    #[test]
    fn wings_endpoint_and_origin_follow_the_config_handle() {
        let handle = ConfigHandle::new(snapshot(1, "http://127.0.0.1:8082", "127.0.0.1:8081"));
        let transport =
            HttpTransport::new(handle.clone(), "node-local-credential-0123456789abcdef");

        assert_eq!(transport.base_url(), "http://127.0.0.1:8082");
        assert_eq!(
            transport.websocket_url("srv-1"),
            "ws://127.0.0.1:8082/api/servers/srv-1/ws"
        );
        assert_eq!(transport.origin(), "http://127.0.0.1:8081");

        assert!(handle.replace(snapshot(2, "http://127.0.0.1:9082/", "127.0.0.1:9081",)));

        assert_eq!(transport.base_url(), "http://127.0.0.1:9082");
        assert_eq!(
            transport.websocket_url("srv-1"),
            "ws://127.0.0.1:9082/api/servers/srv-1/ws"
        );
        assert_eq!(transport.origin(), "http://127.0.0.1:9081");
    }

    #[test]
    fn the_http_transport_uses_the_node_local_credential() {
        let handle = ConfigHandle::new(snapshot(1, "http://127.0.0.1:8082", "127.0.0.1:8081"));
        let token = "node-local-credential-0123456789abcdef";
        let transport = HttpTransport::new(handle, token);

        assert_eq!(transport.token(), token);
    }
}
