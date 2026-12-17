//! The email-change activity log port, used for throttling.

use async_trait::async_trait;
use jiff::Timestamp;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;

/// Records email changes so the panel can throttle them.
#[async_trait]
pub trait EmailChangeLog: Send + Sync {
    /// How many changes `user_id` made at or after `since`.
    async fn count_since(&self, user_id: UserId, since: Timestamp) -> Result<u64, DomainError>;

    /// Record a completed change.
    async fn record(
        &self,
        user_id: UserId,
        old_email: &str,
        new_email: &str,
        at: Timestamp,
    ) -> Result<(), DomainError>;
}

/// An in-memory log for tests and for the default wiring.
#[derive(Debug, Default)]
pub struct InMemoryEmailChangeLog {
    entries: std::sync::Mutex<Vec<(UserId, Timestamp)>>,
}

#[async_trait]
impl EmailChangeLog for InMemoryEmailChangeLog {
    async fn count_since(&self, user_id: UserId, since: Timestamp) -> Result<u64, DomainError> {
        let entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        Ok(u64::try_from(
            entries
                .iter()
                .filter(|(id, at)| *id == user_id && *at >= since)
                .count(),
        )
        .unwrap_or(u64::MAX))
    }

    async fn record(
        &self,
        user_id: UserId,
        _old_email: &str,
        _new_email: &str,
        at: Timestamp,
    ) -> Result<(), DomainError> {
        self.entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push((user_id, at));
        Ok(())
    }
}
