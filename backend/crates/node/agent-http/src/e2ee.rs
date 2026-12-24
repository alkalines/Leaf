//! Node-side E2EE state: handshake responder and envelope session lookup.

use std::sync::Arc;

use leaf_kernel::clock::Clock;
use pq_envelope::{
    E2eeError, Envelope, Hello, IdentityKeypair, IdentityPublic, Reply, Session, SessionCache,
};

/// The node's E2EE identity, pinned panel identity, and session cache.
pub struct NodeE2ee {
    node_id: String,
    identity: Arc<IdentityKeypair>,
    panel: IdentityPublic,
    sessions: Arc<SessionCache>,
    clock: Arc<dyn Clock>,
}

impl std::fmt::Debug for NodeE2ee {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NodeE2ee")
            .field("node_id", &self.node_id)
            .field("panel_fingerprint", &self.panel.fingerprint())
            .finish_non_exhaustive()
    }
}

impl NodeE2ee {
    /// Build the node-side E2EE state.
    #[must_use]
    pub fn new(
        node_id: impl Into<String>,
        identity: Arc<IdentityKeypair>,
        panel: IdentityPublic,
        sessions: Arc<SessionCache>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            node_id: node_id.into(),
            identity,
            panel,
            sessions,
            clock,
        }
    }

    /// The node id sessions are bound to.
    #[must_use]
    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    /// The pinned panel identity.
    #[must_use]
    pub fn panel(&self) -> &IdentityPublic {
        &self.panel
    }

    /// The shared session cache.
    #[must_use]
    pub fn sessions(&self) -> &Arc<SessionCache> {
        &self.sessions
    }

    /// Answer a panel handshake after verifying the pinned panel identity.
    ///
    /// # Errors
    ///
    /// Returns an error when the hello names another node, is signed by another
    /// key, is stale, or fails suite negotiation.
    pub fn handshake(&self, hello: &Hello) -> Result<Reply, E2eeError> {
        if hello.node_id != self.node_id {
            return Err(E2eeError::WrongNode);
        }
        let now_ms = self.clock.now().as_millisecond();
        let (reply, session) = pq_envelope::respond(&self.identity, &self.panel, hello, now_ms)?;
        self.sessions.insert(Arc::new(session));
        Ok(reply)
    }

    /// Open an envelope from the panel against an active session.
    ///
    /// # Errors
    ///
    /// Returns an error when the session is unknown, bound elsewhere, or the
    /// envelope fails replay, timestamp, or authentication checks.
    pub fn open(
        &self,
        envelope: &Envelope,
    ) -> Result<(Arc<Session>, pq_envelope::envelope::OpenedEnvelope), E2eeError> {
        let fields = envelope.validate()?;
        let session = self
            .sessions
            .get(&fields.session_id)
            .ok_or(E2eeError::SessionNotFound)?;
        if session.role() != pq_envelope::Role::Responder {
            return Err(E2eeError::WrongDirection);
        }
        if session.node_id() != self.node_id {
            return Err(E2eeError::WrongNode);
        }
        if session.peer_fingerprint() != self.panel.fingerprint() {
            return Err(E2eeError::PanelMismatch);
        }
        let opened = session.open(envelope, self.clock.now().as_millisecond())?;
        Ok((session, opened))
    }

    /// The current time in Unix milliseconds.
    #[must_use]
    pub fn now_ms(&self) -> i64 {
        self.clock.now().as_millisecond()
    }
}
