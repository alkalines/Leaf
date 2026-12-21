use std::path::PathBuf;

use thiserror::Error;

/// What can go wrong while loading TLS material, building the transport
/// profile, or running a handshake.
#[derive(Debug, Error)]
pub enum TransportError {
    /// A certificate, key, or CA file could not be read.
    #[error("reading {path}: {source}")]
    Read {
        /// The file involved.
        path: PathBuf,
        /// The underlying error.
        #[source]
        source: std::io::Error,
    },

    /// A PEM document did not contain the expected item.
    #[error("parsing the {part}: {reason}")]
    Material {
        /// The document involved, such as the CA bundle.
        part: &'static str,
        /// Why it failed.
        reason: String,
    },

    /// rustls refused a configuration or reported a TLS failure.
    #[error("TLS error: {0}")]
    Tls(#[from] rustls::Error),

    /// The client certificate verifier could not be built.
    #[error("building the client certificate verifier: {0}")]
    ClientVerifier(#[from] rustls::server::VerifierBuilderError),

    /// The socket or TLS handshake failed.
    #[error("network error: {0}")]
    Network(#[from] std::io::Error),

    /// The TLS handshake did not finish within the allowed time.
    #[error("the TLS handshake timed out")]
    HandshakeTimeout,

    /// The exporter was requested before the handshake completed.
    #[error("the TLS handshake has not completed")]
    HandshakeIncomplete,

    /// The peer negotiated a key-exchange group outside the profile.
    #[error("negotiated key exchange group {negotiated} is not the required hybrid group")]
    UnexpectedGroup {
        /// The group the handshake selected.
        negotiated: String,
    },

    /// The peer presented no certificate to identify itself.
    #[error("the peer presented no certificate")]
    MissingPeerCertificate,

    /// The peer certificate could not be parsed or carries no identity.
    #[error("reading the peer certificate: {reason}")]
    PeerIdentity {
        /// Why the identity could not be read.
        reason: String,
    },

    /// The server name given to the client is not a DNS name or IP address.
    #[error("invalid server name {name:?}")]
    ServerName {
        /// The rejected name.
        name: String,
    },

    /// The gRPC channel could not be established.
    #[error("connecting the gRPC channel: {0}")]
    Channel(#[from] tonic::transport::Error),

    /// A connection completed without capturing a TLS exporter binding.
    #[error("the TLS connection produced no exporter binding")]
    ExporterMissing,
}
