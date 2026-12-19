//! Backup upload parts and completion reports Wings sends to the shim.
//!
//! The agent's backup provider tracks each backup it starts, and the shim
//! answers Wings' remote calls for it: presigning the S3 upload parts and
//! forwarding the completion and restore reports back to the waiting provider.

use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

use agent_core::{BackupStore, S3BackupStore, S3Transport, STORE_S3};
use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, watch};

/// The smallest part S3 accepts for a multipart upload.
pub const MIN_PART_SIZE: u64 = 5 * 1024 * 1024;
/// The largest part S3 accepts.
pub const MAX_PART_SIZE: u64 = 5 * 1024 * 1024 * 1024;
/// The most parts one S3 multipart upload may contain.
pub const MAX_PARTS: u64 = 10_000;
/// The concurrent uploads the shim lets Wings run at once.
pub const MAX_CONCURRENT_UPLOADS: u32 = 5;
/// How long a presigned part URL stays valid.
pub const PART_URL_EXPIRY_SECONDS: u64 = 900;

/// One part Wings uploaded, as the completion report names it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BackupPart {
    /// The `ETag` S3 answered for the part.
    #[serde(default)]
    pub etag: String,
    /// The part's one-based number.
    #[serde(default)]
    pub part_number: u32,
}

/// What Wings reports after a backup finishes.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BackupReport {
    /// The archive checksum.
    #[serde(default)]
    pub checksum: String,
    /// The checksum algorithm, such as `sha1`.
    #[serde(default)]
    pub checksum_type: String,
    /// The archive size in bytes.
    #[serde(default)]
    pub size: u64,
    /// Whether the backup succeeded.
    #[serde(default)]
    pub successful: bool,
    /// The parts uploaded to S3, for a multipart upload.
    #[serde(default)]
    pub parts: Vec<BackupPart>,
}

/// The presigned upload parts and limits Wings reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UploadParts {
    /// One presigned URL per part, in part order.
    pub parts: Vec<String>,
    /// The size of every part except the last.
    pub part_size: u64,
    /// The maximum number of concurrent uploads.
    pub max_concurrent_uploads: u32,
}

/// One backup the agent started and Wings will report on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupRecord {
    /// The panel's backup identifier.
    pub backup_id: String,
    /// The server the backup belongs to.
    pub server_uuid: String,
    /// The node that owns the backup.
    pub node_id: String,
    /// The backup host schema, such as `s3` or `node_local`.
    pub schema: String,
    /// The host configuration, including its credentials.
    pub configuration: BTreeMap<String, String>,
    /// The archive location inside the store.
    pub location: String,
}

/// One restore the agent started and Wings will report on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreRecord {
    /// The panel's backup identifier.
    pub backup_id: String,
    /// The server being restored.
    pub server_uuid: String,
    /// The node that owns the restore.
    pub node_id: String,
}

/// A backup endpoint failure, mapped to an HTTP status by the router.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BackupError {
    /// The shim does not know that backup.
    #[error("the shim does not know that backup")]
    NotFound,
    /// The backup or restore belongs to another node.
    #[error("the backup belongs to another node")]
    Foreign,
    /// The backup already has an outcome.
    #[error("the backup is already completed")]
    Completed,
    /// The backup is not stored on an S3-compatible host.
    #[error("the backup is not stored on an S3 host")]
    NotS3,
    /// The request or the host configuration is invalid.
    #[error("{0}")]
    Invalid(String),
    /// The S3 store could not answer.
    #[error("the backup store failed: {0}")]
    Store(String),
}

/// A subscription that resolves when Wings reports a backup's outcome.
#[derive(Debug)]
pub struct BackupSubscription {
    receiver: watch::Receiver<Option<BackupReport>>,
}

impl BackupSubscription {
    /// Wait for the report, or `None` when the shim stops tracking the backup.
    pub async fn wait(mut self) -> Option<BackupReport> {
        loop {
            if let Some(report) = self.receiver.borrow().clone() {
                return Some(report);
            }
            if self.receiver.changed().await.is_err() {
                return None;
            }
        }
    }
}

/// A subscription that resolves when Wings reports a restore's outcome.
#[derive(Debug)]
pub struct RestoreSubscription {
    receiver: watch::Receiver<Option<bool>>,
}

