//! Composition root for the firewall executor: reads its deployment
//! configuration from the environment and serves the authenticated Unix-socket
//! executor until TERM or INT.
//!
//! The process holds the host network namespace and `CAP_NET_ADMIN` only. It
//! never opens a TCP listener and never receives a daemon socket.

mod config;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use config::ServiceConfig;
use firewall_executor::{ExecutorToken, FirewallExecutor, REQUIREMENTS, serve};
use nft_firewall::{NftFirewallManager, SystemCommandRunner};
use tokio::net::{UnixListener, UnixStream};

#[tokio::main]
async fn main() -> Result<()> {
    leaf_telemetry::init();
    let config =
        ServiceConfig::from_env().context("loading the firewall executor configuration")?;
    if let Some(parent) = config.state_path().parent() {
        std::fs::create_dir_all(parent).with_context(|| {
            format!("creating the firewall state directory {}", parent.display())
        })?;
    }
    let listener = bind_socket(config.socket_path()).await?;
    let token = Arc::new(ExecutorToken::new(config.token().to_owned()));
    let manager = Arc::new(
        NftFirewallManager::system(Arc::new(SystemCommandRunner))
            .with_uplink(config.uplink())
            .with_state_path(config.state_path()),
    );
    let executor = Arc::new(FirewallExecutor::system(manager));

    tracing::info!(
        socket = %config.socket_path().display(),
        uplink = config.uplink(),
        state_path = %config.state_path().display(),
        host_network = REQUIREMENTS.network == firewall_executor::NetworkMode::Host,
        net_admin = REQUIREMENTS.capabilities.len() == 1,
        "firewall executor listening"
    );

    tokio::select! {
        () = serve(listener, executor, token) => {}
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
