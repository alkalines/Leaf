//! Composition root for the Docker policy broker: reads its deployment
//! configuration from the environment and serves the authenticated Unix-socket
//! broker over the host Docker socket until TERM or INT.
//!
//! The process is the only holder of the Docker unix socket. It validates every
//! request body and path against its policy before forwarding anything to the
//! daemon and never opens a TCP listener.

mod config;

use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use config::ServiceConfig;
use docker_policy_broker::{
    BrokerPolicy, BrokerToken, DockerPolicyBroker, REQUIREMENTS, UnixDockerTransport, serve,
};
use tokio::net::{UnixListener, UnixStream};

#[tokio::main]
async fn main() -> Result<()> {
    leaf_telemetry::init();
    let config =
        ServiceConfig::from_env().context("loading the Docker policy broker configuration")?;
    ensure_socket(config.docker_socket(), "Docker")?;
    let policy = BrokerPolicy::new(
        config.allowed_roots().to_vec(),
        config.allowed_images().to_vec(),
        config.allowed_networks().to_vec(),
        config.allowed_devices().to_vec(),
        config.allowed_capabilities().to_vec(),
    )
    .map_err(|error| anyhow::anyhow!("invalid Docker policy: {error}"))?;
    let transport = UnixDockerTransport::new(config.docker_socket())
        .map_err(|error| anyhow::anyhow!("invalid Docker socket path: {error}"))?;
    let broker = Arc::new(DockerPolicyBroker::new(policy, Arc::new(transport)));
    let token = Arc::new(BrokerToken::new(config.token().to_owned()));
    let listener = bind_socket(config.socket_path()).await?;

    tracing::info!(
        socket = %config.socket_path().display(),
        docker_socket = %config.docker_socket().display(),
        allowed_roots = ?config.allowed_roots(),
        allowed_images = ?config.allowed_images(),
        allowed_networks = ?config.allowed_networks(),
        docker_socket_only = REQUIREMENTS.access == docker_policy_broker::Access::DockerSocketOnly,
        "Docker policy broker listening"
    );

    tokio::select! {
        () = serve(listener, broker, token) => {}
        () = shutdown_signal() => {}
    }

    Ok(())
}

/// Require a host daemon socket to exist and be a unix socket.
fn ensure_socket(path: &Path, daemon: &str) -> Result<()> {
    let metadata = match std::fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            bail!(
                "{daemon} socket {} is missing; start the host {daemon} daemon",
                path.display()
            );
        }
        Err(error) => {
            return Err(error)
                .with_context(|| format!("reading the {daemon} socket {}", path.display()));
        }
    };
    if !metadata.file_type().is_socket() {
        bail!(
            "{daemon} socket {} is not a unix socket; start the host {daemon} daemon",
            path.display()
        );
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