impl RestoreSubscription {
    /// Wait for the outcome, or `None` when the shim stops tracking the restore.
    pub async fn wait(mut self) -> Option<bool> {
        loop {
            if let Some(successful) = *self.receiver.borrow() {
                return Some(successful);
            }
            if self.receiver.changed().await.is_err() {
                return None;
            }
        }
    }
}

/// The shim's backup and restore tracking state.
pub(crate) struct BackupTracker {
    node_id: String,
    backups: Mutex<BTreeMap<String, TrackedBackup>>,
    restores: Mutex<BTreeMap<String, TrackedRestore>>,
    s3_transport: RwLock<Option<Arc<dyn S3Transport>>>,
}

struct TrackedBackup {
    record: BackupRecord,
    state: BackupState,
    upload: Option<MultipartUpload>,
    report: watch::Sender<Option<BackupReport>>,
}

struct TrackedRestore {
    record: RestoreRecord,
    report: watch::Sender<Option<bool>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BackupState {
    InProgress,
    Completed,
    Failed,
}

#[derive(Debug, Clone)]
struct MultipartUpload {
    upload_id: String,
    part_size: u64,
    part_count: u32,
}

impl BackupTracker {
    pub(crate) fn new(node_id: String) -> Self {
        Self {
            node_id,
            backups: Mutex::new(BTreeMap::new()),
            restores: Mutex::new(BTreeMap::new()),
            s3_transport: RwLock::new(None),
        }
    }

    /// Replace the S3 transport, for tests and for a node with its own client.
    pub(crate) fn set_s3_transport(&self, transport: Arc<dyn S3Transport>) {
        *self
            .s3_transport
            .write()
            .expect("the shim's transport lock is never poisoned by this code") = Some(transport);
    }

    pub(crate) fn node_id(&self) -> &str {
        &self.node_id
    }

    pub(crate) async fn track_backup(&self, record: BackupRecord) -> BackupSubscription {
        let (sender, receiver) = watch::channel(None);
        self.backups.lock().await.insert(
            record.backup_id.clone(),
            TrackedBackup {
                record,
                state: BackupState::InProgress,
                upload: None,
                report: sender,
            },
        );
        BackupSubscription { receiver }
    }

    pub(crate) async fn untrack_backup(&self, backup_id: &str) {
        self.backups.lock().await.remove(backup_id);
    }

    pub(crate) async fn track_restore(&self, record: RestoreRecord) -> RestoreSubscription {
        let (sender, receiver) = watch::channel(None);
        self.restores.lock().await.insert(
            record.backup_id.clone(),
            TrackedRestore {
                record,
                report: sender,
            },
        );
        RestoreSubscription { receiver }
    }

    pub(crate) async fn untrack_restore(&self, backup_id: &str) {
        self.restores.lock().await.remove(backup_id);
    }

    /// Presign the upload parts for an in-progress backup.
    pub(crate) async fn upload_parts(
        &self,
        backup_id: &str,
        size: u64,
    ) -> Result<UploadParts, BackupError> {
        let mut backups = self.backups.lock().await;
        let entry = backups.get_mut(backup_id).ok_or(BackupError::NotFound)?;
        if entry.record.node_id != self.node_id {
            return Err(BackupError::Foreign);
        }
        if entry.state != BackupState::InProgress {
            return Err(BackupError::Completed);
        }
        if entry.record.schema != STORE_S3 {
            return Err(BackupError::NotS3);
        }

        let (part_size, part_count) = upload_plan(size)?;
        let store = self.s3_store(&entry.record)?;
        let upload = match entry.upload.clone() {
            Some(existing)
                if existing.part_size == part_size && existing.part_count == part_count =>
            {
                existing
            }
            existing => {
                if let Some(existing) = existing {
                    let _ = store
                        .abort_multipart_upload(&entry.record.location, &existing.upload_id)
                        .await;
                }
                let upload_id = store
                    .create_multipart_upload(&entry.record.location)
                    .await
                    .map_err(store_error)?;
                let upload = MultipartUpload {
                    upload_id,
                    part_size,
                    part_count,
                };
                entry.upload = Some(upload.clone());
                upload
            }
        };

        let mut parts = Vec::with_capacity(usize::try_from(upload.part_count).unwrap_or(0));
        for part_number in 1..=upload.part_count {
            let url = store
                .presign_upload_part(
                    &entry.record.location,
                    &upload.upload_id,
                    part_number,
                    PART_URL_EXPIRY_SECONDS,
                )
                .map_err(store_error)?;
            parts.push(url);
        }

        Ok(UploadParts {
            parts,
            part_size: upload.part_size,
            max_concurrent_uploads: MAX_CONCURRENT_UPLOADS,
        })
    }

