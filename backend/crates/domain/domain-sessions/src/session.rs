//! A tracked device session.

use jiff::{SignedDuration, Timestamp};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{SessionId, UserId};
use serde::{Deserialize, Serialize};

/// One logged-in client of a user.
///
/// The record backs the device-session screen and the `CurrentUser` check: a
/// revoked record is gone, and an inactive record past its limit stops
/// authenticating even while its cookie exists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceSession {
    id: SessionId,
    user_id: UserId,
    name: String,
    ip: Option<String>,
    user_agent: Option<String>,
    created_at: Timestamp,
    last_active_at: Timestamp,
    expires_at: Timestamp,
    remember_me: bool,
}

impl DeviceSession {
    /// Build a new session with no client metadata yet.
    #[must_use]
    pub fn new(
        id: SessionId,
        user_id: UserId,
        name: &str,
        created_at: Timestamp,
        expires_at: Timestamp,
        remember_me: bool,
    ) -> Self {
        Self {
            id,
            user_id,
            name: name.trim().to_owned(),
            ip: None,
            user_agent: None,
            created_at,
            last_active_at: created_at,
            expires_at,
            remember_me,
        }
    }

    /// Attach the client's address and user agent.
    #[must_use]
    pub fn with_client(mut self, ip: Option<String>, user_agent: Option<String>) -> Self {
        self.ip = ip;
        self.user_agent = user_agent;
        self
    }

    /// The session identifier.
    #[must_use]
    pub fn id(&self) -> SessionId {
        self.id
    }

    /// The user this session belongs to.
    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }

    /// The operator-facing device name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The client address, when known.
    #[must_use]
    pub fn ip(&self) -> Option<&str> {
        self.ip.as_deref()
    }

    /// The client user agent, when known.
    #[must_use]
    pub fn user_agent(&self) -> Option<&str> {
        self.user_agent.as_deref()
    }

    /// When the session was created.
    #[must_use]
    pub fn created_at(&self) -> Timestamp {
        self.created_at
    }

    /// When the session last authenticated a request.
    #[must_use]
    pub fn last_active_at(&self) -> Timestamp {
        self.last_active_at
    }

    /// The absolute expiry.
    #[must_use]
    pub fn expires_at(&self) -> Timestamp {
        self.expires_at
    }

    /// Whether the session was a remember-me login.
    #[must_use]
    pub fn remember_me(&self) -> bool {
        self.remember_me
    }

    /// Rename the device.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn rename(&mut self, name: impl Into<String>) -> Result<(), DomainError> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }

        name.trim().clone_into(&mut self.name);
        Ok(())
    }

    /// Mark the session active at `now`, moving its inactivity window.
    pub fn touch(&mut self, now: Timestamp) {
        if now > self.last_active_at {
            self.last_active_at = now;
        }
    }

    /// Whether the session has expired at `now`.
    ///
    /// A remember-me session lives until its absolute expiry; any other session
    /// also expires once it has been inactive for `inactivity` seconds.
    #[must_use]
    pub fn is_expired(&self, now: Timestamp, inactivity_seconds: i64) -> bool {
        if now >= self.expires_at {
            return true;
        }

        if self.remember_me {
            return false;
        }

        let window = SignedDuration::from_secs(inactivity_seconds.max(0));
        now > self.last_active_at + window
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().expect("valid instant")
    }

    fn session(remember_me: bool) -> DeviceSession {
        DeviceSession::new(
            SessionId::new(),
            UserId::new(),
            "Browser",
            at("2026-12-15T10:00:00Z"),
            at("2026-12-15T11:00:00Z"),
            remember_me,
        )
        .with_client(Some("127.0.0.1".to_owned()), Some("test".to_owned()))
    }

    #[test]
    fn an_inactive_session_expires_after_the_window() {
        let session = session(false);

        assert!(!session.is_expired(at("2026-12-15T10:04:59Z"), 300));
        assert!(session.is_expired(at("2026-12-15T10:05:01Z"), 300));
    }

    #[test]
    fn a_remember_me_session_uses_its_absolute_expiry() {
        let session = session(true);

        assert!(!session.is_expired(at("2026-12-15T10:59:00Z"), 300));
        assert!(session.is_expired(at("2026-12-15T11:00:00Z"), 300));
    }

    #[test]
    fn touching_moves_the_inactivity_window() {
        let mut session = session(false);
        session.touch(at("2026-12-15T10:04:00Z"));

        assert!(!session.is_expired(at("2026-12-15T10:08:00Z"), 300));
    }

    #[test]
    fn a_blank_name_is_rejected() {
        let mut session = session(false);
        assert!(session.rename("  ").is_err());
    }
}
