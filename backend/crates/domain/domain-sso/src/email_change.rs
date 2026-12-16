//! One email-change activity record, for throttling address changes.

use jiff::Timestamp;
use leaf_kernel::id::UserId;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A recorded email change. The auth service reads the recent count to
/// enforce its rolling-window limit; persistence keeps every record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmailChangeRecord {
    id: Uuid,
    user_id: UserId,
    old_email: String,
    new_email: String,
    changed_at: Timestamp,
}

impl EmailChangeRecord {
    /// Build a record.
    #[must_use]
    pub fn new(
        id: Uuid,
        user_id: UserId,
        old_email: impl Into<String>,
        new_email: impl Into<String>,
        changed_at: Timestamp,
    ) -> Self {
        Self {
            id,
            user_id,
            old_email: old_email.into(),
            new_email: new_email.into(),
            changed_at,
        }
    }

    /// The record identifier.
    #[must_use]
    pub fn id(&self) -> Uuid {
        self.id
    }

    /// The account that changed its address.
    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }

    /// The address before the change.
    #[must_use]
    pub fn old_email(&self) -> &str {
        &self.old_email
    }

    /// The address after the change.
    #[must_use]
    pub fn new_email(&self) -> &str {
        &self.new_email
    }

    /// When the change happened.
    #[must_use]
    pub fn changed_at(&self) -> Timestamp {
        self.changed_at
    }
}