    /// Record Wings' backup completion report and forward it to the agent.
    pub(crate) async fn report_backup(
        &self,
        backup_id: &str,
        report: BackupReport,
    ) -> Result<(), BackupError> {
        let mut backups = self.backups.lock().await;
        let entry = backups.get_mut(backup_id).ok_or(BackupError::NotFound)?;
        if entry.record.node_id != self.node_id {
            return Err(BackupError::Foreign);
        }
        if entry.state != BackupState::InProgress {
            return Err(BackupError::Completed);
        }

        if let Some(upload) = entry.upload.clone() {
            let store = self.s3_store(&entry.record)?;
            if report.successful {
                let parts: Vec<(u32, String)> = report
                    .parts
                    .iter()
                    .map(|part| (part.part_number, part.etag.clone()))
                    .collect();
                store
                    .complete_multipart_upload(&entry.record.location, &upload.upload_id, &parts)
                    .await
                    .map_err(store_error)?;
            } else {
                let _ = store
                    .abort_multipart_upload(&entry.record.location, &upload.upload_id)
                    .await;
            }
            entry.upload = None;
        }

        entry.state = if report.successful {
            BackupState::Completed
        } else {
            BackupState::Failed
        };
        let _ = entry.report.send(Some(report));
        Ok(())
    }

    /// Record Wings' restore report and forward it to the agent.
    pub(crate) async fn report_restore(
        &self,
        backup_id: &str,
        successful: bool,
    ) -> Result<(), BackupError> {
        let restores = self.restores.lock().await;
        let entry = restores.get(backup_id).ok_or(BackupError::NotFound)?;
        if entry.record.node_id != self.node_id {
            return Err(BackupError::Foreign);
        }
        let _ = entry.report.send(Some(successful));
        Ok(())
    }

    fn s3_store(&self, record: &BackupRecord) -> Result<S3BackupStore, BackupError> {
        let store = BackupStore::new(
            record.schema.clone(),
            record.configuration.clone(),
            record.location.clone(),
        )
        .map_err(store_error)?;
        let transport = self
            .s3_transport
            .read()
            .expect("the shim's transport lock is never poisoned by this code")
            .clone();
        match transport {
            Some(transport) => {
                S3BackupStore::with_transport(&store, transport).map_err(store_error)
            }
            None => S3BackupStore::from_store(&store).map_err(store_error),
        }
    }
}

/// The part size and count for an archive of `size` bytes.
fn upload_plan(size: u64) -> Result<(u64, u32), BackupError> {
    let needed = size.max(1).div_ceil(MAX_PARTS);
    let part_size = needed.max(MIN_PART_SIZE);
    if part_size > MAX_PART_SIZE {
        return Err(BackupError::Invalid(
            "the archive is too large for a multipart upload".to_owned(),
        ));
    }
    let part_count = size.max(1).div_ceil(part_size);
    let part_count = u32::try_from(part_count)
        .map_err(|_| BackupError::Invalid("the archive needs too many upload parts".to_owned()))?;
    Ok((part_size, part_count))
}

fn store_error(error: DomainError) -> BackupError {
    match error {
        DomainError::Validation { field, reason } => {
            BackupError::Invalid(format!("{field}: {reason}"))
        }
        other => BackupError::Store(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upload_plan_stays_within_s3_part_bounds() {
        let (part_size, part_count) = upload_plan(0).expect("an empty archive still has one part");
        assert_eq!(part_size, MIN_PART_SIZE);
        assert_eq!(part_count, 1);

        let (part_size, part_count) = upload_plan(12 * 1024 * 1024).expect("a small archive");
        assert_eq!(part_size, MIN_PART_SIZE);
        assert_eq!(part_count, 3);

        let (part_size, part_count) = upload_plan(MAX_PARTS * MIN_PART_SIZE + 1)
            .expect("a large archive grows the part size");
        assert!(part_size > MIN_PART_SIZE);
        assert!(part_size <= MAX_PART_SIZE);
        assert!(u64::from(part_count) <= MAX_PARTS);

        let too_large = MAX_PARTS * MAX_PART_SIZE + 1;
        assert!(matches!(
            upload_plan(too_large),
            Err(BackupError::Invalid(_))
        ));
    }
}
