//! Asynchronous tasks, their queue ordering, and bulk operations.

use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

macro_rules! identifier {
    ($($(#[$meta:meta])* $name:ident),* $(,)?) => {
        $(
            $(#[$meta])*
            #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
            pub struct $name(Uuid);

            impl $name {
                /// Generate a fresh identifier.
                #[must_use]
                pub fn new() -> Self {
                    Self(Uuid::now_v7())
                }

                /// Wrap an existing UUID.
                #[must_use]
                pub fn from_uuid(value: Uuid) -> Self {
                    Self(value)
                }

                /// The underlying UUID.
                #[must_use]
                pub fn as_uuid(&self) -> Uuid {
                    self.0
                }
            }

            impl Default for $name {
                fn default() -> Self {
                    Self::new()
                }
            }

            impl fmt::Display for $name {
                fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                    write!(formatter, "{}", self.0)
                }
            }

            impl FromStr for $name {
                type Err = DomainError;

                fn from_str(text: &str) -> Result<Self, Self::Err> {
                    Uuid::parse_str(text).map(Self).map_err(|_| {
                        DomainError::validation(stringify!($name), "not a uuid")
                    })
                }
            }

            impl serde::Serialize for $name {
                fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                    self.0.serialize(serializer)
                }
            }

            impl<'de> serde::Deserialize<'de> for $name {
                fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                    Uuid::deserialize(deserializer).map(Self)
                }
            }
        )*
    };
}

identifier! {
    /// Identifier of a task.
    TaskId,
    /// Identifier of an audit log entry.
    AuditLogId,
    /// Identifier of a monitoring sample.
    MonitoringSampleId,
    /// Identifier of a system alert.
    AlertId,
    /// Identifier of an activity log record.
    ActivityId,
    /// Identifier of a webhook configuration.
    WebhookId,
    /// Identifier of a webhook delivery attempt.
    WebhookDeliveryId,
}

/// What kind of long-running operation a task performs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskType {
    /// Provision a new server on its node.
    Provision,
    /// Create a template from a server.
    TemplateCreate,
    /// Download a template onto the nodes.
    TemplateDownload,
    /// Download an ISO.
    IsoDownload,
    /// Create a backup.
    Backup,
    /// Restore a backup.
    Restore,
    /// Reinstall a server's OS.
    Rebuild,
    /// Clone a server.
    Clone,
    /// Resize a server.
    Resize,
    /// Migrate a server.
    Migrate,
    /// Enable or disable rescue mode.
    Rescue,
    /// Create, resize, delete, attach, or detach a volume.
    Volume,
    /// Attach an ISO to a server.
    IsoAttach,
    /// Import instances from another platform.
    Import,
    /// Convert a disk image.
    Convert,
    /// Execute a recipe.
    Recipe,
    /// Install a control panel or application.
    Install,
    /// Apply a firewall rule set to a server.
    FirewallApply,
}

impl TaskType {
    /// Every type, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 18] {
        [
            Self::Provision,
            Self::TemplateCreate,
            Self::TemplateDownload,
            Self::IsoDownload,
            Self::Backup,
            Self::Restore,
            Self::Rebuild,
            Self::Clone,
            Self::Resize,
            Self::Migrate,
            Self::Rescue,
            Self::Volume,
            Self::IsoAttach,
            Self::Import,
            Self::Convert,
            Self::Recipe,
            Self::Install,
            Self::FirewallApply,
        ]
    }

    /// The wire form of the type.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Provision => "provision",
            Self::TemplateCreate => "template_create",
            Self::TemplateDownload => "template_download",
            Self::IsoDownload => "iso_download",
            Self::Backup => "backup",
            Self::Restore => "restore",
            Self::Rebuild => "rebuild",
            Self::Clone => "clone",
            Self::Resize => "resize",
            Self::Migrate => "migrate",
            Self::Rescue => "rescue",
            Self::Volume => "volume",
            Self::IsoAttach => "iso_attach",
            Self::Import => "import",
            Self::Convert => "convert",
            Self::Recipe => "recipe",
            Self::Install => "install",
            Self::FirewallApply => "firewall_apply",
        }
    }

    /// Whether the underlying operation can be stopped mid-flight.
    #[must_use]
    pub fn is_cancellable(&self) -> bool {
        matches!(
            self,
            Self::TemplateCreate
                | Self::TemplateDownload
                | Self::IsoDownload
                | Self::Import
                | Self::Recipe
                | Self::Install
        )
    }
}

