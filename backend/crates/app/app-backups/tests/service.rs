//! Backup use cases: restore, audit capture, and failure recording.

use std::sync::Arc;

use app_backups::{BackupService, NewBackupServer};
use domain_audit::{
    AuditContract, AuditEntry, AuditEvent, AuditOutcome, AuditQuery, AuditScope, SubjectType,
};
use domain_backups::fakes::{
    InMemoryBackupPlanRepository, InMemoryBackupRepository, InMemoryBackupServerRepository,
};
use domain_backups::{
    Backup, BackupId, BackupRepository, BackupServerId, BackupServerKind, BackupType,
};
use domain_servers::fakes::{FakeJobQueue, InMemoryServerRepository};
use domain_servers::job::{Job, JobQueue};
use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository, ServerSpec, ServerStatus};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, OrganizationId, ServerId, UserId};
use serde_json::json;

fn server_for(owner: ServerOwner) -> Server {
    let spec = ServerSpec::builder()
        .cores(2)
        .memory_mb(1024)
        .disk_gb(10)
        .image("images:alpine/3.22")
        .build()
        .expect("a valid spec");
    let mut server = Server::new(
        ServerId::new(),
        owner,
        NodeId::new(),
        "mine".to_owned(),
        ServerKind::Container,
        spec,
    )
    .expect("a valid server");
    server.set_provider_id(Some("fake-container".to_owned()));
    server.mark_running().expect("running");

    server
}

fn server() -> Server {
    server_for(ServerOwner::User(UserId::new()))
}

struct Fixture {
    service: BackupService,
    backups: Arc<InMemoryBackupRepository>,
    servers: Arc<InMemoryServerRepository>,
    jobs: Arc<FakeJobQueue>,
    tasks: Arc<domain_operations::fakes::InMemoryTaskRepository>,
    contract: AuditContract,
}

