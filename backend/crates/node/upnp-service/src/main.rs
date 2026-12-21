//! Composition root for the `UPnP` service: reads its deployment configuration
//! from the environment, starts the responder over the firewall executor's
//! authenticated Unix socket, and stops it on TERM or INT.
//!
//! The service runs as a separate unprivileged process with no Linux
//! capabilities and no direct nft, Docker, or Incus access. A bind failure is
//! reported with its address and reason and leaves the process idle instead of
//! failing the rest of the node runtime; other operations keep working while
//! `UPnP` mappings are unavailable.

mod service_config;

use anyhow::{Context, Result};
use firewall_executor::ExecutorToken;
use service_config::ServiceConfig;
use upnp_service::{ServiceStatus, UpnpService, UpnpServiceConfig};

#[tokio::main]
async fn main() -> Result<()> {
    leaf_telemetry::init();
    let config = ServiceConfig::from_env().context("loading the UPnP service configuration")?;
    if !config.enabled() {
        tracing::info!("UPnP responder is disabled; waiting for termination");
        shutdown_signal().await;
        return Ok(());
    }
    let token = config
        .token()
        .context("the UPnP service is enabled but its firewall executor token is missing")?;
    let service_config = UpnpServiceConfig::new(
        config.ssdp_bind(),
        config.http_bind(),
        config.location_host(),
        config.max_ttl_seconds(),
        config.firewall_socket().to_path_buf(),
        ExecutorToken::new(token.to_owned()),
        config.allowed_interfaces().to_vec(),
    )
    .map_err(|error| anyhow::anyhow!("invalid UPnP service configuration: {error}"))?;
    let service = UpnpService::with_firewall_executor(service_config);
    match service.start().await {
        ServiceStatus::Running {
            ssdp_addr,
            http_addr,
        } => {
            tracing::info!(
                %ssdp_addr,
                %http_addr,
                firewall_socket = %config.firewall_socket().display(),
                "UPnP responder listening"
            );
            shutdown_signal().await;
        }
        ServiceStatus::Failed { reason } => {
            tracing::error!(
                %reason,
                "UPnP responder unavailable; port mappings are unavailable while other node operations keep working"
            );
            shutdown_signal().await;
        }
        ServiceStatus::Stopped => {
            tracing::error!("UPnP responder did not start");
            shutdown_signal().await;
        }
    }
    service.stop().await;
    Ok(())
}

/// Resolve when the process receives INT or TERM so the service stops cleanly.
async fn shutdown_signal() {
    let Ok(mut terminate) =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    else {
        let _ = tokio::signal::ctrl_c().await;
        return;
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = terminate.recv() => {}
    }
}
