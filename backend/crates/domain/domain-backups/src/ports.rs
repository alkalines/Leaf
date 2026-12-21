//! Backup repository ports and their contract suites.

use std::sync::Arc;

use crate::backup::{Backup, PanelDatabaseBackup};
use crate::destination::{
    BackupHostId, BackupId, BackupPlan, BackupPlanId, BackupServer, BackupServerId, BackupType,
    RestoreId,
};
use crate::host::{BackupHost, BackupSettings};
use crate::restore::{RestoreRecord, RestoreStatus};
use crate::upload::PendingUpload;
use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::ServerId;

/// Object-scoped backup storage access the panel issues to a node.
///
/// The panel keeps the host configuration and signs short-lived URLs per
/// object and operation; the adapter talks to the S3-compatible endpoint. The
/// node never receives a long-lived access key or secret.
#[async_trait]
pub trait BackupStorageAccess: Send + Sync {
    /// Start a multipart upload for `location`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the store cannot be reached.
    async fn start_multipart(
        &self,
        configuration: &std::collections::BTreeMap<String, String>,
        location: &str,
    ) -> Result<String, DomainError>;

    /// Presign the URL for one upload part.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unsafe location.
    fn presign_upload_part(
        &self,
        configuration: &std::collections::BTreeMap<String, String>,
        location: &str,
        upload_id: &str,
        part_number: u32,
        expires_seconds: u64,
    ) -> Result<String, DomainError>;

    /// Presign an object-scoped upload URL for `location`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unsafe location.
    fn presign_upload(
        &self,
        configuration: &std::collections::BTreeMap<String, String>,
        location: &str,
        expires_seconds: u64,
    ) -> Result<String, DomainError>;

    /// Presign an object-scoped download URL for `location`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unsafe location.
    fn presign_download(
        &self,
        configuration: &std::collections::BTreeMap<String, String>,
        location: &str,
        expires_seconds: u64,
    ) -> Result<String, DomainError>;

    /// Presign an object-scoped delete URL for `location`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unsafe location.
    fn presign_delete(
        &self,
        configuration: &std::collections::BTreeMap<String, String>,
        location: &str,
        expires_seconds: u64,
    ) -> Result<String, DomainError>;

    /// Complete a multipart upload with the uploaded parts.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the store refuses or cannot be
    /// reached.
    async fn complete_multipart(
        &self,
        configuration: &std::collections::BTreeMap<String, String>,
        location: &str,
        upload_id: &str,
        parts: &[(u32, String)],
    ) -> Result<(), DomainError>;

    /// Abort a multipart upload.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the store cannot be reached.
    async fn abort_multipart(
        &self,
        configuration: &std::collections::BTreeMap<String, String>,
        location: &str,
        upload_id: &str,
    ) -> Result<(), DomainError>;
}
/// Creates a backup for a server when a schedule fires.
#[async_trait]
pub trait ScheduledBackup: Send + Sync {
    /// Run one scheduled backup for `server_id`.
    async fn run_scheduled_backup(&self, server_id: ServerId) -> Result<(), DomainError>;
}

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

/// Storage for [`BackupHost`] records.
#[async_trait]
pub trait BackupHostRepository: Send + Sync {
    /// Store a new host.
    async fn create(&self, host: &BackupHost) -> Result<(), DomainError>;

    /// Find a host by identifier.
    async fn find_by_id(&self, id: BackupHostId) -> Result<Option<BackupHost>, DomainError>;

    /// Replace the stored record of an existing host.
    async fn update(&self, host: &BackupHost) -> Result<(), DomainError>;

    /// Remove a host.
    async fn delete(&self, id: BackupHostId) -> Result<(), DomainError>;

    /// Every host.
    async fn list(&self) -> Result<Vec<BackupHost>, DomainError>;
}

/// Storage for the panel's backup settings.
#[async_trait]
pub trait BackupSettingsRepository: Send + Sync {
    /// Load the settings, answering the defaults when none were saved.
    async fn load(&self) -> Result<BackupSettings, DomainError>;

    /// Replace the saved settings.
    async fn save(&self, settings: &BackupSettings) -> Result<(), DomainError>;
}

/// Storage for [`RestoreRecord`] lifecycle records.
#[async_trait]
pub trait RestoreRepository: Send + Sync {
    /// Store a new restore record.
    async fn create(&self, restore: &RestoreRecord) -> Result<(), DomainError>;

    /// Find a restore record by identifier.
    async fn find_by_id(&self, id: RestoreId) -> Result<Option<RestoreRecord>, DomainError>;

    /// Replace the stored record of an existing restore.
    async fn update(&self, restore: &RestoreRecord) -> Result<(), DomainError>;

    /// Every restore of a server, oldest first.
    async fn list_by_server(&self, server_id: ServerId) -> Result<Vec<RestoreRecord>, DomainError>;

    /// Every restore record, oldest first.
    async fn list_all(&self) -> Result<Vec<RestoreRecord>, DomainError>;
}

/// Storage for pending S3 multipart uploads.
#[async_trait]
pub trait PendingUploadRepository: Send + Sync {
    /// Store a new pending upload, replacing any record for the same backup.
    async fn save(&self, upload: &PendingUpload) -> Result<(), DomainError>;

