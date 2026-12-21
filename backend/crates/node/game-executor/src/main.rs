//! Composition root for the game executor: reads its deployment configuration
//! from the environment, starts Wings with a node-local credential and
//! restricted workload roots, and stops it on TERM or INT.
//!
//! The process runs unprivileged on the private game network with no host
//! network, no added capabilities, and Docker access only through the Docker
//! policy broker's Unix socket. A missing Wings configuration or binary is
//! reported with the reason and leaves the process idle instead of failing the
//! rest of the node runtime; other operations keep working.

mod service_config;

use std::sync::Arc;

use anyhow::{Context, Result};
use game_executor::{GameExecutor, GameExecutorConfig, TokioProcessRunner};
use service_config::ServiceConfig;

#[tokio::main]
async fn main() -> Result<()> {
    leaf_telemetry::init();
    let config = ServiceConfig::from_env().context("loading the game executor configuration")?;
    let validated = GameExecutorConfig::new(config.settings()?)
        .map_err(|error| anyhow::anyhow!("invalid game executor configuration: {error}"))?;
    if let Some(parent) = validated.credential_file().parent() {
        std::fs::create_dir_all(parent).with_context(|| {
            format!(
                "creating the game executor credential directory {}",
                parent.display()
            )
        })?;
    }
    let executor = GameExecutor::new(validated, Arc::new(TokioProcessRunner::new()));

    tracing::info!(
        wings_binary = %config.wings_binary().display(),
        wings_config = %config.wings_config().display(),
        broker_socket = %config.broker_socket().display(),
        ipc_socket = ?config.ipc_socket(),
        "game executor starting Wings"
    );
    let started = if config.wings_config().is_file() {
        match executor.start().await {
            Ok(()) => {
                tracing::info!("Wings started by the game executor");
                true
            }
            Err(error) => {
                tracing::error!(
                    %error,
                    "game executor cannot start Wings; game servers are unavailable while other node operations keep working"
                );
                false
            }
        }
    } else {
        tracing::error!(
            wings_config = %config.wings_config().display(),
            "Wings configuration is missing; game servers are unavailable while other node operations keep working"
        );
        false
    };

    shutdown_signal().await;

    if started {
        executor
            .stop()
            .await
            .map_err(|error| anyhow::anyhow!("cannot stop Wings: {error}"))?;
    }
    Ok(())
}

/// Resolve when the process receives INT or TERM so Wings stops cleanly.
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
