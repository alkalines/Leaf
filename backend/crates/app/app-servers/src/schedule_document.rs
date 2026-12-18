//! Portable schedule documents for import and export.

use domain_servers::PowerAction;
use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// The version of the portable schedule document format.
pub const SCHEDULE_DOCUMENT_VERSION: u32 = 1;

/// The largest schedule document accepted from a URL, in bytes.
pub const MAX_SCHEDULE_DOCUMENT_BYTES: usize = 256 * 1024;

/// A schedule and its tasks in a portable form, without ids or timestamps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScheduleDocument {
    /// The document format version.
    pub version: u32,
    /// The display name.
    pub name: String,
    /// The cron minute field.
    pub minute: String,
    /// The cron hour field.
    pub hour: String,
    /// The cron day-of-month field.
    pub day_of_month: String,
    /// The cron month field.
    pub month: String,
    /// The cron day-of-week field.
    pub day_of_week: String,
    /// The IANA time zone name.
    pub timezone: String,
    /// Whether the schedule runs at its next run time.
    pub active: bool,
    /// Whether the schedule skips when the server is not online.
    pub online_only: bool,
    /// The tasks in sequence order.
    pub tasks: Vec<ScheduleTaskDocument>,
}

/// One task in a portable schedule document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScheduleTaskDocument {
    /// The task action.
    pub action: String,
    /// The action payload.
    pub payload: String,
    /// Seconds to wait after the schedule starts, from 0 to 900.
    pub offset: u32,
    /// Whether the task waits for the server's queue.
    pub queued: bool,
    /// Whether a failure lets the next task run.
    pub continue_on_failure: bool,
}

/// Validate one task's action and payload before it is stored.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] for an action outside the built-in set
/// or a payload the action cannot run.
pub(crate) fn validate_task(action: &str, payload: &str) -> Result<(), DomainError> {
    match action.trim() {
        "power" => {
            let payload = payload.trim();
            if PowerAction::all()
                .iter()
                .any(|candidate| candidate.as_str() == payload)
            {
                Ok(())
            } else {
                Err(DomainError::validation(
                    "tasks",
                    format!(
                        "power payload must be one of start, stop, restart, or kill, got `{payload}`"
                    ),
                ))
            }
        }
        "command" => {
            if payload.trim().is_empty() {
                Err(DomainError::validation(
                    "tasks",
                    "command payload must not be blank",
                ))
            } else {
                Ok(())
            }
        }
        "delete_files" => {
            if payload.trim().is_empty() {
                Err(DomainError::validation(
                    "tasks",
                    "delete_files payload must not be blank",
                ))
            } else {
                Ok(())
            }
        }
        "backup" => Ok(()),
        other => Err(DomainError::validation(
            "tasks",
            format!("unknown task action `{other}`"),
        )),
    }
}

/// Prefix a task validation error with its 1-based position.
pub(crate) fn task_error(index: usize, error: DomainError) -> DomainError {
    match error {
        DomainError::Validation {
            field: "tasks",
            reason,
        } => DomainError::validation("tasks", format!("task {}: {reason}", index + 1)),
        DomainError::Validation { field, reason } => {
            DomainError::validation("tasks", format!("task {}: {field}: {reason}", index + 1))
        }
        other => other,
    }
}