fn fixture() -> Fixture {
    let backups = Arc::new(InMemoryBackupRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let jobs = Arc::new(FakeJobQueue::default());
    let tasks = Arc::new(domain_operations::fakes::InMemoryTaskRepository::default());
    let destinations = Arc::new(InMemoryBackupServerRepository::default());
    let contract = domain_audit::fakes::in_memory_contract();
    let service = BackupService::new(
        destinations,
        Arc::new(InMemoryBackupPlanRepository::default()),
        backups.clone(),
        servers.clone(),
        jobs.clone(),
        tasks.clone(),
        contract.sink.clone(),
    );

    Fixture {
        service,
        backups,
        servers,
        jobs,
        tasks,
        contract,
    }
}

fn backup(server: ServerId, completed: bool) -> Backup {
    let mut backup = Backup::new(
        BackupId::new(),
        server,
        None,
        BackupServerId::new(),
        BackupType::Full,
        None,
        jiff::Timestamp::now(),
    );
    if completed {
        backup.mark_successful("/backups/a.tar".to_owned(), 1024);
    }

    backup
}

async fn audit_entries(contract: &AuditContract) -> Vec<AuditEntry> {
    contract
        .repository
        .query(
            &AuditQuery::new(),
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("audit query")
        .into_entries()
}

async fn create_destination(service: &BackupService) -> BackupServerId {
    service
        .create_destination(NewBackupServer {
            name: "local".to_owned(),
            kind: BackupServerKind::Local,
            bucket: String::new(),
            directory: "/backups".to_owned(),
            endpoint: None,
            credentials: None,
            nodes: Vec::new(),
        })
        .await
        .expect("destination")
        .id()
}

#[tokio::test]
async fn restoring_a_completed_backup_marks_the_server_and_queues_the_job() {
    use domain_operations::{TaskFilter, TaskRepository as _, TaskStatus, TaskSubject, TaskType};
    let fixture = fixture();
    let server = server();
    fixture.servers.create(&server).await.expect("stored");
    let backup = backup(server.id(), true);
    fixture.backups.create(&backup).await.expect("stored");
    let actor = UserId::new();

    fixture
        .service
        .restore(backup.id(), actor)
        .await
        .expect("the restore is accepted");

    let restoring = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup succeeds")
        .expect("the server is present");
    assert_eq!(restoring.status(), ServerStatus::RestoringBackup);
    assert_eq!(
        fixture.jobs.enqueued(),
        vec![Job::Restore {
            server_id: server.id(),
            backup_id: Some(backup.id().as_uuid()),
            archive: "/backups/a.tar".to_owned(),
        }]
    );
    let stored = fixture
        .backups
        .find_by_id(backup.id())
        .await
        .expect("lookup succeeds")
        .expect("the backup is present");
    assert_eq!(
        stored.status(),
        &domain_backups::BackupStatus::Successful,
        "the backup is marked restored only when the worker succeeds"
    );
    let tasks = fixture
        .tasks
        .list(&TaskFilter::default())
        .await
        .expect("tasks");
    assert_eq!(tasks.len(), 1, "the restore is recorded as a task");
    assert_eq!(tasks[0].task_type(), TaskType::Restore);
    assert_eq!(tasks[0].subject(), TaskSubject::Server(server.id()));
    assert_eq!(tasks[0].status(), TaskStatus::Queued);

    let entries = audit_entries(&fixture.contract).await;
    assert_eq!(entries.len(), 1);
    let requested = &entries[0];
    assert_eq!(requested.event(), AuditEvent::ServerRestoreRequested);
    assert_eq!(requested.outcome(), AuditOutcome::Pending);
    assert_eq!(requested.actor().user_id(), Some(actor));
    assert_eq!(requested.server_id(), Some(server.id()));
    assert!(requested.subjects().iter().any(|subject| {
        subject.kind() == SubjectType::Server && subject.id() == server.id().to_string()
    }));
    assert!(requested.subjects().iter().any(|subject| {
        subject.kind() == SubjectType::Backup && subject.id() == backup.id().to_string()
    }));
    assert_eq!(
        requested.properties().get("archive_path"),
        Some(&json!("/backups/a.tar"))
    );
}

#[tokio::test]
async fn restoring_an_incomplete_backup_is_a_conflict() {
    let fixture = fixture();
    let server = server();
    fixture.servers.create(&server).await.expect("stored");
    let backup = backup(server.id(), false);
    fixture.backups.create(&backup).await.expect("stored");

    let error = fixture
        .service
        .restore(backup.id(), UserId::new())
        .await
        .expect_err("a pending backup cannot be restored");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
    assert_eq!(fixture.jobs.enqueued(), Vec::<Job>::new());
    let unchanged = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup succeeds")
        .expect("the server is present");
    assert_eq!(unchanged.status(), ServerStatus::Running);
    assert_eq!(audit_entries(&fixture.contract).await, Vec::new());
}

#[tokio::test]
async fn creating_a_backup_records_requested_with_actor_or_system_and_org_subject() {
    let fixture = fixture();
    let organization = OrganizationId::new();
    let server = server_for(ServerOwner::Organization(organization));
    fixture.servers.create(&server).await.expect("stored");
    let destination = create_destination(&fixture.service).await;
    let actor = UserId::new();
    let now = jiff::Timestamp::from_second(100).expect("timestamp");

    let backup = fixture
        .service
        .create_backup(
            server.id(),
            destination,
            None,
            BackupType::Full,
            Some(actor),
            now,
        )
        .await
        .expect("backup");
    let entries = audit_entries(&fixture.contract).await;
    assert_eq!(entries.len(), 1);
    let requested = &entries[0];
    assert_eq!(requested.event(), AuditEvent::ServerBackupRequested);
    assert_eq!(requested.outcome(), AuditOutcome::Pending);
    assert_eq!(requested.actor().user_id(), Some(actor));
    assert_eq!(requested.organization_id(), Some(organization));
    assert_eq!(requested.server_id(), Some(server.id()));
    assert!(requested.subjects().iter().any(|subject| {
        subject.kind() == SubjectType::Server && subject.id() == server.id().to_string()
    }));
    assert!(requested.subjects().iter().any(|subject| {
        subject.kind() == SubjectType::Organization && subject.id() == organization.to_string()
    }));
    assert_eq!(
        requested.properties().get("backup_id"),
        Some(&json!(backup.id().to_string()))
    );
    assert_eq!(
        requested.properties().get("backup_type"),
        Some(&json!("full"))
    );

    let scheduled = fixture
        .service
        .create_backup(
            server.id(),
            destination,
            None,
            BackupType::Incremental,
            None,
            now,
        )
        .await
        .expect("scheduled backup");
    assert_eq!(scheduled.created_by(), None);
    let entries = audit_entries(&fixture.contract).await;
    assert_eq!(entries.len(), 2);
    let system_entry = entries
        .iter()
        .find(|entry| {
            entry.event() == AuditEvent::ServerBackupRequested && entry.actor().kind() == "system"
        })
        .expect("system entry");
    assert_eq!(system_entry.actor().label(), "backup-scheduler");
    assert_eq!(system_entry.actor().role(), Some("scheduled_backup"));
    assert_eq!(system_entry.outcome(), AuditOutcome::Pending);
}

#[tokio::test]
async fn completing_and_failing_a_backup_records_outcomes_and_changes() {
    let fixture = fixture();
    let server = server();
    fixture.servers.create(&server).await.expect("stored");
    let actor = UserId::new();
    let pending = backup(server.id(), false);
    fixture.backups.create(&pending).await.expect("stored");

    fixture
        .service
        .complete_backup(pending.id(), "/backups/done.tar".to_owned(), 2048, actor)
        .await
        .expect("completed");
    let entries = audit_entries(&fixture.contract).await;
    assert_eq!(entries.len(), 1);
    let succeeded = &entries[0];
    assert_eq!(succeeded.event(), AuditEvent::ServerBackupSucceeded);
    assert_eq!(succeeded.outcome(), AuditOutcome::Success);
    assert_eq!(succeeded.actor().user_id(), Some(actor));
    let status = succeeded
        .changes()
        .iter()
        .find(|change| change.field() == "status")
        .expect("status change");
    assert_eq!(status.previous(), Some(&json!("pending")));
    assert_eq!(status.current(), Some(&json!("successful")));
    assert_eq!(
        succeeded.properties().get("archive_path"),
        Some(&json!("/backups/done.tar"))
    );
    assert_eq!(succeeded.properties().get("size_bytes"), Some(&json!(2048)));

    let pending = backup(server.id(), false);
    fixture.backups.create(&pending).await.expect("stored");
    fixture
        .service
        .fail_backup(pending.id(), "disk full".to_owned(), actor)
        .await
        .expect("failed");
    let entries = audit_entries(&fixture.contract).await;
    assert_eq!(entries.len(), 2);
    let failed = entries
        .iter()
        .find(|entry| entry.event() == AuditEvent::ServerBackupFailed)
        .expect("failed entry");
    assert_eq!(failed.outcome(), AuditOutcome::Failure);
    assert_eq!(failed.actor().user_id(), Some(actor));
    assert_eq!(failed.properties().get("reason"), Some(&json!("disk full")));
    let status = failed
        .changes()
        .iter()
        .find(|change| change.field() == "status")
        .expect("status change");
    assert_eq!(status.previous(), Some(&json!("pending")));
    assert_eq!(status.current(), Some(&json!("failed")));
}

struct FailingJobQueue;

#[async_trait::async_trait]
impl JobQueue for FailingJobQueue {
    async fn enqueue(&self, _job: Job) -> Result<(), DomainError> {
        Err(DomainError::unavailable("queue down"))
    }
}

#[tokio::test]
async fn a_queue_failure_records_the_restore_failure_and_restores_the_server() {
    let contract = domain_audit::fakes::in_memory_contract();
    let backups = Arc::new(InMemoryBackupRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let tasks = Arc::new(domain_operations::fakes::InMemoryTaskRepository::default());
    let service = BackupService::new(
        Arc::new(InMemoryBackupServerRepository::default()),
        Arc::new(InMemoryBackupPlanRepository::default()),
        backups.clone(),
        servers.clone(),
        Arc::new(FailingJobQueue),
        tasks,
        contract.sink.clone(),
    );
    let server = server();
    servers.create(&server).await.expect("stored");
    let backup = backup(server.id(), true);
    backups.create(&backup).await.expect("stored");
    let actor = UserId::new();

    let error = service
        .restore(backup.id(), actor)
        .await
        .expect_err("the queue refuses the job");
    assert!(matches!(error, DomainError::Unavailable(_)), "{error}");
    let restored = servers
        .find_by_id(server.id())
        .await
        .expect("lookup")
        .expect("server");
    assert_eq!(restored.status(), ServerStatus::Running);

    let entries = audit_entries(&contract).await;
    assert_eq!(entries.len(), 2);
    let failed = entries
        .iter()
        .find(|entry| entry.event() == AuditEvent::ServerRestoreFailed)
        .expect("failure entry");
    assert_eq!(failed.outcome(), AuditOutcome::Failure);
    assert_eq!(failed.actor().user_id(), Some(actor));
    let reason = failed
        .properties()
        .get("reason")
        .and_then(serde_json::Value::as_str)
        .expect("failure reason");
    assert!(reason.contains("queue down"), "{reason}");
    let requested = entries
        .iter()
        .find(|entry| entry.event() == AuditEvent::ServerRestoreRequested)
        .expect("requested entry");
    assert_eq!(requested.outcome(), AuditOutcome::Pending);
}
