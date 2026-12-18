//! Task records for server provisioning and lifecycle operations.
//!
//! Every long operation queues a task before it reaches the node, reports
//! progress while it runs, and closes the task with the outcome.

use domain_operations::{
    Task, TaskFilter, TaskId, TaskRepository, TaskStatus, TaskSubject, TaskType,
};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;

/// Queue a task for a server operation.
pub(crate) async fn queue(
    tasks: &dyn TaskRepository,
    clock: &dyn Clock,
    task_type: TaskType,
    subject: TaskSubject,
    actor: Option<UserId>,
) -> Result<Task, DomainError> {
    let task = Task::queued(TaskId::new(), task_type, subject, actor, clock.now());
    tasks.create(&task).await?;
    Ok(task)
}

/// Start the active task for a server operation, creating one when the
/// operation was queued before task tracking existed.
pub(crate) async fn start(
    tasks: &dyn TaskRepository,
    clock: &dyn Clock,
    task_type: TaskType,
    subject: TaskSubject,
    actor: Option<UserId>,
) -> Result<Task, DomainError> {
    if let Some(mut task) = active(tasks, task_type, subject).await? {
        if task.status() == TaskStatus::Queued {
            task.start(clock.now())?;
            tasks.update(&task).await?;
        }
        return Ok(task);
    }
    let mut task = Task::queued(TaskId::new(), task_type, subject, actor, clock.now());
    tasks.create(&task).await?;
    task.start(clock.now())?;
    tasks.update(&task).await?;
    Ok(task)
}

/// Record progress on the active task for a server operation.
pub(crate) async fn report_progress(
    tasks: &dyn TaskRepository,
    clock: &dyn Clock,
    task_type: TaskType,
    subject: TaskSubject,
    percent: u8,
) -> Result<(), DomainError> {
    let Some(mut task) = active(tasks, task_type, subject).await? else {
        return Ok(());
    };
    let now = clock.now();
    if task.status() == TaskStatus::Queued {
        task.start(now)?;
    }
    task.report_progress(percent)?;
    tasks.update(&task).await
}

/// Close the active task for a server operation with its outcome.
pub(crate) async fn finish(
    tasks: &dyn TaskRepository,
    clock: &dyn Clock,
    task_type: TaskType,
    subject: TaskSubject,
    outcome: Result<serde_json::Value, String>,
) -> Result<(), DomainError> {
    let Some(mut task) = active(tasks, task_type, subject).await? else {
        return Ok(());
    };
    let now = clock.now();
    if task.status() == TaskStatus::Queued {
        task.start(now)?;
    }
    match outcome {
        Ok(result) => task.succeed(result, now)?,
        Err(error) => task.fail(error, now)?,
    }
    tasks.update(&task).await
}

async fn active(
    tasks: &dyn TaskRepository,
    task_type: TaskType,
    subject: TaskSubject,
) -> Result<Option<Task>, DomainError> {
    let filter = TaskFilter {
        task_type: Some(task_type),
        subject: Some(subject),
        status: None,
        actor: None,
    };
    Ok(tasks
        .list(&filter)
        .await?
        .into_iter()
        .rev()
        .find(|task| task.status().is_active()))
}
