//! The real providers: Incus for containers and VMs, Wings for game servers.
//!
//! Both need the node itself: Incus answers on its unix socket, and Wings needs
//! a shim standing in for the panel. This module is the one place that knows
//! those concrete types; `main` only asks for a registry.

use std::sync::Arc;

use agent_core::ProviderRegistry;
use agent_core::provider::ExternalId;
use agent_core::reconcile::ConfigReconciler;
use agent_core::status::StatusProvider;
use agent_http::GamePortOwnership;
use anyhow::Context;
use futures::{SinkExt, StreamExt};
use leaf_config::AgentConfig;
use leaf_kernel::error::DomainError;
use provider_wings::{WingsError, WingsSink, WingsSocket, WingsStream, WingsTransport};
use tokio_tungstenite::tungstenite::Message;

/// The real providers an agent serves, with the status and configuration
/// adapters the action server needs.
pub struct RealProviders {
    /// The registry the action server dispatches through.
    pub registry: ProviderRegistry,
    /// The providers that report status snapshots.
    pub status_providers: Vec<Arc<dyn StatusProvider>>,
    /// The Incus configuration reconciler.
    pub reconciler: Option<Arc<dyn ConfigReconciler>>,
    /// The game-container port ownership adapter.
    pub game_ports: Option<Arc<dyn GamePortOwnership>>,
}

/// Adapts the Wings provider's firewall recreation to the action server port.
struct WingsPortOwnership {
    provider: Arc<provider_wings::WingsProvider>,
}

#[async_trait::async_trait]
impl GamePortOwnership for WingsPortOwnership {
    async fn needs_recreate(&self, provider_id: &str) -> Result<bool, DomainError> {
        self.provider
            .needs_firewall_recreate(&ExternalId::new(provider_id))
            .await
    }

    async fn recreate(&self, provider_id: &str) -> Result<(), DomainError> {
        self.provider
            .recreate_for_firewall(&ExternalId::new(provider_id))
            .await
    }
}

/// The credentials Wings uses to reach the shim, from the dev node config.
///
/// A node's own configuration names its token; the dev default matches
/// `/etc/pelican/config.yml` written by `docker/node-init.sh`.
fn credentials(config: &AgentConfig) -> wings_shim::Credentials {
    wings_shim::Credentials::new(config.wings_token_id.clone(), config.wings_token.clone())
}

/// Build the real providers the agent serves.
///
/// # Errors
///
/// Returns an error when a provider cannot be built: the Incus socket is not
/// reachable, or the shim cannot bind.
pub fn registry(config: &AgentConfig) -> anyhow::Result<RealProviders> {
    let mut registry = ProviderRegistry::new();
    let mut status_providers: Vec<Arc<dyn StatusProvider>> = Vec::new();
    let reconciler: Option<Arc<dyn ConfigReconciler>>;

    #[cfg(unix)]
    {
        let transport = provider_incus::UnixSocketTransport::connect()
            .context("connecting to the incus socket")?;
        let api = Arc::new(provider_incus::IncusApi::new(Arc::new(transport)));
        // The address the panel dials for a VM's VNC websocket. Loopback only
        // works when the panel and node share a host, so a deployment names
        // the node's reachable address here.
        let vnc_host = std::env::var("INCUS_VNC_HOST").unwrap_or_else(|_| "127.0.0.1".to_owned());

        let incus = Arc::new(provider_incus::IncusProvider::new(api).with_vnc_host(vnc_host));
        registry
            .register_with_capabilities(Arc::clone(&incus))
            .context("registering the incus provider")?;
        status_providers.push(incus.clone());
        reconciler = Some(incus);
    }
    #[cfg(not(unix))]
    {
        reconciler = None;
    }

    // The shim answers Wings' remote calls, so Wings must be pointed at it
    // (`remote: http://<host>:<port>` in `/etc/pelican/config.yml`). It runs in
    // this process: the agent is the panel's stand-in on the node.
    let mut shim = wings_shim::Shim::new(credentials(config));
    if !config.panel_url.trim().is_empty() && !config.credential.trim().is_empty() {
        shim = shim.with_panel_sftp(Arc::new(wings_shim::HttpPanelSftp::new(
            &config.panel_url,
            config.credential.clone(),
        )));
    }
    spawn_activity_reporter(config, &shim);
    let transport: Arc<dyn WingsTransport> = Arc::new(HttpTransport::new(config));
    let wings = Arc::new(provider_wings::WingsProvider::new(
        provider_wings::WingsClient::new(transport),
        shim.clone(),
    ));
    registry
        .register_with_capabilities(Arc::clone(&wings))
        .context("registering the wings provider")?;
    let game_ports: Arc<dyn GamePortOwnership> = Arc::new(WingsPortOwnership {
        provider: Arc::clone(&wings),
    });
    status_providers.push(wings);

    // The shim's listener is spawned once, so a node with real providers serves
    // Wings' remote contract for as long as the agent runs.
    let bind = config.shim_bind.clone();
    tokio::spawn(async move {
        let listener = match tokio::net::TcpListener::bind(&bind).await {
            Ok(listener) => listener,
            Err(error) => {
                tracing::error!(%bind, %error, "the wings shim could not bind");
                return;
            }
        };

        tracing::info!(%bind, "the wings shim is listening");

        if let Err(error) = axum::serve(listener, shim.router()).await {
            tracing::error!(%error, "the wings shim stopped");
        }
    });

    Ok(RealProviders {
        registry,
        status_providers,
        reconciler,
        game_ports: Some(game_ports),
    })
}

/// Forward the shim's activity records to the panel when a credential is set.
fn spawn_activity_reporter(config: &AgentConfig, shim: &wings_shim::Shim) {
    if config.panel_url.trim().is_empty() || config.credential.trim().is_empty() {
        return;
    }
    let client = agent_core::ActivityClient::new(
        config.panel_url.clone(),
        config.node_id.clone(),
        config.credential.clone(),
    );
    let shim = shim.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(5));
        loop {
            tick.tick().await;
            let events = shim.take_activity();
            if events.is_empty() {
                continue;
            }
            let reports: Vec<agent_core::ActivityReport> = events
                .iter()
                .map(|event| agent_core::ActivityReport {
                    event: event.event.clone(),
                    server: event.server.clone(),
                    timestamp: None,
                    actor_id: None,
                    ip: event.ip.clone(),
                    description: None,
                    properties: event.properties.clone(),
                })
                .collect();
            if let Err(error) = client.report(&reports).await {
                tracing::warn!(%error, "reporting node activity failed");
                shim.requeue_activity(events);
            }
        }
    });
}

/// The transport the Wings provider uses: HTTP and WebSocket to the fork on
/// this host.
struct HttpTransport {
    base: String,
    client: reqwest::Client,
    token: String,
    origin: String,
}

impl HttpTransport {
    fn new(config: &AgentConfig) -> Self {
        Self {
            base: config.wings_url.trim_end_matches('/').to_owned(),
            client: reqwest::Client::new(),
            token: config.wings_token.clone(),
            // Wings only upgrades a console socket whose Origin matches the
            // panel location it was configured with, which is the shim here.
            origin: format!("http://{}", config.shim_bind),
        }
    }

    fn websocket_url(&self, uuid: &str) -> String {
        let base = self
            .base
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
            .request(method, format!("{}{path}", self.base))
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
            .with_header("Origin", self.origin.clone());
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
