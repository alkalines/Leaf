//! Power actions and the record they leave behind.

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};
use serde::{Deserialize, Serialize};

/// The power operations a user can request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerAction {
    /// Power on.
    Start,
    /// Power off, waiting for the instance to shut down.
    Stop,
    /// Reboot.
    Restart,
    /// Power off immediately.
    Kill,
}

impl PowerAction {
    /// Every action, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 4] {
        [Self::Start, Self::Stop, Self::Restart, Self::Kill]
    }

    /// The wire form of the action.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
            Self::Kill => "kill",
        }
    }
}

/// How a requested power action ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerActionStatus {
    /// Accepted and handed to the worker.
    Requested,
    /// The node applied it.
    Completed,
    /// The node refused it or was unreachable.
    Failed,
}

/// The history entry a power request leaves on a server.
///
/// The record is created when the request is accepted and completed or failed
/// later, which is why the outcome is a field rather than the record's absence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerActionRecord {
    server_id: ServerId,
    requested_by: UserId,
    action: PowerAction,
    status: PowerActionStatus,
    error: Option<String>,
}

impl PowerActionRecord {
    /// Record an accepted request.
    #[must_use]
    pub fn requested(server_id: ServerId, requested_by: UserId, action: PowerAction) -> Self {
        Self {
            server_id,
            requested_by,
            action,
            status: PowerActionStatus::Requested,
            error: None,
        }
    }

    /// The server the action applies to.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.server_id
    }

    /// The user who asked for it.
    #[must_use]
    pub fn requested_by(&self) -> UserId {
        self.requested_by
    }

    /// What was asked.
    #[must_use]
    pub fn action(&self) -> PowerAction {
        self.action
    }

    /// Where the action stands.
    #[must_use]
    pub fn status(&self) -> PowerActionStatus {
        self.status
    }

    /// Why it failed, while the status is [`PowerActionStatus::Failed`].
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Mark the action as applied.
    pub fn complete(&mut self) {
        self.status = PowerActionStatus::Completed;
        self.error = None;
    }

    /// Mark the action as failed with the reason.
    pub fn fail(&mut self, reason: impl Into<String>) {
        self.status = PowerActionStatus::Failed;
        self.error = Some(reason.into());
    }

    /// Reject a request that never reached a node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the reason is blank, because a
    /// failure without a reason cannot be diagnosed later.
    pub fn rejected(
        server_id: ServerId,
        requested_by: UserId,
        action: PowerAction,
        reason: impl Into<String>,
    ) -> Result<Self, DomainError> {
        let reason = reason.into();

        if reason.trim().is_empty() {
            return Err(DomainError::validation("error", "blank"));
        }

        Ok(Self {
            server_id,
            requested_by,
            action,
            status: PowerActionStatus::Failed,
            error: Some(reason),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_has_a_wire_form() {
        let forms: Vec<&str> = PowerAction::all().iter().map(PowerAction::as_str).collect();

        assert_eq!(forms, ["start", "stop", "restart", "kill"]);
    }

    #[test]
    fn request_starts_pending_without_an_error() {
        let record =
            PowerActionRecord::requested(ServerId::new(), UserId::new(), PowerAction::Restart);

        assert_eq!(record.status(), PowerActionStatus::Requested);
        assert_eq!(record.error(), None);
        assert_eq!(record.action(), PowerAction::Restart);
    }

    #[test]
    fn completing_clears_a_previous_error() {
        let mut record =
            PowerActionRecord::requested(ServerId::new(), UserId::new(), PowerAction::Start);
        record.fail("agent timeout");

        record.complete();

        assert_eq!(record.status(), PowerActionStatus::Completed);
        assert_eq!(record.error(), None);
    }

    #[test]
    fn failing_keeps_the_reason() {
        let mut record =
            PowerActionRecord::requested(ServerId::new(), UserId::new(), PowerAction::Kill);

        record.fail("node offline");

        assert_eq!(record.status(), PowerActionStatus::Failed);
        assert_eq!(record.error(), Some("node offline"));
    }

    #[test]
    fn a_rejection_needs_a_reason() {
        let error =
            PowerActionRecord::rejected(ServerId::new(), UserId::new(), PowerAction::Stop, "  ")
                .expect_err("a blank reason cannot be recorded");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "error"),
            "{error}"
        );
    }
}