    /// Find the pending upload for a backup.
    async fn find_by_id(&self, id: BackupId) -> Result<Option<PendingUpload>, DomainError>;

    /// Remove the pending upload for a backup.
    async fn delete(&self, id: BackupId) -> Result<(), DomainError>;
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
    let mut plan = BackupPlan::new(
        BackupPlanId::new(),
        "daily".to_owned(),
        BackupType::Full,
        crate::BackupScheme::AlwaysFull,
        "0 2 * * *".to_owned(),
        "02:00".to_owned(),
        7,
        true,
        Some(BackupServerId::new()),
        None,
    )
    .expect("valid");
    plan.set_rotation_counts(Some(2), Some(4))
        .expect("valid rotation counts");
    plan.set_priorities(crate::BackupPriority::High, crate::BackupPriority::Low);
    plan.set_io_speed_limit(512);
    plan.set_host_id(Some(BackupHostId::new()));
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

/// Run the [`BackupHostRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_backup_host_contract(build: impl Fn() -> Arc<dyn BackupHostRepository>) {
    use crate::host::BackupHostSchema;

    let repository = build();
    let node = leaf_kernel::id::NodeId::new();
    let host = BackupHost::new(
        BackupHostId::new(),
        "offsite".to_owned(),
        BackupHostSchema::S3,
        "ciphertext".to_owned(),
        [node],
    )
    .expect("valid host");
    repository.create(&host).await.expect("create succeeds");
    assert_eq!(
        repository.find_by_id(host.id()).await.expect("lookup"),
        Some(host.clone())
    );

    let mut updated = host.clone();
    updated.rename("renamed".to_owned()).expect("valid name");
    repository.update(&updated).await.expect("update succeeds");
    assert_eq!(repository.list().await.expect("list"), vec![updated]);

    repository.delete(host.id()).await.expect("delete succeeds");
    assert_eq!(
        repository.find_by_id(host.id()).await.expect("lookup"),
        None
    );
}

/// Run the [`BackupSettingsRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_backup_settings_contract(build: impl Fn() -> Arc<dyn BackupSettingsRepository>) {
    use crate::host::BackupThrottle;

    let repository = build();
    assert_eq!(
        repository.load().await.expect("defaults"),
        BackupSettings::default()
    );

    let settings = BackupSettings::new(true, Some(BackupThrottle::new(2, 60).expect("valid")));
    repository.save(&settings).await.expect("save succeeds");
    assert_eq!(repository.load().await.expect("loads"), settings);
}

/// Run the [`RestoreRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_restore_contract(build: impl Fn() -> Arc<dyn RestoreRepository>) {
    let repository = build();
    let server_id = ServerId::new();
    let at: jiff::Timestamp = "2026-12-15T10:00:00Z".parse().expect("valid");
    let mut restore = RestoreRecord::pending(
        RestoreId::new(),
        server_id,
        Some(BackupId::new()),
        Some(BackupHostId::new()),
        Some("/backups/a.tar".to_owned()),
        true,
        at,
    );
    repository.create(&restore).await.expect("create succeeds");
    assert_eq!(
        repository.find_by_id(restore.id()).await.expect("lookup"),
        Some(restore.clone())
    );

    restore
        .start("2026-12-15T10:00:01Z".parse().expect("valid"))
        .expect("starts");
    restore
        .complete("2026-12-15T10:00:02Z".parse().expect("valid"))
        .expect("completes");
    assert_eq!(restore.status(), RestoreStatus::Completed);
    repository.update(&restore).await.expect("update succeeds");
    assert_eq!(
        repository.list_by_server(server_id).await.expect("list"),
        vec![restore.clone()]
    );
    assert_eq!(repository.list_all().await.expect("list"), vec![restore]);
}

/// Run the [`PendingUploadRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_pending_upload_contract(build: impl Fn() -> Arc<dyn PendingUploadRepository>) {
    let repository = build();
    let backup_id = BackupId::new();
    let upload = PendingUpload::new(
        backup_id,
        "upload-1".to_owned(),
        5 * 1024 * 1024,
        3,
        "server/backup.tar.gz".to_owned(),
    )
    .expect("valid");

    assert_eq!(
        repository.find_by_id(backup_id).await.expect("lookup"),
        None
    );
    repository.save(&upload).await.expect("save succeeds");
    assert_eq!(
        repository.find_by_id(backup_id).await.expect("lookup"),
        Some(upload.clone())
    );

    let replacement = PendingUpload::new(
        backup_id,
        "upload-2".to_owned(),
        5 * 1024 * 1024,
        2,
        "server/backup.tar.gz".to_owned(),
    )
    .expect("valid");
    repository
        .save(&replacement)
        .await
        .expect("replacement succeeds");
    assert_eq!(
        repository.find_by_id(backup_id).await.expect("lookup"),
        Some(replacement)
    );

    repository.delete(backup_id).await.expect("delete succeeds");
    assert_eq!(
        repository.find_by_id(backup_id).await.expect("lookup"),
        None
    );
}
