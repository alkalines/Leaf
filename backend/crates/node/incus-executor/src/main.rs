//! Composition root for the Incus executor: reads its deployment configuration
//! from the environment and serves the authenticated Unix-socket executor over
//! the host Incus daemon's socket until TERM or INT.
//!
//! The process holds only the Incus unix socket: no host network, no Linux
//! capabilities, no Docker socket, and never the Incus state directory.

mod config;

use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use config::ServiceConfig;
use incus_executor::{ExecutorSettings, ExecutorToken, IncusExecutor, REQUIREMENTS, serve};
use provider_incus::{IncusApi, UnixSocketTransport};
use tokio::net::{UnixListener, UnixStream};

#[tokio::main]
async fn main() -> Result<()> {
    leaf_telemetry::init();
    let config = ServiceConfig::from_env().context("loading the Incus executor configuration")?;
    ensure_socket(config.incus_socket(), "Incus")?;
    std::fs::create_dir_all(config.state_dir()).with_context(|| {
        format!(
            "creating the Incus executor state directory {}",
            config.state_dir().display()
        )
    })?;
    let settings = ExecutorSettings::new(
        config.incus_socket().to_path_buf(),
        config.state_dir().to_path_buf(),
        config.data_roots().to_vec(),
    )
    .map_err(|error| anyhow::anyhow!("invalid Incus executor settings: {error}"))?;
    let listener = bind_socket(config.ipc_socket()).await?;
    let transport = UnixSocketTransport::connect_to(config.incus_socket())
        .map_err(|error| anyhow::anyhow!("cannot reach the Incus socket: {error}"))?;
    let api = IncusApi::new(Arc::new(transport));
    let executor = Arc::new(IncusExecutor::new(api, settings));
    let token = Arc::new(ExecutorToken::new(config.token().to_owned()));

    tracing::info!(
        socket = %config.ipc_socket().display(),
        incus_socket = %config.incus_socket().display(),
        state_dir = %config.state_dir().display(),
        data_roots = ?config.data_roots(),
        socket_only = REQUIREMENTS.access == incus_executor::Access::IncusSocketOnly,
        "Incus executor listening"
    );

    tokio::select! {
        () = serve(listener, executor, token) => {}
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
                "{daemon} socket {} is missing; run `just node-init` on the host to set up the host {daemon} daemon",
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
            "{daemon} socket {} is not a unix socket; run `just node-init` on the host",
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
