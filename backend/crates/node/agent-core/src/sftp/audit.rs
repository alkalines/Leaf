//! Identifiers, close reasons, and audit records for direct SFTP sessions.

use std::fmt;

use jiff::Timestamp;
use leaf_kernel::id::{ServerId, UserId};
use uuid::Uuid;

/// A unique identifier for one direct SFTP session on a node.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SftpSessionId(String);

impl SftpSessionId {
    /// Generate a fresh, time-ordered session identifier.
    #[must_use]
    pub fn new() -> Self {
        Self(Uuid::now_v7().to_string())
    }

    /// The identifier text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for SftpSessionId {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for SftpSessionId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Why a direct SFTP session closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SftpSessionCloseReason {
    /// The client disconnected or closed the session.
    ClosedByClient,
    /// The panel revoked the capability or the session's permission changed.
    Revoked,
    /// No operation ran within the idle timeout.
    IdleTimeout,
    /// The session outlived its absolute lifetime.
    Expired,
}

impl SftpSessionCloseReason {
    /// The stable `snake_case` name the audit record and logs carry.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ClosedByClient => "closed_by_client",
            Self::Revoked => "revoked",
            Self::IdleTimeout => "idle_timeout",
            Self::Expired => "expired",
        }
    }
}

impl fmt::Display for SftpSessionCloseReason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// One direct SFTP session as the audit trail records it when it closes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SftpAuditRecord {
    session_id: SftpSessionId,
    capability_id: String,
    user_id: UserId,
    server_id: ServerId,
    node_id: String,
    opened_at: Timestamp,
    closed_at: Timestamp,
    bytes_in: u64,
    bytes_out: u64,
    reason: SftpSessionCloseReason,
}

impl SftpAuditRecord {
    #[expect(
        clippy::too_many_arguments,
        reason = "the record binds the session, capability, user, server, node, byte counts, and close reason in one value"
    )]
    pub(crate) fn new(
        session_id: SftpSessionId,
        capability_id: String,
        user_id: UserId,
        server_id: ServerId,
        node_id: String,
        opened_at: Timestamp,
        closed_at: Timestamp,
        bytes_in: u64,
        bytes_out: u64,
        reason: SftpSessionCloseReason,
    ) -> Self {
        Self {
            session_id,
            capability_id,
            user_id,
            server_id,
            node_id,
            opened_at,
            closed_at,
            bytes_in,
            bytes_out,
            reason,
        }
    }

    /// The node-chosen session identifier.
    #[must_use]
    pub fn session_id(&self) -> &SftpSessionId {
        &self.session_id
    }

    /// The grant id of the capability that opened the session.
    #[must_use]
    pub fn capability_id(&self) -> &str {
        &self.capability_id
    }

    /// The panel user the login resolved to.
    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }

    /// The panel server the session served.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.server_id
    }

    /// The node that served the session.
    #[must_use]
    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    /// When the session opened, from the endpoint clock.
    #[must_use]
    pub fn opened_at(&self) -> Timestamp {
        self.opened_at
    }

    /// When the session closed, from the endpoint clock.
    #[must_use]
    pub fn closed_at(&self) -> Timestamp {
        self.closed_at
    }

    /// Bytes written to the instance filesystem.
    #[must_use]
    pub fn bytes_in(&self) -> u64 {
        self.bytes_in
    }

    /// Bytes read from the instance filesystem.
    #[must_use]
    pub fn bytes_out(&self) -> u64 {
        self.bytes_out
    }

    /// Why the session closed.
    #[must_use]
    pub fn reason(&self) -> SftpSessionCloseReason {
        self.reason
    }
}
