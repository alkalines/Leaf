//! Backup operations over the agent protocol: create, delete, and restore
//! through a selected backup store.
//!
//! A store is described by its schema (`node_local`, `s3`, or an extension
//! adapter name), the configuration the node needs to reach it, and the archive
//! location. The panel owns backup metadata; the node produces and consumes the
//! archive.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;

use crate::kind::InstanceKind;
use crate::provider::{ExternalId, InstanceProvider, RecordingSink, spec};

/// The node-local backup store schema.
pub const STORE_NODE_LOCAL: &str = "node_local";

/// The S3-compatible backup store schema.
pub const STORE_S3: &str = "s3";

/// Where a backup archive lives and how the node reaches it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupStore {
    schema: String,
    configuration: BTreeMap<String, String>,
    location: String,
}

impl BackupStore {
    /// Build a store descriptor.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the schema is blank.
    pub fn new(
        schema: impl Into<String>,
        configuration: BTreeMap<String, String>,
        location: impl Into<String>,
    ) -> Result<Self, DomainError> {
        let schema = schema.into();
        if schema.trim().is_empty() {
            return Err(DomainError::validation("schema", "must not be blank"));
        }
        Ok(Self {
            schema,
            configuration,
            location: location.into(),
        })
    }

    /// The adapter schema that owns the store.
    #[must_use]
    pub fn schema(&self) -> &str {
        &self.schema
    }

    /// Adapter-specific configuration.
    #[must_use]
    pub fn configuration(&self) -> &BTreeMap<String, String> {
        &self.configuration
    }

    /// The archive key or path inside the store.
    #[must_use]
    pub fn location(&self) -> &str {
        &self.location
    }

    /// The archive location, refusing a descriptor that does not name one.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the location is blank.
    pub fn require_location(&self) -> Result<&str, DomainError> {
        if self.location.trim().is_empty() {
            return Err(DomainError::validation("location", "must not be blank"));
        }
        Ok(&self.location)
    }
}

/// Where a backup stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupStatus {
    /// The backup is still running.
    InProgress,
    /// The archive was stored.
    Successful,
    /// The backup failed.
    Failed,
}

/// A stored backup archive as the node reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupArchive {
    /// The panel's backup identifier.
    pub backup_id: String,
    /// The completion status.
    pub status: BackupStatus,
    /// Archive size in bytes.
    pub size_bytes: u64,
    /// Archive checksum, as the provider computes it.
    pub checksum: String,
    /// Where the archive lives inside the selected store.
    pub location: String,
    /// Completion time in milliseconds since the Unix epoch.
    pub completed_at_unix_ms: i64,
}

/// What the panel asks the node to back up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateBackupRequest {
    /// The panel's backup identifier.
    pub backup_id: String,
    /// The display name.
    pub name: String,
    /// Files and patterns to leave out of the archive.
    pub ignored_files: Vec<String>,
    /// Whether the archive includes the server configuration.
    pub include_configuration: bool,
    /// The server configuration document, when included.
    pub configuration: Vec<u8>,
    /// The store that receives the archive.
    pub store: BackupStore,
}

/// What the panel asks the node to delete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteBackupRequest {
    /// The panel's backup identifier.
    pub backup_id: String,
    /// The store holding the archive, with its location set.
    pub store: BackupStore,
}

/// What the panel asks the node to restore.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreBackupRequest {
    /// The panel's backup identifier, or empty to restore the store location
    /// directly without a recorded backup.
    pub backup_id: String,
    /// The store holding the archive, with its location set.
    pub store: BackupStore,
    /// Whether to remove existing files before extracting.
    pub truncate: bool,
}

/// What the panel asks the node to download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadBackupRequest {
    /// The panel's backup identifier.
    pub backup_id: String,
    /// The store holding the archive, with its location set.
    pub store: BackupStore,
}

/// Where a provider reports backup progress.
#[async_trait]
pub trait BackupProgressSink: Send {
    /// One step of the run. `percent` is absent while the provider cannot
    /// estimate.
    async fn step(&mut self, message: &str, percent: Option<u32>);
}

/// Backup operations a provider may serve.
#[async_trait]
pub trait BackupProvider: Send + Sync {
    /// Whether the provider serves backups.
    fn supports_backups(&self) -> bool {
        false
    }

    /// Create a backup archive in the selected store.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// backups, [`DomainError::NotFound`] for an unknown instance,
    /// [`DomainError::Conflict`] when the backup already exists, or the
    /// provider's own failure with the reason.
    async fn create_backup(
        &self,
        _id: &ExternalId,
        _request: CreateBackupRequest,
        _progress: Box<dyn BackupProgressSink>,
    ) -> Result<BackupArchive, DomainError> {
        Err(DomainError::unsupported("backup create"))
    }

