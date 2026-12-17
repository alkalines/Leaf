//! Operations repository ports and their contract suites.

use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};

use crate::monitoring::{Alert, AuditLogEntry, AuditLogFilter, MonitoringSample};
use crate::task::{AlertId, AuditLogId, MonitoringSampleId, Task, TaskFilter, TaskId};

/// Storage for [`Task`] records.
#[async_trait]
pub trait TaskRepository: Send + Sync {
    /// Store a new task.
    async fn create(&self, task: &Task) -> Result<(), DomainError>;

    /// Find a task by identifier.
    async fn find_by_id(&self, id: TaskId) -> Result<Option<Task>, DomainError>;

    /// Replace the stored record of an existing task.
    async fn update(&self, task: &Task) -> Result<(), DomainError>;

    /// Tasks matching a filter, oldest first.
    async fn list(&self, filter: &TaskFilter) -> Result<Vec<Task>, DomainError>;

    /// The next queued task for a subject, if any.
    async fn next_queued_for(
        &self,
        subject: crate::task::TaskSubject,
    ) -> Result<Option<Task>, DomainError>;
}

/// Storage for [`AuditLogEntry`] records.
#[async_trait]
pub trait AuditLogRepository: Send + Sync {
    /// Append an entry; entries are never updated.
    async fn append(&self, entry: &AuditLogEntry) -> Result<(), DomainError>;

    /// Entries matching a filter, oldest first.
    async fn list(&self, filter: &AuditLogFilter) -> Result<Vec<AuditLogEntry>, DomainError>;

    /// Remove entries recorded before `cutoff`, reporting how many were
    /// removed.
    async fn prune_before(&self, cutoff: jiff::Timestamp) -> Result<u64, DomainError>;
}

/// Storage for monitoring samples and alerts.
#[async_trait]
pub trait MonitoringRepository: Send + Sync {
    /// Store a sample.
    async fn append_sample(&self, sample: &MonitoringSample) -> Result<(), DomainError>;

    /// Samples for a node in a time range, oldest first.
    async fn list_node_samples(
        &self,
        node_id: NodeId,
        metric: &str,
        from: jiff::Timestamp,
        to: jiff::Timestamp,
    ) -> Result<Vec<MonitoringSample>, DomainError>;

    /// Samples for a server in a time range, oldest first.
    async fn list_server_samples(
        &self,
        server_id: ServerId,
        metric: &str,
        from: jiff::Timestamp,
        to: jiff::Timestamp,
    ) -> Result<Vec<MonitoringSample>, DomainError>;

    /// Store a new alert.
    async fn save_alert(&self, alert: &Alert) -> Result<(), DomainError>;

    /// Find an alert.
    async fn find_alert(&self, id: AlertId) -> Result<Option<Alert>, DomainError>;

    /// Alerts raised at or after `since`, oldest first.
    async fn list_alerts(&self, since: Option<jiff::Timestamp>) -> Result<Vec<Alert>, DomainError>;
}

/// Run the [`TaskRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_task_contract(build: impl Fn() -> Arc<dyn TaskRepository>) {
    let repository = build();
    let owner = UserId::new();
    let subject = crate::task::TaskSubject::Server(ServerId::new());
    let at: jiff::Timestamp = "2026-12-15T10:00:00Z".parse().expect("valid");
    let mut task = Task::queued(
        TaskId::new(),
        crate::task::TaskType::Backup,
        subject,
        Some(owner),
        at,
    );
    repository.create(&task).await.expect("create succeeds");
    assert_eq!(
        repository.find_by_id(task.id()).await.expect("lookup"),
        Some(task.clone())
    );

    let filter = TaskFilter {
        actor: Some(owner),
        ..TaskFilter::default()
    };
    assert_eq!(
        repository.list(&filter).await.expect("list"),
        vec![task.clone()]
    );
    assert_eq!(
        repository
            .next_queued_for(subject)
            .await
            .expect("next queued"),
        Some(task.clone())
    );

    task.start("2026-12-15T10:01:00Z".parse().expect("valid"))
        .expect("start");
    repository.update(&task).await.expect("update succeeds");
    assert_eq!(
        repository.find_by_id(task.id()).await.expect("lookup"),
        Some(task)
    );
}

/// Run the [`AuditLogRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_audit_log_contract(build: impl Fn() -> Arc<dyn AuditLogRepository>) {
    let repository = build();
    let at: jiff::Timestamp = "2026-12-15T10:00:00Z".parse().expect("valid");
    let entry = AuditLogEntry::new(
        AuditLogId::new(),
        crate::monitoring::AuditLogKind::Admin,
        Some(UserId::new()),
        "settings.update".to_owned(),
        Some("panel".to_owned()),
        serde_json::json!({}),
        true,
        at,
    )
    .expect("valid entry");
    repository.append(&entry).await.expect("append succeeds");
    assert_eq!(
        repository
            .list(&AuditLogFilter::default())
            .await
            .expect("list"),
        vec![entry]
    );

    let cutoff: jiff::Timestamp = "2026-12-16T00:00:00Z".parse().expect("valid");
    assert_eq!(
        repository
            .prune_before(cutoff)
            .await
            .expect("prune succeeds"),
        1
    );
    assert_eq!(
        repository
            .list(&AuditLogFilter::default())
            .await
            .expect("list"),
        Vec::new()
    );
}

/// Run the [`MonitoringRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_monitoring_contract(build: impl Fn() -> Arc<dyn MonitoringRepository>) {
    let repository = build();
    let node = NodeId::new();
    let server = ServerId::new();
    let at: jiff::Timestamp = "2026-12-15T10:00:00Z".parse().expect("valid");
    let from: jiff::Timestamp = "2026-12-15T00:00:00Z".parse().expect("valid");
    let to: jiff::Timestamp = "2026-12-15T23:59:59Z".parse().expect("valid");

    let node_sample = MonitoringSample::new(
        MonitoringSampleId::new(),
        Some(node),
        None,
        "cpu".to_owned(),
        12.5,
        at,
    )
    .expect("valid sample");
    repository
        .append_sample(&node_sample)
        .await
        .expect("append succeeds");
    assert_eq!(
        repository
            .list_node_samples(node, "cpu", from, to)
            .await
            .expect("list"),
        vec![node_sample]
    );

    let server_sample = MonitoringSample::new(
        MonitoringSampleId::new(),
        None,
        Some(server),
        "memory".to_owned(),
        55.0,
        at,
    )
    .expect("valid sample");
    repository
        .append_sample(&server_sample)
        .await
        .expect("append succeeds");
    assert_eq!(
        repository
            .list_server_samples(server, "memory", from, to)
            .await
            .expect("list"),
        vec![server_sample]
    );

    let mut alert = Alert::raise(
        AlertId::new(),
        crate::monitoring::AlertKind::NodeOffline,
        crate::monitoring::AlertSeverity::Critical,
        Some(node),
        None,
        "node stopped reporting".to_owned(),
        at,
    );
    repository.save_alert(&alert).await.expect("save succeeds");
    assert_eq!(
        repository.find_alert(alert.id()).await.expect("lookup"),
        Some(alert.clone())
    );
    assert_eq!(repository.list_alerts(None).await.expect("list").len(), 1);

    alert.acknowledge(UserId::new(), at).expect("acknowledge");
    repository
        .save_alert(&alert)
        .await
        .expect("update succeeds");
    assert_eq!(
        repository.find_alert(alert.id()).await.expect("lookup"),
        Some(alert)
    );
}
