//! VNC session tickets for direct node sessions.
//!
//! The panel authenticates and authorizes a VNC session, configures the
//! instance's VNC keymap and persisted password through the node, then mints a
//! short-lived single-use capability and returns the node's authenticated VNC
//! endpoint. VNC bytes never traverse the panel; the node verifies the
//! capability with public material and consults the panel before relaying.

use domain_nodes::gateway::VncSessionInfo;
use jiff::Timestamp;

/// An opened VNC session as the browser receives it: the node's authenticated
/// endpoint, a single-use capability, its expiry, and the keymap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VncSessionTicket {
    endpoint: String,
    capability: String,
    expires_at: Timestamp,
    keymap: String,
}

impl VncSessionTicket {
    pub(crate) fn new(
        endpoint: String,
        capability: String,
        expires_at: Timestamp,
        keymap: String,
    ) -> Self {
        Self {
            endpoint,
            capability,
            expires_at,
            keymap,
        }
    }

    /// The node's authenticated VNC endpoint the browser connects to.
    #[must_use]
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// The short-lived single-use capability the browser presents to the node.
    #[must_use]
    pub fn capability(&self) -> &str {
        &self.capability
    }

    /// When the capability stops being accepted.
    #[must_use]
    pub fn expires_at(&self) -> Timestamp {
        self.expires_at
    }

    /// The keymap the session uses.
    #[must_use]
    pub fn keymap(&self) -> &str {
        &self.keymap
    }
}

/// Render the node's authenticated VNC endpoint from the node's VNC session.
#[must_use]
pub(crate) fn node_vnc_endpoint(session: &VncSessionInfo) -> String {
    let host = if session.host.contains(':') && !session.host.starts_with('[') {
        format!("[{}]", session.host)
    } else {
        session.host.clone()
    };
    let path = session.websocket_path.as_deref().unwrap_or("/");
    let path = if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("/{path}")
    };
    format!("wss://{host}:{}{path}", session.port)
}
