//! Tunnel session identifiers, snapshots, handles, and audit records.

use std::fmt;
use std::str::FromStr;
use std::sync::Arc;

use jiff::Timestamp;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use uuid::Uuid;

use crate::kind::TunnelKind;
use crate::manager::TunnelSessionManager;
use crate::transport::TunnelFrame;

/// A unique identifier for one opened tunnel session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TunnelSessionId(Uuid);

impl TunnelSessionId {
    /// Generate a fresh, time-ordered identifier.
    #[must_use]
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }

    /// The underlying UUID.
    #[must_use]
    pub fn as_uuid(self) -> Uuid {
        self.0
    }
}

impl Default for TunnelSessionId {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for TunnelSessionId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl FromStr for TunnelSessionId {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Uuid::parse_str(text)
            .map(Self)
            .map_err(|_| DomainError::validation("tunnel_session_id", "not a UUID"))
    }
}

/// Whether a tunnel session is still open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TunnelSessionState {
    /// The node stream is open and frames may flow.
    Open,
    /// The session has been closed.
    Closed,
}

/// Why a tunnel session was closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TunnelCloseReason {
    /// The browser closed or dropped the session.
    ClosedByClient,
    /// The server was deleted or revoked.
    RevokedServer,
    /// The user was deleted or revoked.
    RevokedUser,
    /// The node was revoked or removed.
    RevokedNode,
    /// The user's permissions changed.
    PermissionChanged,
    /// The node's credentials rotated.
    CredentialRotated,
    /// The session reached its absolute lifetime.
    Expired,
    /// The session exceeded its idle timeout.
    IdleTimeout,
    /// A consumer stopped draining its bounded buffer.
    SlowConsumer,
    /// The stream exceeded a frame or byte limit.
    LimitExceeded,
    /// The node closed the stream.
    NodeClosed,
}

impl TunnelCloseReason {
    /// The stable `snake_case` name for logs and audit records.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ClosedByClient => "closed_by_client",
            Self::RevokedServer => "revoked_server",
            Self::RevokedUser => "revoked_user",
            Self::RevokedNode => "revoked_node",
            Self::PermissionChanged => "permission_changed",
            Self::CredentialRotated => "credential_rotated",
            Self::Expired => "expired",
            Self::IdleTimeout => "idle_timeout",
            Self::SlowConsumer => "slow_consumer",
            Self::LimitExceeded => "limit_exceeded",
            Self::NodeClosed => "node_closed",
        }
    }

    /// Map a node's `TunnelClose` reason code onto the panel's audit reason.
    #[must_use]
    pub fn from_node_code(code: &str) -> Self {
        match code {
            "idle_timeout" => Self::IdleTimeout,
            "absolute_timeout" => Self::Expired,
            "limit_exceeded" => Self::LimitExceeded,
            "slow_consumer" => Self::SlowConsumer,
            "revoked" => Self::RevokedNode,
            "panel_closed" | "cancelled" => Self::ClosedByClient,
            _ => Self::NodeClosed,
        }
    }
}

impl fmt::Display for TunnelCloseReason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The panel's record of one active tunnel session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelSession {
    id: TunnelSessionId,
    user_id: UserId,
    server_id: ServerId,
    node_id: NodeId,
    kind: TunnelKind,
    capability_id: String,
    opened_at: Timestamp,
    expires_at: Timestamp,
    state: TunnelSessionState,
}

impl TunnelSession {
    #[expect(
        clippy::too_many_arguments,
        reason = "the snapshot binds the session's identities, capability, and lifetime in one value"
    )]
    pub(crate) fn new(
        id: TunnelSessionId,
        user_id: UserId,
        server_id: ServerId,
        node_id: NodeId,
        kind: TunnelKind,
        capability_id: String,
        opened_at: Timestamp,
        expires_at: Timestamp,
        state: TunnelSessionState,
    ) -> Self {
        Self {
            id,
            user_id,
            server_id,
            node_id,
            kind,
            capability_id,
            opened_at,
            expires_at,
            state,
        }
    }

    /// The session identifier.
    #[must_use]
    pub fn id(&self) -> TunnelSessionId {
        self.id
    }

    /// The user that opened the session.
    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }

    /// The server the stream targets.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.server_id
    }

    /// The node that hosts the server.
    #[must_use]
    pub fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// The stream kind.
    #[must_use]
    pub fn kind(&self) -> TunnelKind {
        self.kind
    }

    /// The unique identifier of the minted capability.
    #[must_use]
    pub fn capability_id(&self) -> &str {
        &self.capability_id
    }

    /// When the session opened.
    #[must_use]
    pub fn opened_at(&self) -> Timestamp {
        self.opened_at
    }

    /// When the session reaches its absolute lifetime.
    #[must_use]
    pub fn expires_at(&self) -> Timestamp {
        self.expires_at
    }

    /// Whether the session is open.
    #[must_use]
    pub fn state(&self) -> TunnelSessionState {
        self.state
    }
}

