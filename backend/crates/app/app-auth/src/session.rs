//! `SessionService`: device-session tracking, expiry, renaming and revocation.

use std::sync::Arc;

use domain_audit::{Actor, AuditContext, AuditEvent, AuditSink, AuditSubject, AuthMethod};
use domain_sessions::{DeviceSession, SessionRepository};
use jiff::{SignedDuration, Timestamp};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{SessionId, UserId};
use leaf_kernel::policy::SessionPolicy;
use serde_json::json;

/// The device name recorded for a support-access session.
pub const SUPPORT_SESSION_NAME: &str = "Support access";

/// What a caller supplies when starting a session.
#[derive(Debug, Clone)]
pub struct SessionStart {
    /// The account the session belongs to.
    pub user_id: UserId,
    /// The device name, derived from the user agent when blank.
    pub name: String,
    /// The client address.
    pub ip: Option<String>,
    /// The client user agent.
    pub user_agent: Option<String>,
    /// Whether the login asked to be remembered.
    pub remember_me: bool,
}

/// Tracks the device sessions of a user.
pub struct SessionService {
    sessions: Arc<dyn SessionRepository>,
    clock: Arc<dyn Clock>,
    policy: SessionPolicy,
    audit: Arc<dyn AuditSink>,
}

impl SessionService {
    /// Build the service over its ports and policy.
    #[must_use]
    pub fn new(
        sessions: Arc<dyn SessionRepository>,
        clock: Arc<dyn Clock>,
        policy: SessionPolicy,
        audit: Arc<dyn AuditSink>,
    ) -> Self {
        Self {
            sessions,
            clock,
            policy,
            audit,
        }
    }

    /// The session lifetimes this service applies.
    #[must_use]
    pub fn policy(&self) -> SessionPolicy {
        self.policy
    }

    /// Start a tracked session.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn start(&self, input: SessionStart) -> Result<DeviceSession, DomainError> {
        let now = self.clock.now();
        let context = AuditContext::from_actor(Actor::user(
            input.user_id,
            input.user_id.to_string(),
            None,
            AuthMethod::Password,
        ))
        .with_client(input.ip.clone(), input.user_agent.clone());
        let lifetime = if input.remember_me {
            self.policy.remember_me_seconds
        } else {
            self.policy.inactivity_seconds
        };
        let expires_at = now + SignedDuration::from_secs(lifetime);
        let name = if input.name.trim().is_empty() {
            "Unknown device".to_owned()
        } else {
            input.name
        };
        let session = DeviceSession::new(
            SessionId::new(),
            input.user_id,
            &name,
            now,
            expires_at,
            input.remember_me,
        )
        .with_client(input.ip, input.user_agent);

        self.sessions.create(&session).await?;

        let draft = context
            .draft(AuditEvent::SecurityLoginSucceeded, now)
            .with_subject(AuditSubject::user(input.user_id, None))
            .with_properties(json!({
                "device": name,
                "remember_me": input.remember_me,
            }));
        self.audit.append(&draft).await?;