impl fmt::Display for TaskType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for TaskType {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        for task_type in Self::all() {
            if task_type.as_str() == text {
                return Ok(task_type);
            }
        }

        Err(DomainError::validation(
            "task_type",
            format!("unknown task type `{text}`"),
        ))
    }
}

/// The subject a task acts on; tasks serialize per subject.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum TaskSubject {
    /// A server instance.
    Server(ServerId),
    /// A node.
    Node(leaf_kernel::id::NodeId),
    /// A template.
    Template(Uuid),
    /// A media asset.
    Media(Uuid),
    /// A storage volume.
    Volume(Uuid),
    /// The panel itself.
    Panel,
}

/// Where a task stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    /// Waiting to start.
    Queued,
    /// Running now.
    Running,
    /// Completed successfully.
    Succeeded,
    /// Failed with an error.
    Failed,
    /// Cancelled before completion.
    Cancelled,
}

impl TaskStatus {
    /// Every status, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 5] {
        [
            Self::Queued,
            Self::Running,
            Self::Succeeded,
            Self::Failed,
            Self::Cancelled,
        ]
    }

    /// The wire form of the status.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    /// Whether the task is still pending work.
    #[must_use]
    pub fn is_active(&self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }
}

impl fmt::Display for TaskStatus {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for TaskStatus {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        for status in Self::all() {
            if status.as_str() == text {
                return Ok(status);
            }
        }

        Err(DomainError::validation(
            "status",
            format!("unknown task status `{text}`"),
        ))
    }
}

/// A unit of asynchronous work with progress and a result or error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    id: TaskId,
    kind: TaskType,
    subject: TaskSubject,
    actor: Option<UserId>,
    status: TaskStatus,
    progress: u8,
    result: Option<serde_json::Value>,
    error: Option<String>,
    created_at: jiff::Timestamp,
    started_at: Option<jiff::Timestamp>,
    finished_at: Option<jiff::Timestamp>,
}

impl Task {
    /// Queue a task.
    #[must_use]
    pub fn queued(
        id: TaskId,
        task_type: TaskType,
        subject: TaskSubject,
        actor: Option<UserId>,
        created_at: jiff::Timestamp,
    ) -> Self {
        Self {
            id,
            kind: task_type,
            subject,
            actor,
            status: TaskStatus::Queued,
            progress: 0,
            result: None,
            error: None,
            created_at,
            started_at: None,
            finished_at: None,
        }
    }

    /// The task identifier.
    #[must_use]
    pub fn id(&self) -> TaskId {
        self.id
    }

    /// The task type.
    #[must_use]
    pub fn task_type(&self) -> TaskType {
        self.kind
    }

    /// The subject the task acts on.
    #[must_use]
    pub fn subject(&self) -> TaskSubject {
        self.subject
    }

    /// The user who initiated the task, or `None` for system work.
    #[must_use]
    pub fn actor(&self) -> Option<UserId> {
        self.actor
    }

    /// The current status.
    #[must_use]
    pub fn status(&self) -> TaskStatus {
        self.status
    }

    /// Progress percentage from 0 to 100.
    #[must_use]
    pub fn progress(&self) -> u8 {
        self.progress
    }

    /// The result payload once succeeded.
    #[must_use]
    pub fn result(&self) -> Option<&serde_json::Value> {
        self.result.as_ref()
    }

    /// The error text once failed.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// When the task was queued.
    #[must_use]
    pub fn created_at(&self) -> jiff::Timestamp {
        self.created_at
    }

    /// When the task started running.
    #[must_use]
    pub fn started_at(&self) -> Option<jiff::Timestamp> {
        self.started_at
    }

    /// When the task finished.
    #[must_use]
    pub fn finished_at(&self) -> Option<jiff::Timestamp> {
        self.finished_at
    }

    /// Start a queued task.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the task is not queued.
    pub fn start(&mut self, at: jiff::Timestamp) -> Result<(), DomainError> {
        if self.status != TaskStatus::Queued {
            return Err(DomainError::conflict("only a queued task can start"));
        }
        self.status = TaskStatus::Running;
        self.started_at = Some(at);
        Ok(())
    }

    /// Record progress.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the task is not running.
    pub fn report_progress(&mut self, percent: u8) -> Result<(), DomainError> {
        if self.status != TaskStatus::Running {
            return Err(DomainError::conflict(
                "only a running task reports progress",
            ));
        }
        self.progress = percent.min(100);
        Ok(())
    }

