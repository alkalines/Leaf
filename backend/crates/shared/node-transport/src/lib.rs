//! TLS 1.3 hybrid post-quantum transport profile for panel↔node connections:
//! X25519MLKEM768 only, mutual certificates, no 0-RTT or resumption, and a
//! TLS exporter binding for the body envelope.

mod config;
mod connection;
mod error;
mod exporter;
mod material;
mod serve;

pub use config::{client_config, server_config};
pub use connection::{
    accept, connect, connect_channel, connect_channel_with_exporter, tls_incoming,
};
pub use error::TransportError;
pub use exporter::{ExporterBinding, PeerIdentity, client_exporter, server_exporter};
pub use material::TlsMaterial;
pub use serve::serve_routes;

/// TLS exporter label that binds the body envelope to a TLS connection.
pub const EXPORTER_LABEL: &[u8] = b"EXPORTER-leaf-node-envelope-v1";

/// The only key-exchange group the profile accepts.
pub const REQUIRED_GROUP: &str = "X25519MLKEM768";
