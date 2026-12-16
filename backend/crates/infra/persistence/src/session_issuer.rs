//! `DeviceSessionIssuer`: the `SessionIssuer` port over the device-session
//! repository.

use std::sync::Arc;

use app_sso::SessionIssuer;
use async_trait::async_trait;
use domain_sessions::{DeviceSession, SessionRepository};
use jiff::SignedDuration;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{SessionId, UserId};
use leaf_kernel::policy::SessionPolicy;

/// Issues panel sessions for SSO handoff and console reuse.
pub struct DeviceSessionIssuer {
    sessions: Arc<dyn SessionRepository>,
    clock: Arc<dyn Clock>,
}

impl DeviceSessionIssuer {
    /// Build the issuer over the session repository and clock.
    #[must_use]
    pub fn new(sessions: Arc<dyn SessionRepository>, clock: Arc<dyn Clock>) -> Self {
        Self { sessions, clock }
    }
}

#[async_trait]
impl SessionIssuer for DeviceSessionIssuer {
    async fn issue_session(&self, user_id: UserId) -> Result<String, DomainError> {
        let now = self.clock.now();
        let policy = SessionPolicy::default();
        let expires_at = now + SignedDuration::from_secs(policy.inactivity_seconds);
        let session =
            DeviceSession::new(SessionId::new(), user_id, "Handoff", now, expires_at, false);

        self.sessions.create(&session).await?;

        Ok(session.id().to_string())
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use domain_sessions::fakes::InMemorySessionRepository;
    use leaf_kernel::clock::FixedClock;

    use super::*;

    #[tokio::test]
    async fn issues_a_handoff_session_expiring_after_the_default_window() {
        let at: jiff::Timestamp = "2026-12-16T10:00:00Z".parse().expect("valid instant");
        let repository = Arc::new(InMemorySessionRepository::default());
        let issuer = DeviceSessionIssuer::new(repository.clone(), Arc::new(FixedClock::new(at)));

        let user = UserId::new();
        let token = issuer.issue_session(user).await.expect("session is issued");
        let session_id = SessionId::from_str(&token).expect("token is a session id");
        let stored = repository
            .find_by_id(session_id)
            .await
            .expect("lookup succeeds")
            .expect("session was stored");

        assert_eq!(stored.user_id(), user);
        assert_eq!(stored.name(), "Handoff");
        assert_eq!(stored.ip(), None);
        assert_eq!(stored.user_agent(), None);
        assert!(!stored.remember_me());
        assert_eq!(stored.created_at(), at);
        assert_eq!(
            stored.expires_at(),
            at + SignedDuration::from_secs(SessionPolicy::default().inactivity_seconds)
        );
    }
}
