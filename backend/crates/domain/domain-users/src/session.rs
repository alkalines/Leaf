//! Device sessions: the active logins a user can list and revoke.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Who opened a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionKind {
    /// A normal login.
    User,
    /// A login through a timed support access grant.
    Support,
}

/// One active login.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserSession {
    id: Uuid,
    user_id: UserId,
    device: String,
    address: Option<String>,
    kind: SessionKind,
    created_at: jiff::Timestamp,
    expires_at: jiff::Timestamp,
    revoked: bool,
}

impl UserSession {
    /// Open a session.
    #[must_use]
    pub fn new(
        user_id: UserId,
        device: String,
        address: Option<String>,
        kind: SessionKind,
        created_at: jiff::Timestamp,
        expires_at: jiff::Timestamp,
    ) -> Self {
        Self {
            id: Uuid::now_v7(),
            user_id,
            device,
            address,
            kind,
            created_at,
            expires_at,
            revoked: false,
        }
    }

    /// The session identifier.
    #[must_use]
    pub fn id(&self) -> Uuid {
        self.id
    }

    /// The account the session acts as.
    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }

    /// The device description, such as the user agent.
    #[must_use]
    pub fn device(&self) -> &str {
        &self.device
    }

    /// The client address, when recorded.
    #[must_use]
    pub fn address(&self) -> Option<&str> {
        self.address.as_deref()
    }

    /// How the session was opened.
    #[must_use]
    pub fn kind(&self) -> SessionKind {
        self.kind
    }

    /// When the session opened.
    #[must_use]
    pub fn created_at(&self) -> jiff::Timestamp {
        self.created_at
    }

    /// When the session expires.
    #[must_use]
    pub fn expires_at(&self) -> jiff::Timestamp {
        self.expires_at
    }

    /// Whether the session was revoked.
    #[must_use]
    pub fn is_revoked(&self) -> bool {
        self.revoked
    }

    /// Whether the session still authenticates at `now`.
    #[must_use]
    pub fn is_active(&self, now: jiff::Timestamp) -> bool {
        !self.revoked && now < self.expires_at
    }

    /// Revoke the session.
    pub fn revoke(&mut self) {
        self.revoked = true;
    }
}

/// Storage for [`UserSession`] records.
#[async_trait]
pub trait UserSessionRepository: Send + Sync {
    /// Store a new session.
    async fn create(&self, session: &UserSession) -> Result<(), DomainError>;

    /// Find a session by id.
    async fn find_by_id(&self, id: Uuid) -> Result<Option<UserSession>, DomainError>;

    /// Replace a stored session.
    async fn update(&self, session: &UserSession) -> Result<(), DomainError>;

    /// Every session for one account, oldest first.
    async fn list_by_user(&self, user_id: UserId) -> Result<Vec<UserSession>, DomainError>;

    /// Every support-kind session across accounts.
    async fn list_support(&self) -> Result<Vec<UserSession>, DomainError>;
}

/// In-memory session storage.
#[derive(Debug, Default)]
pub struct InMemoryUserSessionRepository {
    sessions: Mutex<Vec<UserSession>>,
}

impl InMemoryUserSessionRepository {
    fn lock(&self) -> MutexGuard<'_, Vec<UserSession>> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl UserSessionRepository for InMemoryUserSessionRepository {
    async fn create(&self, session: &UserSession) -> Result<(), DomainError> {
        self.lock().push(session.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: Uuid) -> Result<Option<UserSession>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .find(|session| session.id() == id)
            .cloned())
    }

    async fn update(&self, session: &UserSession) -> Result<(), DomainError> {
        let mut sessions = self.lock();
        let stored = sessions
            .iter_mut()
            .find(|stored| stored.id() == session.id())
            .ok_or_else(|| DomainError::not_found("session"))?;
        *stored = session.clone();
        Ok(())
    }

    async fn list_by_user(&self, user_id: UserId) -> Result<Vec<UserSession>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .filter(|session| session.user_id() == user_id)
            .cloned()
            .collect())
    }

    async fn list_support(&self) -> Result<Vec<UserSession>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .filter(|session| session.kind() == SessionKind::Support)
            .cloned()
            .collect())
    }
}

/// Run the [`UserSessionRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_contract(build: impl Fn() -> Arc<dyn UserSessionRepository>) {
    let repository = build();
    let user = UserId::new();
    let at: jiff::Timestamp = "2026-12-15T10:00:00Z".parse().expect("valid instant");
    let later: jiff::Timestamp = "2026-12-15T11:00:00Z".parse().expect("valid instant");
    let session = UserSession::new(
        user,
        "test-agent".to_owned(),
        Some("127.0.0.1".to_owned()),
        SessionKind::User,
        at,
        later,
    );
    repository.create(&session).await.expect("create");
    assert_eq!(
        repository.find_by_id(session.id()).await.expect("lookup"),
        Some(session.clone())
    );
    let mut revoked = session.clone();
    revoked.revoke();
    repository.update(&revoked).await.expect("update");
    assert_eq!(
        repository.find_by_id(session.id()).await.expect("lookup"),
        Some(revoked)
    );
    assert_eq!(repository.list_by_user(user).await.expect("list").len(), 1);
    assert_eq!(repository.list_support().await.expect("support").len(), 0);
}
