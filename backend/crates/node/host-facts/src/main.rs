//! Composition root for the host facts service: reads its deployment
//! configuration from the environment and serves read-only host facts over
//! the authenticated Unix socket until TERM or INT.
//!
//! The process runs as a read-only user with no Linux capabilities and no TCP
//! listener; each request reads the host fresh instead of serving a cached
//! reading.

mod config;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use config::ServiceConfig;
use host_facts::{HostFactsService, HostFactsToken, REQUIREMENTS, SystemHostFacts, serve};
use tokio::net::{UnixListener, UnixStream};

#[tokio::main]
async fn main() -> Result<()> {
    leaf_telemetry::init();
    let config = ServiceConfig::from_env().context("loading the host facts configuration")?;
    let source = SystemHostFacts::new()
        .map_err(|error| anyhow::anyhow!("cannot read host facts: {error}"))?;
    let service = Arc::new(HostFactsService::new(Arc::new(source)));
    let token = Arc::new(HostFactsToken::new(config.token().to_owned()));
    let listener = bind_socket(config.socket_path()).await?;

    tracing::info!(
        socket = %config.socket_path().display(),
        host_namespace = REQUIREMENTS.network == host_facts::NetworkMode::HostNamespace,
        "host facts service listening"
    );

    tokio::select! {
        () = serve(listener, service, token) => {}
        () = shutdown_signal() => {}
    }

    Ok(())
}

/// Bind the private IPC socket, replacing a stale socket file.
///
/// The socket is world-accessible inside the private IPC volume because the
/// node services run as different UIDs; every connection still authenticates
/// with the node-local token before any request is read.
async fn bind_socket(path: &Path) -> Result<UnixListener> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating the IPC directory {}", parent.display()))?;
    }
    if UnixStream::connect(path).await.is_ok() {
        bail!(
            "socket {} is already served by another process",
            path.display()
        );
    }
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(error)
                .with_context(|| format!("removing the stale socket {}", path.display()));
        }
    }
    let listener =
        UnixListener::bind(path).with_context(|| format!("binding {}", path.display()))?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o666))
        .with_context(|| format!("setting permissions on {}", path.display()))?;
    Ok(listener)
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
