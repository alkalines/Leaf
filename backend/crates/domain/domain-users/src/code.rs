//! Single-use, time-limited codes: emailed second factors and password resets.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// What a one-time code authorizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodeKind {
    /// The emailed second factor at login.
    EmailOtp,
    /// A password reset.
    PasswordReset,
}

/// A single-use code bound to one account and kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginCode {
    id: Uuid,
    user_id: UserId,
    kind: CodeKind,
    code: String,
    expires_at: jiff::Timestamp,
    used: bool,
}

impl LoginCode {
    /// Issue a code that expires at `expires_at`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the code is blank.
    pub fn new(
        user_id: UserId,
        kind: CodeKind,
        code: String,
        expires_at: jiff::Timestamp,
    ) -> Result<Self, DomainError> {
        if code.trim().is_empty() {
            return Err(DomainError::validation("code", "blank"));
        }
        Ok(Self {
            id: Uuid::now_v7(),
            user_id,
            kind,
            code,
            expires_at,
            used: false,
        })
    }

    /// The code identifier.
    #[must_use]
    pub fn id(&self) -> Uuid {
        self.id
    }

    /// The account the code belongs to.
    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }

    /// What the code authorizes.
    #[must_use]
    pub fn kind(&self) -> CodeKind {
        self.kind
    }

    /// The code itself.
    #[must_use]
    pub fn code(&self) -> &str {
        &self.code
    }

    /// When the code stops working.
    #[must_use]
    pub fn expires_at(&self) -> jiff::Timestamp {
        self.expires_at
    }

    /// Whether the code was already spent.
    #[must_use]
    pub fn is_used(&self) -> bool {
        self.used
    }

    /// Whether the code can still be used at `now`.
    #[must_use]
    pub fn is_valid(&self, now: jiff::Timestamp) -> bool {
        !self.used && now < self.expires_at
    }

    /// Spend the code.
    pub fn mark_used(&mut self) {
        self.used = true;
    }
}

/// Storage for [`LoginCode`] records.
#[async_trait]
pub trait LoginCodeRepository: Send + Sync {
    /// Store a new code.
    async fn create(&self, code: &LoginCode) -> Result<(), DomainError>;

    /// Replace a stored code.
    async fn update(&self, code: &LoginCode) -> Result<(), DomainError>;

    /// Find a code by its value and kind.
    async fn find_by_code(
        &self,
        kind: CodeKind,
        code: &str,
    ) -> Result<Option<LoginCode>, DomainError>;

    /// Every code for one account and kind.
    async fn list_for(
        &self,
        user_id: UserId,
        kind: CodeKind,
    ) -> Result<Vec<LoginCode>, DomainError>;

    /// Remove every code for an account and kind.
    async fn delete_for(&self, user_id: UserId, kind: CodeKind) -> Result<(), DomainError>;
}

/// In-memory code storage.
#[derive(Debug, Default)]
pub struct InMemoryLoginCodeRepository {
    codes: Mutex<Vec<LoginCode>>,
}

impl InMemoryLoginCodeRepository {
    fn lock(&self) -> MutexGuard<'_, Vec<LoginCode>> {
        self.codes.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl LoginCodeRepository for InMemoryLoginCodeRepository {
    async fn create(&self, code: &LoginCode) -> Result<(), DomainError> {
        self.lock().push(code.clone());
        Ok(())
    }

    async fn update(&self, code: &LoginCode) -> Result<(), DomainError> {
        let mut codes = self.lock();
        let stored = codes
            .iter_mut()
            .find(|stored| stored.id() == code.id())
            .ok_or_else(|| DomainError::not_found("login code"))?;
        *stored = code.clone();
        Ok(())
    }

    async fn find_by_code(
        &self,
        kind: CodeKind,
        code: &str,
    ) -> Result<Option<LoginCode>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .rev()
            .find(|stored| stored.kind() == kind && stored.code() == code)
            .cloned())
    }

    async fn list_for(
        &self,
        user_id: UserId,
        kind: CodeKind,
    ) -> Result<Vec<LoginCode>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .filter(|stored| stored.user_id() == user_id && stored.kind() == kind)
            .cloned()
            .collect())
    }

    async fn delete_for(&self, user_id: UserId, kind: CodeKind) -> Result<(), DomainError> {
        self.lock()
            .retain(|stored| !(stored.user_id() == user_id && stored.kind() == kind));
        Ok(())
    }
}

/// Run the [`LoginCodeRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_contract(build: impl Fn() -> Arc<dyn LoginCodeRepository>) {
    let repository = build();
    let user = UserId::new();
    let code = LoginCode::new(
        user,
        CodeKind::EmailOtp,
        "123456".to_owned(),
        "2026-12-15T11:00:00Z".parse().expect("valid instant"),
    )
    .expect("valid code");
    repository.create(&code).await.expect("create");
    assert_eq!(
        repository
            .find_by_code(CodeKind::EmailOtp, "123456")
            .await
            .expect("lookup"),
        Some(code.clone())
    );

    let mut spent = code.clone();
    spent.mark_used();
    repository.update(&spent).await.expect("update");
    assert_eq_spent(
        repository
            .find_by_code(CodeKind::EmailOtp, "123456")
            .await
            .expect("lookup"),
    );

    assert_eq!(
        repository
            .list_for(user, CodeKind::EmailOtp)
            .await
            .expect("list")
            .len(),
        1
    );
    repository
        .delete_for(user, CodeKind::EmailOtp)
        .await
        .expect("delete");
    assert_eq!(
        repository
            .list_for(user, CodeKind::EmailOtp)
            .await
            .expect("list"),
        Vec::new()
    );
}

fn assert_eq_spent(found: Option<LoginCode>) {
    let found = found.expect("still present");
    assert!(found.is_used());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_valid_until_expiry_and_until_spent() {
        let now: jiff::Timestamp = "2026-12-15T10:00:00Z".parse().expect("valid");
        let expiry: jiff::Timestamp = "2026-12-15T10:10:00Z".parse().expect("valid");
        let mut code = LoginCode::new(
            UserId::new(),
            CodeKind::PasswordReset,
            "abc".to_owned(),
            expiry,
        )
        .expect("valid");
        assert!(code.is_valid(now));
        assert!(!code.is_valid(expiry));
        code.mark_used();
        assert!(!code.is_valid(now));
    }
}