/// One closed tunnel session as the audit trail records it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelAuditRecord {
    session_id: TunnelSessionId,
    user_id: UserId,
    server_id: ServerId,
    node_id: NodeId,
    kind: TunnelKind,
    capability_id: String,
    opened_at: Timestamp,
    closed_at: Timestamp,
    reason: TunnelCloseReason,
    bytes_in: u64,
    bytes_out: u64,
}

impl TunnelAuditRecord {
    pub(crate) fn from_session(
        session: &TunnelSession,
        closed_at: Timestamp,
        reason: TunnelCloseReason,
        bytes_in: u64,
        bytes_out: u64,
    ) -> Self {
        Self {
            session_id: session.id(),
            user_id: session.user_id(),
            server_id: session.server_id(),
            node_id: session.node_id(),
            kind: session.kind(),
            capability_id: session.capability_id().to_owned(),
            opened_at: session.opened_at(),
            closed_at,
            reason,
            bytes_in,
            bytes_out,
        }
    }

    /// The closed session's identifier.
    #[must_use]
    pub fn session_id(&self) -> TunnelSessionId {
        self.session_id
    }

    /// The user that opened the session.
    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }

    /// The server the stream targeted.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.server_id
    }

    /// The node that hosted the server.
    #[must_use]
    pub fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// The stream kind.
    #[must_use]
    pub fn kind(&self) -> TunnelKind {
        self.kind
    }

    /// The unique identifier of the minted capability.
    #[must_use]
    pub fn capability_id(&self) -> &str {
        &self.capability_id
    }

    /// When the session opened.
    #[must_use]
    pub fn opened_at(&self) -> Timestamp {
        self.opened_at
    }

    /// When the session closed.
    #[must_use]
    pub fn closed_at(&self) -> Timestamp {
        self.closed_at
    }

    /// Why the session closed.
    #[must_use]
    pub fn reason(&self) -> TunnelCloseReason {
        self.reason
    }

    /// Bytes the panel sent to the node.
    #[must_use]
    pub fn bytes_out(&self) -> u64 {
        self.bytes_out
    }

    /// Bytes the node sent to the panel.
    #[must_use]
    pub fn bytes_in(&self) -> u64 {
        self.bytes_in
    }

    /// Total bytes relayed in both directions.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.bytes_in.saturating_add(self.bytes_out)
    }
}

/// A live session lease returned to the browser bridge.
///
/// Dropping the handle closes the session and cancels the node stream, so a
/// disconnected browser releases its attachment even without an explicit
/// close call.
pub struct TunnelSessionHandle {
    manager: Arc<TunnelSessionManager>,
    session: TunnelSession,
}

impl TunnelSessionHandle {
    pub(crate) fn new(manager: Arc<TunnelSessionManager>, session: TunnelSession) -> Self {
        Self { manager, session }
    }

    /// The session identifier.
    #[must_use]
    pub fn id(&self) -> TunnelSessionId {
        self.session.id()
    }

    /// The session snapshot taken when it opened.
    #[must_use]
    pub fn session(&self) -> &TunnelSession {
        &self.session
    }

    /// Send one bounded frame to the node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the session is already closed and
    /// the transport's failure when the frame cannot be sent.
    pub async fn send_frame(&self, frame: TunnelFrame) -> Result<(), DomainError> {
        self.manager.send_frame(self.session.id(), frame).await
    }

    /// Receive the next frame from the node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the session is already closed and
    /// the transport's failure when the stream cannot be read.
    pub async fn recv(&self) -> Result<Option<TunnelFrame>, DomainError> {
        self.manager.recv(self.session.id()).await
    }

    /// Close the session and ask the node to release its attachment.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the session was already closed by
    /// a revocation and the transport's failure when the close cannot be sent.
    pub async fn close(self) -> Result<(), DomainError> {
        self.manager.close(self.session.id()).await
    }
}

impl Drop for TunnelSessionHandle {
    fn drop(&mut self) {
        self.manager
            .close_from_drop(self.session.id(), TunnelCloseReason::ClosedByClient);
    }
}

impl fmt::Debug for TunnelSessionHandle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TunnelSessionHandle")
            .field("session", &self.session)
            .finish_non_exhaustive()
    }
}