    /// Complete the task with a result.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the task is not running.
    pub fn succeed(
        &mut self,
        result: serde_json::Value,
        at: jiff::Timestamp,
    ) -> Result<(), DomainError> {
        if self.status != TaskStatus::Running {
            return Err(DomainError::conflict("only a running task can succeed"));
        }
        self.status = TaskStatus::Succeeded;
        self.progress = 100;
        self.result = Some(result);
        self.finished_at = Some(at);
        Ok(())
    }

    /// Fail the task with an error text.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the task is not running.
    pub fn fail(
        &mut self,
        error: impl Into<String>,
        at: jiff::Timestamp,
    ) -> Result<(), DomainError> {
        if self.status != TaskStatus::Running {
            return Err(DomainError::conflict("only a running task can fail"));
        }
        self.status = TaskStatus::Failed;
        self.error = Some(error.into());
        self.finished_at = Some(at);
        Ok(())
    }

    /// Cancel the task.
    ///
    /// A queued or running task can be cancelled only when its operation
    /// supports stopping; otherwise the request is refused.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the task is already finished or
    /// its operation cannot be stopped.
    pub fn cancel(&mut self, at: jiff::Timestamp) -> Result<(), DomainError> {
        if !self.status.is_active() {
            return Err(DomainError::conflict("the task has already finished"));
        }
        if !self.kind.is_cancellable() {
            return Err(DomainError::conflict(
                "the operation cannot be cancelled once started",
            ));
        }
        self.status = TaskStatus::Cancelled;
        self.finished_at = Some(at);
        Ok(())
    }
}

/// A bulk operation an administrator applies to several servers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BulkAction {
    /// Power on.
    Start,
    /// Power off gracefully.
    Stop,
    /// Reboot.
    Restart,
    /// Power off immediately.
    Poweroff,
    /// Suspend the server.
    Suspend,
    /// Unsuspend the server.
    Unsuspend,
    /// Delete the server.
    Delete,
    /// Apply a firewall rule set.
    FirewallApply,
}

impl BulkAction {
    /// Every action, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 8] {
        [
            Self::Start,
            Self::Stop,
            Self::Restart,
            Self::Poweroff,
            Self::Suspend,
            Self::Unsuspend,
            Self::Delete,
            Self::FirewallApply,
        ]
    }

    /// The wire form of the action.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
            Self::Poweroff => "poweroff",
            Self::Suspend => "suspend",
            Self::Unsuspend => "unsuspend",
            Self::Delete => "delete",
            Self::FirewallApply => "firewall_apply",
        }
    }
}

/// The outcome of a bulk operation per server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BulkOperationReport {
    /// The action applied.
    pub action: BulkAction,
    /// One task per server that was accepted.
    pub tasks: Vec<(ServerId, TaskId)>,
    /// Per-server failures, with reasons.
    pub failures: Vec<(ServerId, String)>,
}

impl BulkOperationReport {
    /// Start an empty report.
    #[must_use]
    pub fn new(action: BulkAction) -> Self {
        Self {
            action,
            tasks: Vec::new(),
            failures: Vec::new(),
        }
    }

    /// Record a task created for a server.
    pub fn record_task(&mut self, server_id: ServerId, task_id: TaskId) {
        self.tasks.push((server_id, task_id));
    }

    /// Record a server that could not be started.
    pub fn record_failure(&mut self, server_id: ServerId, reason: impl Into<String>) {
        self.failures.push((server_id, reason.into()));
    }

    /// Whether every server succeeded.
    #[must_use]
    pub fn all_succeeded(&self) -> bool {
        self.failures.is_empty()
    }

    /// The servers that were accepted.
    #[must_use]
    pub fn succeeded_servers(&self) -> Vec<ServerId> {
        self.tasks.iter().map(|(server, _)| *server).collect()
    }
}

/// A task list filter used by visibility queries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TaskFilter {
    /// Only tasks of this type.
    pub task_type: Option<TaskType>,
    /// Only tasks on this subject.
    pub subject: Option<TaskSubject>,
    /// Only tasks in this status.
    pub status: Option<TaskStatus>,
    /// Only tasks this actor initiated.
    pub actor: Option<UserId>,
}

