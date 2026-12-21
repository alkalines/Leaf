//! In-memory doubles for the backup repository ports, behind the `fakes` feature.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::ServerId;

use crate::backup::{Backup, PanelDatabaseBackup};
use crate::destination::{
    BackupHostId, BackupId, BackupPlan, BackupPlanId, BackupServer, BackupServerId, RestoreId,
};
use crate::host::{BackupHost, BackupSettings};
use crate::ports::{
    BackupHostRepository, BackupPlanRepository, BackupRepository, BackupServerRepository,
    BackupSettingsRepository, BackupStorageAccess, PendingUploadRepository, RestoreRepository,
    ScheduledBackup,
};
use crate::restore::RestoreRecord;
use crate::source::HostResolver;
use crate::upload::PendingUpload;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A [`BackupServerRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryBackupServerRepository {
    servers: Mutex<Vec<BackupServer>>,
}

#[async_trait]
impl BackupServerRepository for InMemoryBackupServerRepository {
    async fn create(&self, server: &BackupServer) -> Result<(), DomainError> {
        let mut servers = lock(&self.servers);
        if servers.iter().any(|stored| stored.id() == server.id()) {
            return Err(DomainError::conflict("backup server already exists"));
        }
        servers.push(server.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: BackupServerId) -> Result<Option<BackupServer>, DomainError> {
        Ok(lock(&self.servers)
            .iter()
            .find(|server| server.id() == id)
            .cloned())
    }

    async fn update(&self, server: &BackupServer) -> Result<(), DomainError> {
        let mut servers = lock(&self.servers);
        let stored = servers
            .iter_mut()
            .find(|stored| stored.id() == server.id())
            .ok_or_else(|| DomainError::not_found("backup server"))?;
        *stored = server.clone();
        Ok(())
    }

    async fn delete(&self, id: BackupServerId) -> Result<(), DomainError> {
        lock(&self.servers).retain(|server| server.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<BackupServer>, DomainError> {
        Ok(lock(&self.servers).clone())
    }
}

/// A [`BackupPlanRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryBackupPlanRepository {
    plans: Mutex<Vec<BackupPlan>>,
}

#[async_trait]
impl BackupPlanRepository for InMemoryBackupPlanRepository {
    async fn create(&self, plan: &BackupPlan) -> Result<(), DomainError> {
        let mut plans = lock(&self.plans);
        if plans.iter().any(|stored| stored.id() == plan.id()) {
            return Err(DomainError::conflict("backup plan already exists"));
        }
        plans.push(plan.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: BackupPlanId) -> Result<Option<BackupPlan>, DomainError> {
        Ok(lock(&self.plans)
            .iter()
            .find(|plan| plan.id() == id)
            .cloned())
    }

    async fn update(&self, plan: &BackupPlan) -> Result<(), DomainError> {
        let mut plans = lock(&self.plans);
        let stored = plans
            .iter_mut()
            .find(|stored| stored.id() == plan.id())
            .ok_or_else(|| DomainError::not_found("backup plan"))?;
        *stored = plan.clone();
        Ok(())
    }

    async fn delete(&self, id: BackupPlanId) -> Result<(), DomainError> {
        lock(&self.plans).retain(|plan| plan.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<BackupPlan>, DomainError> {
        Ok(lock(&self.plans).clone())
    }
}

/// The in-memory state behind [`InMemoryBackupRepository`].
#[derive(Debug, Default)]
struct BackupStore {
    backups: Vec<Backup>,
    panel: Vec<PanelDatabaseBackup>,
}

/// A [`BackupRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryBackupRepository {
    store: Mutex<BackupStore>,
}

#[async_trait]
impl BackupRepository for InMemoryBackupRepository {
    async fn create(&self, backup: &Backup) -> Result<(), DomainError> {
        let mut store = lock(&self.store);
        if store
            .backups
            .iter()
            .any(|stored| stored.id() == backup.id())
        {
            return Err(DomainError::conflict("backup already exists"));
        }
        store.backups.push(backup.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: BackupId) -> Result<Option<Backup>, DomainError> {
        Ok(lock(&self.store)
            .backups
            .iter()
            .find(|backup| backup.id() == id)
            .cloned())
    }

    async fn update(&self, backup: &Backup) -> Result<(), DomainError> {
        let mut store = lock(&self.store);
        let stored = store
            .backups
            .iter_mut()
            .find(|stored| stored.id() == backup.id())
            .ok_or_else(|| DomainError::not_found("backup"))?;
        *stored = backup.clone();
        Ok(())
    }

    async fn delete(&self, id: BackupId) -> Result<(), DomainError> {
        lock(&self.store).backups.retain(|backup| backup.id() != id);
        Ok(())
    }

    async fn list_by_server(&self, server_id: ServerId) -> Result<Vec<Backup>, DomainError> {
        let mut backups: Vec<Backup> = lock(&self.store)
            .backups
            .iter()
            .filter(|backup| backup.server_id() == server_id)
            .cloned()
            .collect();
        backups.sort_by_key(Backup::created_at);
        Ok(backups)
    }

    async fn list_all(&self) -> Result<Vec<Backup>, DomainError> {
        let mut backups = lock(&self.store).backups.clone();
        backups.sort_by_key(Backup::created_at);
        Ok(backups)
    }

    async fn record_panel_backup(&self, backup: &PanelDatabaseBackup) -> Result<(), DomainError> {
        lock(&self.store).panel.push(backup.clone());
        Ok(())
    }

    async fn list_panel_backups(&self) -> Result<Vec<PanelDatabaseBackup>, DomainError> {
        Ok(lock(&self.store).panel.clone())
    }
}

/// A [`BackupHostRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryBackupHostRepository {
    hosts: Mutex<Vec<BackupHost>>,
}

#[async_trait]
impl BackupHostRepository for InMemoryBackupHostRepository {
    async fn create(&self, host: &BackupHost) -> Result<(), DomainError> {
        let mut hosts = lock(&self.hosts);
        if hosts.iter().any(|stored| stored.id() == host.id()) {
            return Err(DomainError::conflict("backup host already exists"));
        }
        hosts.push(host.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: BackupHostId) -> Result<Option<BackupHost>, DomainError> {
        Ok(lock(&self.hosts)
            .iter()
            .find(|host| host.id() == id)
            .cloned())
    }

    async fn update(&self, host: &BackupHost) -> Result<(), DomainError> {
        let mut hosts = lock(&self.hosts);
        let stored = hosts
            .iter_mut()
            .find(|stored| stored.id() == host.id())
            .ok_or_else(|| DomainError::not_found("backup host"))?;
        *stored = host.clone();
        Ok(())
    }

    async fn delete(&self, id: BackupHostId) -> Result<(), DomainError> {
        lock(&self.hosts).retain(|host| host.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<BackupHost>, DomainError> {
        Ok(lock(&self.hosts).clone())
    }
}

/// A [`BackupSettingsRepository`] that keeps the settings in memory.
#[derive(Debug, Default)]
pub struct InMemoryBackupSettingsRepository {
    settings: Mutex<BackupSettings>,
}

#[async_trait]
impl BackupSettingsRepository for InMemoryBackupSettingsRepository {
    async fn load(&self) -> Result<BackupSettings, DomainError> {
        Ok(*lock(&self.settings))
    }

    async fn save(&self, settings: &BackupSettings) -> Result<(), DomainError> {
        *lock(&self.settings) = *settings;
        Ok(())
    }
}

/// A [`ScheduledBackup`] that records the servers it backed up.
#[derive(Debug, Default)]
pub struct RecordingScheduledBackup {
    servers: Mutex<Vec<ServerId>>,
    failure: Mutex<Option<String>>,
}

impl RecordingScheduledBackup {
    /// The servers backed up so far, in order.
    ///
    /// # Panics
    ///
    /// Panics only if the lock is poisoned.
    #[must_use]
    pub fn servers(&self) -> Vec<ServerId> {
        lock(&self.servers).clone()
    }

    /// Make every scheduled backup fail with `reason`.
    ///
    /// # Panics
    ///
    /// Panics only if the lock is poisoned.
    pub fn fail(&self, reason: &str) {
        *lock(&self.failure) = Some(reason.to_owned());
    }
}

#[async_trait]
impl ScheduledBackup for RecordingScheduledBackup {
    async fn run_scheduled_backup(&self, server_id: ServerId) -> Result<(), DomainError> {
        if let Some(reason) = lock(&self.failure).clone() {
            return Err(DomainError::unavailable(reason));
        }
        lock(&self.servers).push(server_id);
        Ok(())
    }
}

/// A [`RestoreRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryRestoreRepository {
    restores: Mutex<Vec<RestoreRecord>>,
}

#[async_trait]
impl RestoreRepository for InMemoryRestoreRepository {
    async fn create(&self, restore: &RestoreRecord) -> Result<(), DomainError> {
        let mut restores = lock(&self.restores);
        if restores.iter().any(|stored| stored.id() == restore.id()) {
            return Err(DomainError::conflict("restore already exists"));
        }
        restores.push(restore.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: RestoreId) -> Result<Option<RestoreRecord>, DomainError> {
        Ok(lock(&self.restores)
            .iter()
            .find(|restore| restore.id() == id)
            .cloned())
    }

    async fn update(&self, restore: &RestoreRecord) -> Result<(), DomainError> {
        let mut restores = lock(&self.restores);
        let stored = restores
            .iter_mut()
            .find(|stored| stored.id() == restore.id())
            .ok_or_else(|| DomainError::not_found("restore"))?;
        *stored = restore.clone();
        Ok(())
    }

    async fn list_by_server(&self, server_id: ServerId) -> Result<Vec<RestoreRecord>, DomainError> {
        let mut restores: Vec<RestoreRecord> = lock(&self.restores)
            .iter()
            .filter(|restore| restore.server_id() == server_id)
            .cloned()
            .collect();
        restores.sort_by_key(RestoreRecord::created_at);
        Ok(restores)
    }

    async fn list_all(&self) -> Result<Vec<RestoreRecord>, DomainError> {
        let mut restores = lock(&self.restores).clone();
        restores.sort_by_key(RestoreRecord::created_at);
        Ok(restores)
    }
}

/// A [`PendingUploadRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryPendingUploadRepository {
    uploads: Mutex<BTreeMap<BackupId, PendingUpload>>,
}

#[async_trait]
impl PendingUploadRepository for InMemoryPendingUploadRepository {
    async fn save(&self, upload: &PendingUpload) -> Result<(), DomainError> {
        lock(&self.uploads).insert(upload.backup_id(), upload.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: BackupId) -> Result<Option<PendingUpload>, DomainError> {
        Ok(lock(&self.uploads).get(&id).cloned())
    }

    async fn delete(&self, id: BackupId) -> Result<(), DomainError> {
        lock(&self.uploads).remove(&id);
        Ok(())
    }
}

/// A [`HostResolver`] that answers from a fixed host-to-address table.
#[derive(Debug, Default)]
pub struct FakeHostResolver {
    addresses: Mutex<BTreeMap<String, Vec<IpAddr>>>,
}

impl FakeHostResolver {
    /// Resolve `host` to `addresses` for every later lookup.
    pub fn resolve_to(&self, host: &str, addresses: Vec<IpAddr>) {
        lock(&self.addresses).insert(host.to_ascii_lowercase(), addresses);
    }
}

#[async_trait]
impl HostResolver for FakeHostResolver {
    async fn resolve(&self, host: &str, _port: u16) -> Result<Vec<IpAddr>, DomainError> {
        lock(&self.addresses)
            .get(&host.to_ascii_lowercase())
            .cloned()
            .ok_or_else(|| DomainError::validation("url", "the URL host could not be resolved"))
    }
}

/// One completed upload the fake transport recorded.
type CompletedUpload = (String, String, Vec<(u32, String)>);

/// A [`BackupStorageAccess`] that records every multipart and presign
/// operation.
#[derive(Debug, Default)]
pub struct RecordingBackupStorageAccess {
    started: Mutex<Vec<(String, String)>>,
    completed: Mutex<Vec<CompletedUpload>>,
    aborted: Mutex<Vec<(String, String)>>,
    downloads: Mutex<Vec<(String, u64)>>,
    deletes: Mutex<Vec<(String, u64)>>,
}

impl RecordingBackupStorageAccess {
    /// The `(location, upload_id)` pairs started so far.
    #[must_use]
    pub fn started(&self) -> Vec<(String, String)> {
        lock(&self.started).clone()
    }

    /// The `(location, upload_id, parts)` completions so far.
    #[must_use]
    pub fn completed(&self) -> Vec<CompletedUpload> {
        lock(&self.completed).clone()
    }

    /// The `(location, upload_id)` aborts so far.
    #[must_use]
    pub fn aborted(&self) -> Vec<(String, String)> {
        lock(&self.aborted).clone()
    }

    /// The `(location, expires_seconds)` download URLs issued so far.
    #[must_use]
    pub fn downloads(&self) -> Vec<(String, u64)> {
        lock(&self.downloads).clone()
    }

    /// The `(location, expires_seconds)` delete URLs issued so far.
    #[must_use]
    pub fn deletes(&self) -> Vec<(String, u64)> {
        lock(&self.deletes).clone()
    }
}

#[async_trait]
impl BackupStorageAccess for RecordingBackupStorageAccess {
    async fn start_multipart(
        &self,
        _configuration: &BTreeMap<String, String>,
        location: &str,
    ) -> Result<String, DomainError> {
        let mut started = lock(&self.started);
        let upload_id = format!("upload-{}", started.len() + 1);
        started.push((location.to_owned(), upload_id.clone()));
        Ok(upload_id)
    }

    fn presign_upload_part(
        &self,
        _configuration: &BTreeMap<String, String>,
        location: &str,
        upload_id: &str,
        part_number: u32,
        expires_seconds: u64,
    ) -> Result<String, DomainError> {
        Ok(format!(
            "https://s3.example/{location}?uploadId={upload_id}&partNumber={part_number}&X-Amz-Expires={expires_seconds}&X-Amz-Signature=test"
        ))
    }

    fn presign_upload(
        &self,
        _configuration: &BTreeMap<String, String>,
        location: &str,
        expires_seconds: u64,
    ) -> Result<String, DomainError> {
        Ok(format!(
            "https://s3.example/{location}?X-Amz-Expires={expires_seconds}&X-Amz-Signature=put"
        ))
    }

    fn presign_download(
        &self,
        _configuration: &BTreeMap<String, String>,
        location: &str,
        expires_seconds: u64,
    ) -> Result<String, DomainError> {
        lock(&self.downloads).push((location.to_owned(), expires_seconds));
        Ok(format!(
            "https://s3.example/{location}?X-Amz-Expires={expires_seconds}&X-Amz-Signature=test"
        ))
    }

    fn presign_delete(
        &self,
        _configuration: &BTreeMap<String, String>,
        location: &str,
        expires_seconds: u64,
    ) -> Result<String, DomainError> {
        lock(&self.deletes).push((location.to_owned(), expires_seconds));
        Ok(format!(
            "https://s3.example/{location}?X-Amz-Expires={expires_seconds}&X-Amz-Signature=delete"
        ))
    }

    async fn complete_multipart(
        &self,
        _configuration: &BTreeMap<String, String>,
        location: &str,
        upload_id: &str,
        parts: &[(u32, String)],
    ) -> Result<(), DomainError> {
        lock(&self.completed).push((location.to_owned(), upload_id.to_owned(), parts.to_vec()));
        Ok(())
    }

    async fn abort_multipart(
        &self,
        _configuration: &BTreeMap<String, String>,
        location: &str,
        upload_id: &str,
    ) -> Result<(), DomainError> {
        lock(&self.aborted).push((location.to_owned(), upload_id.to_owned()));
        Ok(())
    }
}
