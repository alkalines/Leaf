//! Backup repository ports and their contract suites.

use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::ServerId;

use crate::backup::{Backup, PanelDatabaseBackup};
use crate::destination::{
    BackupId, BackupPlan, BackupPlanId, BackupServer, BackupServerId, BackupType,
};

/// Storage for [`BackupServer`] destinations.
#[async_trait]
pub trait BackupServerRepository: Send + Sync {
    /// Store a new destination.
    async fn create(&self, server: &BackupServer) -> Result<(), DomainError>;

    /// Find a destination by identifier.
    async fn find_by_id(&self, id: BackupServerId) -> Result<Option<BackupServer>, DomainError>;

    /// Replace the stored record of an existing destination.
    async fn update(&self, server: &BackupServer) -> Result<(), DomainError>;

    /// Remove a destination.
    async fn delete(&self, id: BackupServerId) -> Result<(), DomainError>;

    /// Every destination.
    async fn list(&self) -> Result<Vec<BackupServer>, DomainError>;
}

/// Storage for [`BackupPlan`] records.
#[async_trait]
pub trait BackupPlanRepository: Send + Sync {
    /// Store a new plan.
    async fn create(&self, plan: &BackupPlan) -> Result<(), DomainError>;

    /// Find a plan by identifier.
    async fn find_by_id(&self, id: BackupPlanId) -> Result<Option<BackupPlan>, DomainError>;

    /// Replace the stored record of an existing plan.
    async fn update(&self, plan: &BackupPlan) -> Result<(), DomainError>;

    /// Remove a plan.
    async fn delete(&self, id: BackupPlanId) -> Result<(), DomainError>;

    /// Every plan.
    async fn list(&self) -> Result<Vec<BackupPlan>, DomainError>;
}

/// Storage for [`Backup`] records and the panel database backups.
#[async_trait]
pub trait BackupRepository: Send + Sync {
    /// Store a new backup.
    async fn create(&self, backup: &Backup) -> Result<(), DomainError>;

    /// Find a backup by identifier.
    async fn find_by_id(&self, id: BackupId) -> Result<Option<Backup>, DomainError>;

    /// Replace the stored record of an existing backup.
    async fn update(&self, backup: &Backup) -> Result<(), DomainError>;

    /// Remove a backup.
    async fn delete(&self, id: BackupId) -> Result<(), DomainError>;

    /// Every backup of a server, oldest first.
    async fn list_by_server(&self, server_id: ServerId) -> Result<Vec<Backup>, DomainError>;

    /// Every backup across servers, oldest first.
    async fn list_all(&self) -> Result<Vec<Backup>, DomainError>;

    /// Record a panel database backup.
    async fn record_panel_backup(&self, backup: &PanelDatabaseBackup) -> Result<(), DomainError>;

    /// Every panel database backup.
    async fn list_panel_backups(&self) -> Result<Vec<PanelDatabaseBackup>, DomainError>;
}

/// Run the [`BackupServerRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_backup_server_contract(build: impl Fn() -> Arc<dyn BackupServerRepository>) {
    let repository = build();
    let server = BackupServer::new(
        BackupServerId::new(),
        "s3".to_owned(),
        crate::destination::BackupServerKind::S3,
        "bucket".to_owned(),
        "prefix".to_owned(),
    )
    .expect("valid");
    repository.create(&server).await.expect("create succeeds");
    assert_eq!(
        repository.find_by_id(server.id()).await.expect("lookup"),
        Some(server.clone())
    );

    let mut updated = server.clone();
    updated.add_node(leaf_kernel::id::NodeId::new());
    repository.update(&updated).await.expect("update succeeds");
    assert_eq!(repository.list().await.expect("list"), vec![updated]);

    repository
        .delete(server.id())
        .await
        .expect("delete succeeds");
    assert_eq!(
        repository.find_by_id(server.id()).await.expect("lookup"),
        None
    );
}

/// Run the [`BackupPlanRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_backup_plan_contract(build: impl Fn() -> Arc<dyn BackupPlanRepository>) {
    let repository = build();
    let plan = BackupPlan::new(
        BackupPlanId::new(),
        "daily".to_owned(),
        BackupType::Full,
        "0 2 * * *".to_owned(),
        "02:00".to_owned(),
        7,
        true,
        BackupServerId::new(),
    )
    .expect("valid");
    repository.create(&plan).await.expect("create succeeds");
    assert_eq!(
        repository.find_by_id(plan.id()).await.expect("lookup"),
        Some(plan.clone())
    );

    let mut updated = plan.clone();
    updated.set_rotation(3).expect("valid rotation");
    repository.update(&updated).await.expect("update succeeds");
    assert_eq!(repository.list().await.expect("list"), vec![updated]);

    repository.delete(plan.id()).await.expect("delete succeeds");
    assert_eq!(
        repository.find_by_id(plan.id()).await.expect("lookup"),
        None
    );
}

/// Run the [`BackupRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_backup_contract(build: impl Fn() -> Arc<dyn BackupRepository>) {
    let repository = build();
    let server_id = ServerId::new();
    let at: jiff::Timestamp = "2026-12-15T10:00:00Z".parse().expect("valid");
    let mut backup = Backup::new(
        BackupId::new(),
        server_id,
        None,
        BackupServerId::new(),
        BackupType::Full,
        None,
        at,
    );
    repository.create(&backup).await.expect("create succeeds");
    assert_eq!(
        repository.find_by_id(backup.id()).await.expect("lookup"),
        Some(backup.clone())
    );

    backup.mark_successful("/backups/a.tar".to_owned(), 100);
    repository.update(&backup).await.expect("update succeeds");
    assert_eq!(
        repository.list_by_server(server_id).await.expect("list"),
        vec![backup.clone()]
    );
    assert_eq!(
        repository.list_all().await.expect("list"),
        vec![backup.clone()]
    );

    repository
        .delete(backup.id())
        .await
        .expect("delete succeeds");
    assert_eq!(
        repository.find_by_id(backup.id()).await.expect("lookup"),
        None
    );

    let panel = PanelDatabaseBackup::new("/backups/panel.sql".to_owned(), 500, at)
        .expect("valid panel backup");
    repository
        .record_panel_backup(&panel)
        .await
        .expect("record succeeds");
    assert_eq!(
        repository.list_panel_backups().await.expect("list"),
        vec![panel]
    );
}