        Ok(session)
    }

    /// Start a short support-access session for the support identity.
    ///
    /// Support sessions are not remember-me sessions and expire after one hour;
    /// the caller also records the grant token so requests can end the session
    /// as soon as the grant is revoked.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn start_support(
        &self,
        user_id: UserId,
        ip: Option<String>,
        user_agent: Option<String>,
    ) -> Result<DeviceSession, DomainError> {
        let now = self.clock.now();
        let expires_at = now + SignedDuration::from_hours(1);
        let session = DeviceSession::new(
            SessionId::new(),
            user_id,
            SUPPORT_SESSION_NAME,
            now,
            expires_at,
            false,
        )
        .with_client(ip, user_agent);

        self.sessions.create(&session).await?;

        Ok(session)
    }

    /// Validate a session for a request, touching it and returning its owner.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown, revoked, or expired
    /// session.
    pub async fn authenticate(&self, id: SessionId) -> Result<DeviceSession, DomainError> {
        let Some(mut session) = self.sessions.find_by_id(id).await? else {
            return Err(DomainError::not_found("session"));
        };

        let now = self.clock.now();
        if session.is_expired(now, self.policy.inactivity_seconds) {
            self.sessions.delete(id).await?;
            return Err(DomainError::not_found("session"));
        }

        session.touch(now);
        self.sessions.update(&session).await?;

        Ok(session)
    }

    /// The sessions of a user, newest first.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list(&self, user_id: UserId) -> Result<Vec<DeviceSession>, DomainError> {
        self.sessions.list_by_user(user_id).await
    }

    /// Rename one of the user's sessions.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for another user's session and
    /// [`DomainError::Validation`] for a blank name.
    pub async fn rename(
        &self,
        user_id: UserId,
        id: SessionId,
        name: impl Into<String>,
    ) -> Result<DeviceSession, DomainError> {
        let mut session = self.owned(user_id, id).await?;
        session.rename(name)?;
        self.sessions.update(&session).await?;
        Ok(session)
    }

    /// Revoke one of the user's sessions.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for another user's session.
    pub async fn revoke(
        &self,
        actor: impl Into<AuditContext>,
        id: SessionId,
    ) -> Result<(), DomainError> {
        let context = actor.into();
        let user_id = context.user_id().ok_or(DomainError::Forbidden)?;
        let session = self.owned(user_id, id).await?;
        self.sessions.delete(id).await?;
        let draft = context
            .draft(AuditEvent::SecuritySessionRevoked, self.clock.now())
            .with_subject(AuditSubject::user(user_id, None))
            .with_properties(json!({
                "session_id": id.to_string(),
                "name": session.name(),
            }));
        self.audit.append(&draft).await?;
        Ok(())
    }

    /// Revoke every session of the user except `keep`.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn revoke_others(
        &self,
        actor: impl Into<AuditContext>,
        keep: Option<SessionId>,
    ) -> Result<u64, DomainError> {
        let context = actor.into();
        let user_id = context.user_id().ok_or(DomainError::Forbidden)?;
        let count = self.sessions.delete_others(user_id, keep).await?;
        let draft = context
            .draft(AuditEvent::SecuritySessionRevoked, self.clock.now())
            .with_subject(AuditSubject::user(user_id, None))
            .with_properties(json!({
                "scope": "others",
                "count": count,
                "keep": keep.map(|id| id.to_string()),
            }));
        self.audit.append(&draft).await?;
        Ok(count)
    }

    /// Revoke every session of the user.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn revoke_all(&self, actor: impl Into<AuditContext>) -> Result<u64, DomainError> {
        let context = actor.into();
        let user_id = context.user_id().ok_or(DomainError::Forbidden)?;
        let count = self.sessions.delete_by_user(user_id).await?;
        let draft = context
            .draft(AuditEvent::SecuritySessionRevoked, self.clock.now())
            .with_subject(AuditSubject::user(user_id, None))
            .with_properties(json!({
                "scope": "all",
                "count": count,
            }));
        self.audit.append(&draft).await?;
        Ok(count)
    }

    /// Revoke a session by id without an owner check, for logout of the
    /// session that is ending.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn revoke_any(
        &self,
        actor: impl Into<AuditContext>,
        id: SessionId,
    ) -> Result<(), DomainError> {
        let context = actor.into();
        let session = self.sessions.find_by_id(id).await?;
        self.sessions.delete(id).await?;
        if let Some(session) = session {
            let draft = context
                .draft(AuditEvent::SecurityLogout, self.clock.now())
                .with_subject(AuditSubject::user(session.user_id(), None))
                .with_properties(json!({ "session_id": id.to_string() }));
            self.audit.append(&draft).await?;
        }
        Ok(())
    }

    /// The current instant, for handlers that need it.
    #[must_use]
    pub fn now(&self) -> Timestamp {
        self.clock.now()
    }

    async fn owned(&self, user_id: UserId, id: SessionId) -> Result<DeviceSession, DomainError> {
        self.sessions
            .find_by_id(id)
            .await?
            .filter(|session| session.user_id() == user_id)
            .ok_or_else(|| DomainError::not_found("session"))
    }
}