impl TaskFilter {
    /// Whether a task matches the filter.
    #[must_use]
    pub fn matches(&self, task: &Task) -> bool {
        self.task_type.is_none_or(|kind| task.task_type() == kind)
            && self.subject.is_none_or(|subject| task.subject() == subject)
            && self.status.is_none_or(|status| task.status() == status)
            && self.actor.is_none_or(|actor| task.actor() == Some(actor))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(second: i64) -> jiff::Timestamp {
        jiff::Timestamp::from_second(second).expect("valid instant")
    }

    fn task(task_type: TaskType) -> Task {
        Task::queued(
            TaskId::new(),
            task_type,
            TaskSubject::Server(ServerId::new()),
            Some(UserId::new()),
            at(1),
        )
    }

    #[test]
    fn task_runs_to_success_with_progress_and_result() {
        let mut task = task(TaskType::Rebuild);
        task.start(at(2)).expect("start");
        task.report_progress(50).expect("progress");
        assert_eq!(task.progress(), 50);
        task.succeed(serde_json::json!({"ok": true}), at(3))
            .expect("succeed");

        assert_eq!(task.status(), TaskStatus::Succeeded);
        assert_eq!(task.progress(), 100);
        assert_eq!(task.result(), Some(&serde_json::json!({"ok": true})));
        assert_eq!(task.finished_at(), Some(at(3)));
    }

    #[test]
    fn task_failure_records_the_error() {
        let mut task = task(TaskType::Backup);
        task.start(at(2)).expect("start");
        task.fail("disk full", at(3)).expect("fail");

        assert_eq!(task.status(), TaskStatus::Failed);
        assert_eq!(task.error(), Some("disk full"));
    }

    #[test]
    fn queued_task_cancels_and_never_starts() {
        let mut task = task(TaskType::IsoDownload);
        task.cancel(at(2)).expect("cancel queued");

        assert_eq!(task.status(), TaskStatus::Cancelled);
        let error = task.start(at(3)).expect_err("cancelled tasks never start");
        assert!(matches!(error, DomainError::Conflict(_)));
    }

    #[test]
    fn uncancellable_task_refuses_cancel() {
        let mut task = task(TaskType::Migrate);
        task.start(at(2)).expect("start");

        let error = task.cancel(at(3)).expect_err("cannot be stopped");
        assert!(matches!(error, DomainError::Conflict(_)));
        assert_eq!(task.status(), TaskStatus::Running);
    }

    #[test]
    fn finished_task_cannot_be_cancelled() {
        let mut task = task(TaskType::Backup);
        task.start(at(2)).expect("start");
        task.succeed(serde_json::json!({}), at(3)).expect("succeed");

        assert!(matches!(task.cancel(at(4)), Err(DomainError::Conflict(_))));
    }

    #[test]
    fn filter_selects_by_actor_type_subject_and_status() {
        let owner = UserId::new();
        let server = ServerId::new();
        let matching = Task::queued(
            TaskId::new(),
            TaskType::Backup,
            TaskSubject::Server(server),
            Some(owner),
            at(1),
        );
        let other = Task::queued(
            TaskId::new(),
            TaskType::Clone,
            TaskSubject::Server(ServerId::new()),
            Some(UserId::new()),
            at(1),
        );

        let filter = TaskFilter {
            task_type: Some(TaskType::Backup),
            subject: Some(TaskSubject::Server(server)),
            status: Some(TaskStatus::Queued),
            actor: Some(owner),
        };

        assert!(filter.matches(&matching));
        assert!(!filter.matches(&other));
    }

    #[test]
    fn bulk_report_separates_successes_and_failures() {
        let mut report = BulkOperationReport::new(BulkAction::Start);
        let first = ServerId::new();
        report.record_task(first, TaskId::new());
        let second = ServerId::new();
        report.record_failure(second, "node offline");

        assert_eq!(report.succeeded_servers(), vec![first]);
        assert_eq!(report.failures.len(), 1);
        assert!(!report.all_succeeded());
    }

    #[test]
    fn task_type_and_status_round_trip() {
        for task_type in TaskType::all() {
            assert_eq!(
                TaskType::from_str(task_type.as_str()).expect("known"),
                task_type
            );
        }
        for status in TaskStatus::all() {
            assert_eq!(
                TaskStatus::from_str(status.as_str()).expect("known"),
                status
            );
        }
        assert!(TaskType::from_str("nope").is_err());
        assert!(TaskStatus::from_str("paused").is_err());
    }
}
