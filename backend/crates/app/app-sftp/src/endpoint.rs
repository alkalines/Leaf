//! The node's SFTP endpoint that a client connects to directly.

use leaf_kernel::error::DomainError;

/// The host and port of a node's capability-authenticated SFTP endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SftpEndpoint {
    host: String,
    port: u16,
}

impl SftpEndpoint {
    /// Build an endpoint from its host and port.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the host is blank or the port
    /// is zero.
    pub fn new(host: impl Into<String>, port: u16) -> Result<Self, DomainError> {
        let host = host.into();
        if host.trim().is_empty() {
            return Err(DomainError::validation("host", "must not be blank"));
        }
        if port == 0 {
            return Err(DomainError::validation(
                "port",
                "must be between 1 and 65535",
            ));
        }
        Ok(Self { host, port })
    }

    /// The host the client dials.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The port the client dials.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }
}
