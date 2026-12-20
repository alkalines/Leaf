//! Audited task repository: records task lifecycle transitions in the audit ledger.

use std::sync::Arc;

use async_trait::async_trait;
use domain_audit::{
    Actor, AuditDraft, AuditEvent, AuditOutcome, AuditSink, AuditSubject, AuthMethod, SubjectType,
};
use domain_operations::{Task, TaskFilter, TaskId, TaskRepository, TaskStatus, TaskSubject};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use serde_json::json;

/// Wraps a [`TaskRepository`] and appends an audit entry for every lifecycle
/// transition.
pub struct AuditedTaskRepository {
    inner: Arc<dyn TaskRepository>,
    audit: Arc<dyn AuditSink>,
    clock: Arc<dyn Clock>,
}

impl AuditedTaskRepository {
    /// Build the decorator over the real repository, audit sink, and clock.
    #[must_use]
    pub fn new(
        inner: Arc<dyn TaskRepository>,
        audit: Arc<dyn AuditSink>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            inner,
            audit,
            clock,
        }
    }

    async fn record_transition(
        &self,
        task: &Task,
        event: AuditEvent,
        outcome: AuditOutcome,
        previous_status: Option<TaskStatus>,
    ) -> Result<(), DomainError> {
        let actor = match task.actor() {
            Some(user_id) => Actor::user(user_id, user_id.to_string(), None, AuthMethod::Session),
            None => Actor::system("worker", Some("task")),
        };
        let subject = AuditSubject::new(
            SubjectType::Task,
            task.id().to_string(),
            Some(task.task_type().as_str().to_owned()),
        )?;
        let mut properties = json!({
            "task_id": task.id().to_string(),
            "task_type": task.task_type().as_str(),
            "status": task.status().as_str(),
            "progress": task.progress(),
        });
        if let Some(previous) = previous_status {
            properties["previous_status"] = json!(previous.as_str());
        }
        if let Some(error) = task.error() {
            properties["error"] = json!(error);
        }
        if let Some(result) = task.result() {
            properties["result"] = result.clone();
        }
        let mut draft = AuditDraft::new(event, actor, self.clock.now())
            .with_outcome(outcome)
            .with_subject(subject)
            .with_properties(properties);
        match task.subject() {
            TaskSubject::Server(server_id) => {
                draft = draft
                    .with_server(server_id)
                    .with_subject(AuditSubject::server(server_id, None));
            }
            TaskSubject::Node(node_id) => {
                draft = draft
                    .with_node(node_id)
                    .with_subject(AuditSubject::node(node_id, None));
            }
            TaskSubject::Template(id) | TaskSubject::Media(id) | TaskSubject::Volume(id) => {
                let mut properties = draft.properties().clone();
                properties["subject"] = json!(id.to_string());
                draft = draft.with_properties(properties);
            }
            TaskSubject::Panel => {}
        }
        self.audit.append(&draft).await?;
        Ok(())
    }

    async fn record_status_change(
        &self,
        previous: TaskStatus,
        task: &Task,
    ) -> Result<(), DomainError> {
        let (event, outcome) = match task.status() {
            TaskStatus::Running => (AuditEvent::TaskStarted, AuditOutcome::Success),
            TaskStatus::Succeeded => (AuditEvent::TaskSucceeded, AuditOutcome::Success),
            TaskStatus::Failed => (AuditEvent::TaskFailed, AuditOutcome::Failure),
            TaskStatus::Cancelled => (AuditEvent::TaskCancelled, AuditOutcome::Success),
            TaskStatus::Queued => return Ok(()),
        };
        self.record_transition(task, event, outcome, Some(previous))
            .await
    }
}

#[async_trait]
impl TaskRepository for AuditedTaskRepository {
    async fn create(&self, task: &Task) -> Result<(), DomainError> {
        self.inner.create(task).await?;
        self.record_transition(task, AuditEvent::TaskQueued, AuditOutcome::Success, None)
            .await
    }

    async fn find_by_id(&self, id: TaskId) -> Result<Option<Task>, DomainError> {
        self.inner.find_by_id(id).await
    }

    async fn update(&self, task: &Task) -> Result<(), DomainError> {
        let previous = self.inner.find_by_id(task.id()).await?;
        self.inner.update(task).await?;
        if let Some(previous) = previous
            && previous.status() != task.status()
        {
            self.record_status_change(previous.status(), task).await?;
        }
        Ok(())
    }

    async fn list(&self, filter: &TaskFilter) -> Result<Vec<Task>, DomainError> {
        self.inner.list(filter).await
    }

    async fn next_queued_for(&self, subject: TaskSubject) -> Result<Option<Task>, DomainError> {
        self.inner.next_queued_for(subject).await
    }
}
