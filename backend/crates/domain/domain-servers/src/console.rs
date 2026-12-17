//! Console session records: one per VNC session opened for a server.

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::ServerId;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A recorded VNC console session for a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsoleSession {
    id: Uuid,
    server_id: ServerId,
    host: String,
    port: u16,
    keymap: String,
    started_at: jiff::Timestamp,
    ended_at: Option<jiff::Timestamp>,
}

impl ConsoleSession {
    /// Record a console session that just opened.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the keymap is blank.
    pub fn new(
        id: Uuid,
        server_id: ServerId,
        host: String,
        port: u16,
        keymap: String,
        started_at: jiff::Timestamp,
    ) -> Result<Self, DomainError> {
        if keymap.trim().is_empty() {
            return Err(DomainError::validation("keymap", "blank"));
        }

        Ok(Self {
            id,
            server_id,
            host,
            port,
            keymap,
            started_at,
            ended_at: None,
        })
    }

    /// The session identifier.
    #[must_use]
    pub fn id(&self) -> Uuid {
        self.id
    }

    /// The server the session belongs to.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.server_id
    }

    /// The VNC host the session connects to.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The VNC port the node opened.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The keymap the session was configured with.
    #[must_use]
    pub fn keymap(&self) -> &str {
        &self.keymap
    }

    /// When the session opened.
    #[must_use]
    pub fn started_at(&self) -> jiff::Timestamp {
        self.started_at
    }

    /// When the session closed, if it has.
    #[must_use]
    pub fn ended_at(&self) -> Option<jiff::Timestamp> {
        self.ended_at
    }

    /// Mark the session closed at `at`.
    pub fn finish(&mut self, at: jiff::Timestamp) {
        self.ended_at = Some(at);
    }

    /// How long the session ran, or has run until `now` while open.
    #[must_use]
    pub fn duration_seconds(&self, now: jiff::Timestamp) -> i64 {
        let end = self.ended_at.unwrap_or(now);
        (end.as_second() - self.started_at.as_second()).max(0)
    }
}

/// Storage for [`ConsoleSession`] records.
#[async_trait]
pub trait ConsoleSessionRepository: Send + Sync {
    /// Store a new session record.
    async fn create(&self, session: &ConsoleSession) -> Result<(), DomainError>;

    /// Find a session by identifier.
    async fn find_by_id(&self, id: Uuid) -> Result<Option<ConsoleSession>, DomainError>;

    /// Mark an existing session closed.
    async fn finish(&self, id: Uuid, at: jiff::Timestamp) -> Result<(), DomainError>;

    /// Every session recorded for a server, oldest first.
    async fn list_by_server(&self, server_id: ServerId)
    -> Result<Vec<ConsoleSession>, DomainError>;
}

#[cfg(feature = "fakes")]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_is_positive_and_tracks_the_end() {
        let start = jiff::Timestamp::from_second(1_000).expect("valid");
        let mut session = ConsoleSession::new(
            Uuid::now_v7(),
            ServerId::new(),
            "127.0.0.1".to_owned(),
            5900,
            "en-us".to_owned(),
            start,
        )
        .expect("valid session");
        assert_eq!(session.duration_seconds(start), 0);
        session.finish(jiff::Timestamp::from_second(1_060).expect("valid"));
        assert_eq!(
            session.duration_seconds(jiff::Timestamp::from_second(9_999).expect("valid")),
            60
        );
    }

    #[test]
    fn blank_keymap_is_rejected() {
        let start = jiff::Timestamp::from_second(1_000).expect("valid");
        assert!(
            ConsoleSession::new(
                Uuid::now_v7(),
                ServerId::new(),
                "127.0.0.1".to_owned(),
                5900,
                " ".to_owned(),
                start,
            )
            .is_err()
        );
    }
}
