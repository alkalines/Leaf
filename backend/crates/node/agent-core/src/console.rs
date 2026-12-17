//! Console operations: VNC session relay and password.

use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;

use crate::provider::ExternalId;

/// A VNC session the node opened for a VM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VncSession {
    /// The instance the session belongs to.
    pub provider_id: ExternalId,
    /// The host the browser's VNC proxy connects to.
    pub host: String,
    /// The VNC port.
    pub port: u16,
    /// The one-time VNC password for the session.
    pub password: String,
    /// The keymap the session was configured with.
    pub keymap: String,
    /// The websocket path the proxy exposes, when the node serves one.
    pub websocket_path: Option<String>,
}

/// Console operations a provider may serve.
#[async_trait]
pub trait ConsoleProvider: Send + Sync {
    /// Whether this provider serves VNC sessions.
    fn supports_vnc(&self) -> bool {
        false
    }

    /// Open a VNC session for an instance, configuring its keymap.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// VNC, or the provider's own failure.
    async fn open_vnc(&self, _id: &ExternalId, _keymap: &str) -> Result<VncSession, DomainError> {
        Err(DomainError::unsupported("vnc"))
    }

    /// Set the instance's VNC password.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// VNC, or the provider's own failure.
    async fn set_vnc_password(&self, _id: &ExternalId, _password: &str) -> Result<(), DomainError> {
        Err(DomainError::unsupported("vnc password"))
    }

    /// The VNC keymaps the provider supports.
    fn vnc_keymaps(&self) -> Vec<String> {
        Vec::new()
    }
}

/// Run the [`ConsoleProvider`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_console_contract(build: impl Fn() -> Arc<dyn ConsoleProvider>) {
    let provider = build();

    if !provider.supports_vnc() {
        let error = provider
            .open_vnc(&ExternalId::new("missing"), "en-us")
            .await
            .expect_err("an unsupported provider refuses VNC");
        assert!(matches!(error, DomainError::Unsupported(_)), "{error}");
    }
}