    /// Delete a backup archive from its store.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// backups, [`DomainError::NotFound`] for an unknown instance or archive,
    /// or the provider's own failure.
    async fn delete_backup(
        &self,
        _id: &ExternalId,
        _request: DeleteBackupRequest,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("backup delete"))
    }

    /// Restore a backup archive into the instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// backups, [`DomainError::NotFound`] for an unknown instance or archive,
    /// or the provider's own failure with the reason.
    async fn restore_backup(
        &self,
        _id: &ExternalId,
        _request: RestoreBackupRequest,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("backup restore"))
    }

    /// Restore an archive the node downloads from a public URL.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// URL restores, [`DomainError::NotFound`] for an unknown instance, or the
    /// provider's own failure with the reason.
    async fn restore_backup_from_url(
        &self,
        _id: &ExternalId,
        _url: &str,
        _truncate: bool,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("backup restore from URL"))
    }

    /// Download a backup archive from its store.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the provider does not serve
    /// backup downloads, [`DomainError::NotFound`] for an unknown archive, or
    /// the provider's own failure.
    async fn download_backup(
        &self,
        _id: &ExternalId,
        _request: DownloadBackupRequest,
    ) -> Result<Vec<u8>, DomainError> {
        Err(DomainError::unsupported("backup download"))
    }
}

/// Records the steps a provider reports, for contract assertions.
#[derive(Debug, Clone, Default)]
pub struct RecordingBackupSink {
    steps: Arc<Mutex<Vec<String>>>,
}

impl RecordingBackupSink {
    /// The steps reported so far, oldest first.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    #[must_use]
    pub fn steps(&self) -> Vec<String> {
        self.steps
            .lock()
            .expect("no test panics while holding it")
            .clone()
    }
}

#[async_trait]
impl BackupProgressSink for RecordingBackupSink {
    async fn step(&mut self, message: &str, _percent: Option<u32>) {
        self.steps
            .lock()
            .expect("no test panics while holding it")
            .push(message.to_owned());
    }
}

/// Run the [`BackupProvider`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_backup_contract(
    build: impl Fn() -> (Arc<dyn InstanceProvider>, Arc<dyn BackupProvider>),
    kind: InstanceKind,
) {
    let (instance, backups) = build();
    let id = instance
        .create(spec(kind), Box::new(RecordingSink::default()))
        .await
        .expect("the contract provider creates an instance");

    let store = BackupStore::new(STORE_NODE_LOCAL, BTreeMap::new(), "")
        .expect("a store without a location is valid for a create");
    let request = CreateBackupRequest {
        backup_id: "backup-1".to_owned(),
        name: "nightly".to_owned(),
        ignored_files: vec!["*.log".to_owned()],
        include_configuration: true,
        configuration: b"{\"kind\":\"container\"}".to_vec(),
        store,
    };

    if !backups.supports_backups() {
        let error = backups
            .create_backup(&id, request, Box::new(RecordingBackupSink::default()))
            .await
            .expect_err("an unsupported provider refuses backups");
        assert!(matches!(error, DomainError::Unsupported(_)), "{error}");
        return;
    }

    let sink = RecordingBackupSink::default();
    let archive = backups
        .create_backup(&id, request, Box::new(sink.clone()))
        .await
        .expect("creating a backup");
    assert_eq!(archive.backup_id, "backup-1");
    assert_eq!(archive.status, BackupStatus::Successful);
    assert!(archive.size_bytes > 0);
    assert_ne!(archive.checksum, "");
    assert_ne!(archive.location, "");
    assert_ne!(sink.steps().len(), 0);

    let stored = BackupStore::new(STORE_NODE_LOCAL, BTreeMap::new(), archive.location.clone())
        .expect("a store with the reported location");
    backups
        .restore_backup(
            &id,
            RestoreBackupRequest {
                backup_id: "backup-1".to_owned(),
                store: stored.clone(),
                truncate: true,
            },
        )
        .await
        .expect("restoring the backup");

    backups
        .delete_backup(
            &id,
            DeleteBackupRequest {
                backup_id: "backup-1".to_owned(),
                store: stored.clone(),
            },
        )
        .await
        .expect("deleting the backup");
    let error = backups
        .delete_backup(
            &id,
            DeleteBackupRequest {
                backup_id: "backup-1".to_owned(),
                store: stored,
            },
        )
        .await
        .expect_err("a deleted backup is gone");
    assert!(matches!(error, DomainError::NotFound { .. }), "{error}");

    let unknown = backups
        .create_backup(
            &ExternalId::new("missing"),
            CreateBackupRequest {
                backup_id: "backup-2".to_owned(),
                name: "nightly".to_owned(),
                ignored_files: Vec::new(),
                include_configuration: false,
                configuration: Vec::new(),
                store: BackupStore::new(STORE_S3, BTreeMap::new(), "bucket/backup-2.tar.gz")
                    .expect("a valid S3 store"),
            },
            Box::new(RecordingBackupSink::default()),
        )
        .await
        .expect_err("an unknown instance cannot be backed up");
    assert!(matches!(unknown, DomainError::NotFound { .. }), "{unknown}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_store_needs_a_schema_and_a_location_when_used() {
        let error = BackupStore::new("  ", BTreeMap::new(), "archive")
            .expect_err("a blank schema is refused");
        assert!(matches!(error, DomainError::Validation { .. }), "{error}");

        let store = BackupStore::new(STORE_NODE_LOCAL, BTreeMap::new(), "")
            .expect("a create may leave the location empty");
        assert!(matches!(
            store.require_location(),
            Err(DomainError::Validation { .. })
        ));
    }

    #[test]
    fn extension_schemas_are_accepted() {
        let store = BackupStore::new("custom", BTreeMap::new(), "archive")
            .expect("an extension schema is valid");
        assert_eq!(store.schema(), "custom");
    }
}
