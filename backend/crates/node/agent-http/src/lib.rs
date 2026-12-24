//! HTTP action server for the node agent: the mTLS control endpoint and the
//! browser-facing data port, backed by the provider registry.

pub mod actions;
pub mod configure;
pub mod convert;
pub mod data_port;
pub mod e2ee;
pub mod error;
pub mod operations;
pub mod placement;
pub mod server;
pub mod status;
pub mod system;
pub mod tls;
pub mod wings;

use tls::TlsListener;
use tokio::net::TcpListener;

pub use data_port::{RunningDataPort, start_data_port, supervise_data_port};
pub use e2ee::NodeE2ee;
pub use server::ActionServer;
pub use system::{NodeIdentity, NodeStatsSource, NodeSystemSource};
pub use tls::{ControlTls, TlsError};
pub use wings::{GamePortOwnership, WingsCredentials};

/// Serve the control router over mTLS until the listener stops.
///
/// # Errors
///
/// Returns [`TlsError`] when the TLS configuration is invalid or the listener
/// fails.
pub async fn serve_control(
    listener: TcpListener,
    router: axum::Router,
    tls: ControlTls,
) -> Result<(), TlsError> {
    serve_control_with_shutdown(listener, router, tls, std::future::pending()).await
}

/// Serve the control router over mTLS until `shutdown` resolves.
///
/// # Errors
///
/// Returns [`TlsError`] when the TLS configuration is invalid or the listener
/// fails.
pub async fn serve_control_with_shutdown<F>(
    listener: TcpListener,
    router: axum::Router,
    tls: ControlTls,
    shutdown: F,
) -> Result<(), TlsError>
where
    F: Future<Output = ()> + Send + 'static,
{
    let config = tls.server_config()?;
    let listener = TlsListener::new(listener, config);
    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown)
        .await
        .map_err(|source| TlsError::Io {
            path: std::path::PathBuf::from("control listener"),
            source,
        })
}
