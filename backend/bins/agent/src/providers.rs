//! The real providers: Incus for containers and VMs, Wings for game servers.
//!
//! Both need the node itself: Incus answers on its unix socket, and Wings needs
//! a shim standing in for the panel. This module is the one place that knows
//! those concrete types; `main` only asks for a registry.

use std::sync::Arc;

use agent_core::ProviderRegistry;
use anyhow::Context;
use leaf_config::AgentConfig;

/// The credentials Wings uses to reach the shim, from the dev node config.
///
/// A node's own configuration names its token; the dev default matches
/// `/etc/pelican/config.yml` written by `scripts/setup-wsl.sh`.
fn credentials(config: &AgentConfig) -> wings_shim::Credentials {
    wings_shim::Credentials::new(config.wings_token_id.clone(), config.wings_token.clone())
}

/// Build the registry the real providers serve.
///
/// # Errors
///
/// Returns an error when a provider cannot be built: the Incus socket is not
/// reachable, or the shim cannot bind.
pub fn registry(config: &AgentConfig) -> anyhow::Result<ProviderRegistry> {
    let mut registry = ProviderRegistry::new();

    #[cfg(unix)]
    {
        let transport = provider_incus::UnixSocketTransport::connect()
            .context("connecting to the incus socket")?;
        let api = Arc::new(provider_incus::IncusApi::new(Arc::new(transport)));

        registry
            .register(Arc::new(provider_incus::IncusProvider::new(api)))
            .context("registering the incus provider")?;
    }

    // The shim answers Wings' remote calls, so Wings must be pointed at it
    // (`remote: http://<host>:<port>` in `/etc/pelican/config.yml`). It runs in
    // this process: the agent is the panel's stand-in on the node.
    let shim = wings_shim::Shim::new(credentials(config));
    registry
        .register(Arc::new(provider_wings::WingsProvider::new(
            provider_wings::WingsClient::new(Arc::new(HttpTransport::new(config))),
        )))
        .context("registering the wings provider")?;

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

    Ok(registry)
}

/// The transport the Wings provider uses: HTTP to the fork on this host.
struct HttpTransport {
    base: String,
    client: reqwest::Client,
    token_id: String,
    token: String,
}

impl HttpTransport {
    fn new(config: &AgentConfig) -> Self {
        Self {
            base: config.wings_url.trim_end_matches('/').to_owned(),
            client: reqwest::Client::new(),
            token_id: config.wings_token_id.clone(),
            token: config.wings_token.clone(),
        }
    }
}

#[async_trait::async_trait]
impl provider_wings::WingsTransport for HttpTransport {
    async fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<&str>,
    ) -> Result<String, provider_wings::WingsError> {
        let method = method
            .parse::<reqwest::Method>()
            .map_err(|error| provider_wings::WingsError::Transport(error.to_string()))?;
        let mut request = self
            .client
            .request(method, format!("{}{path}", self.base))
            .header(
                "authorization",
                format!("Bearer {}.{}", self.token_id, self.token),
            );

        if let Some(body) = body {
            request = request
                .header("content-type", "application/json")
                .body(body.to_owned());
        }

        let response = request
            .send()
            .await
            .map_err(|error| provider_wings::WingsError::Transport(error.to_string()))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|error| provider_wings::WingsError::Transport(error.to_string()))?;

        if status.is_success() {
            Ok(text)
        } else {
            Err(provider_wings::WingsError::Refused {
                status: status.as_u16(),
                detail: text,
            })
        }
    }
}
