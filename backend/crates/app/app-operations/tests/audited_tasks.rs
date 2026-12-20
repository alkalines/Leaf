//! Task lifecycle audit tests.

use std::sync::Arc;

use app_operations::AuditedTaskRepository;
use domain_audit::{AuditEvent, AuditOutcome, AuditQuery, AuditScope, SubjectType};
use domain_operations::fakes::InMemoryTaskRepository;
use domain_operations::{Task, TaskId, TaskRepository, TaskSubject, TaskType};
use leaf_kernel::clock::SystemClock;
use leaf_kernel::id::ServerId;

fn repository(
    tasks: Arc<InMemoryTaskRepository>,
) -> (AuditedTaskRepository, domain_audit::AuditContract, ServerId) {
    let contract = domain_audit::fakes::in_memory_contract();
    let server = ServerId::new();
    let repository =
        AuditedTaskRepository::new(tasks, contract.sink.clone(), Arc::new(SystemClock));
    (repository, contract, server)
}

async fn entries(contract: &domain_audit::AuditContract) -> Vec<domain_audit::AuditEntry> {
    contract
        .repository
        .query(
            &AuditQuery::new(),
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("queries audit entries")
        .into_entries()
}

#[tokio::test]
async fn task_lifecycle_transitions_are_audited() {
    let tasks = Arc::new(InMemoryTaskRepository::default());
    let (repository, contract, server) = repository(tasks);
    let task = Task::queued(
        TaskId::new(),
        TaskType::Backup,
        TaskSubject::Server(server),
        None,
        jiff::Timestamp::from_second(10).expect("valid timestamp"),
    );
    repository.create(&task).await.expect("queues task");
    let mut running = task.clone();
    running
        .start(jiff::Timestamp::from_second(11).expect("valid timestamp"))
        .expect("starts task");
    repository.update(&running).await.expect("updates task");
    let mut succeeded = running.clone();
    succeeded
        .succeed(
            serde_json::json!({ "backup": "done" }),
            jiff::Timestamp::from_second(12).expect("valid timestamp"),
        )
        .expect("succeeds task");
    repository.update(&succeeded).await.expect("updates task");

    let entries = entries(&contract).await;
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[2].event(), AuditEvent::TaskQueued);
    assert_eq!(entries[1].event(), AuditEvent::TaskStarted);
    assert_eq!(entries[0].event(), AuditEvent::TaskSucceeded);
    assert_eq!(entries[0].outcome(), AuditOutcome::Success);
    assert_eq!(entries[0].server_id(), Some(server));
    assert!(entries[0].subjects().iter().any(
        |subject| subject.kind() == SubjectType::Task && subject.id() == task.id().to_string()
    ));
}

#[tokio::test]
async fn task_failure_and_cancellation_are_audited() {
    let tasks = Arc::new(InMemoryTaskRepository::default());
    let (repository, contract, server) = repository(tasks);
    let task = Task::queued(
        TaskId::new(),
        TaskType::Install,
        TaskSubject::Server(server),
        None,
        jiff::Timestamp::from_second(10).expect("valid timestamp"),
    );
    repository.create(&task).await.expect("queues task");
    let mut failed = task;
    failed
        .start(jiff::Timestamp::from_second(11).expect("valid timestamp"))
        .expect("starts task");
    repository.update(&failed).await.expect("updates task");
    failed
        .fail(
            "node unreachable",
            jiff::Timestamp::from_second(12).expect("valid timestamp"),
        )
        .expect("fails task");
    repository.update(&failed).await.expect("updates task");
    let mut cancelled = Task::queued(
        TaskId::new(),
        TaskType::Recipe,
        TaskSubject::Server(server),
        None,
        jiff::Timestamp::from_second(13).expect("valid timestamp"),
    );
    repository.create(&cancelled).await.expect("queues task");
    cancelled
        .cancel(jiff::Timestamp::from_second(14).expect("valid timestamp"))
        .expect("cancels task");
    repository.update(&cancelled).await.expect("updates task");

    let entries = entries(&contract).await;
    assert_eq!(entries.len(), 5);
    assert_eq!(entries[0].event(), AuditEvent::TaskCancelled);
    assert_eq!(entries[2].event(), AuditEvent::TaskFailed);
    assert_eq!(entries[2].outcome(), AuditOutcome::Failure);
    assert_eq!(entries[2].properties()["error"], "node unreachable");
}

#[tokio::test]
async fn progress_updates_do_not_create_audit_entries() {
    let tasks = Arc::new(InMemoryTaskRepository::default());
    let (repository, contract, server) = repository(tasks);
    let task = Task::queued(
        TaskId::new(),
        TaskType::Install,
        TaskSubject::Server(server),
        None,
        jiff::Timestamp::from_second(10).expect("valid timestamp"),
    );
    repository.create(&task).await.expect("queues task");
    let mut running = task;
    running
        .start(jiff::Timestamp::from_second(11).expect("valid timestamp"))
        .expect("starts task");
    repository.update(&running).await.expect("updates task");
    running.report_progress(40).expect("reports progress");
    repository.update(&running).await.expect("updates task");

    let entries = entries(&contract).await;
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[1].event(), AuditEvent::TaskQueued);
    assert_eq!(entries[0].event(), AuditEvent::TaskStarted);
}
