//! The mock provider: a development backend that needs no Incus or Wings.
//!
//! It simulates provisioning with streamed progress, emits stats on demand and
//! echoes console input, so `just agent --mock`, the service tests and the E2E
//! flow all have a backend that behaves like a real one from the panel's side.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use futures::stream;
use leaf_kernel::error::DomainError;
use tokio::sync::mpsc;

use crate::backups::{
    BackupArchive, BackupProgressSink, BackupProvider, BackupStatus, BackupStore,
    CreateBackupRequest, DeleteBackupRequest, DownloadBackupRequest, RestoreBackupRequest,
};
use crate::capabilities::{CapabilityOperation, ProviderDeclaration};
use crate::console::{ConsoleProvider, VncSession};
use crate::exec::{ExecOutput, ExecProvider};
use crate::files::{
    DEFAULT_READ_LIMIT_BYTES, DEFAULT_UPLOAD_LIMIT_BYTES, FileContent, FileEntry, FileError,
    FileKind, FileProvider, RootPath, validate_permissions,
};
use crate::kind::InstanceKind;
use crate::lifecycle::{
    CloneRequest, InstanceConfiguration, LifecycleProvider, MigrateDiskRequest, MigrateRequest,
    RebuildRequest, ResizeRequest,
};
use crate::media::{MediaDownload, MediaEntry, MediaKind, MediaProvider, OsImage};
use crate::network::{
    BandwidthUsage, FirewallRuleSpec, NetworkProvider, VpcSubnetConfig, VpcTunnelConfig,
};
use crate::passthrough::{PassthroughDeviceInfo, PassthroughKind, PassthroughProvider};
use crate::provider::{
    ConsoleInput, ConsoleSession, ExternalId, InstanceProvider, PowerAction, ProgressSink,
};
use crate::spec::InstanceSpec;
use crate::state::InstanceState;
use crate::stats::InstanceStats;
use crate::storage::{
    DiskResizeResult, OrphanedDiskInfo, PoolInfo, RaidArrayInfo, SmartDiskInfo, StorageProvider,
    VolumeInfo,
};
use crate::transfer::{ExportRequest, ImportRequest, TransferProvider};

/// How long each provisioning step appears to take.
const STEP_DELAY: Duration = Duration::from_millis(50);

/// A provider that pretends to create, power and monitor instances.
#[derive(Debug)]
pub struct MockProvider {
    kinds: Vec<InstanceKind>,
    instances: Mutex<BTreeMap<ExternalId, MockInstance>>,
    media: Mutex<BTreeMap<String, MediaEntry>>,
    pools: Mutex<Vec<PoolInfo>>,
    volumes: Mutex<BTreeMap<String, VolumeInfo>>,
    orphans: Mutex<Vec<OrphanedDiskInfo>>,
    files: Mutex<BTreeMap<ExternalId, BTreeMap<RootPath, MockFile>>>,
    archives: Mutex<MockArchives>,
    not_editable: Mutex<BTreeSet<(ExternalId, RootPath)>>,
    backups: Arc<Mutex<BTreeMap<(ExternalId, String), MockBackup>>>,
    passthrough: Mutex<Vec<PassthroughDeviceInfo>>,
    vnc_passwords: Mutex<BTreeMap<ExternalId, String>>,
    firewall_rules: Mutex<BTreeMap<ExternalId, Vec<FirewallRuleSpec>>>,
    bandwidth: Mutex<BTreeMap<ExternalId, BandwidthUsage>>,
    executed: Mutex<Vec<(ExternalId, Vec<String>)>>,
    export_failure: Option<String>,
}
type MockArchives = BTreeMap<(ExternalId, RootPath), Vec<(RootPath, Vec<u8>)>>;

#[derive(Debug, Clone)]
struct MockFile {
    kind: FileKind,
    content: Vec<u8>,
    permissions: String,
    modified_at_unix_ms: i64,
    editable: bool,
}

#[derive(Debug, Clone)]
struct MockBackup {
    archive: BackupArchive,
    store: BackupStore,
    payload: Vec<u8>,
}
#[derive(Debug, Clone)]
struct MockInstance {
    state: InstanceState,
    spec: InstanceSpec,
    config: Option<InstanceConfiguration>,
    config_applications: u32,
    suspended: bool,
    install_logs: String,
}

/// Build the spec a resize or configuration change produces, keeping the
/// template and ISO selections the instance was created with.
fn rebuild_spec(
    spec: &InstanceSpec,
    cores: u32,
    memory_mb: u64,
    disk_gb: u64,
    image: &str,
) -> Result<InstanceSpec, DomainError> {
    let mut next = InstanceSpec::new(
        spec.kind(),
        cores,
        memory_mb,
        disk_gb,
        image,
        spec.extras().clone(),
    )?;
    if let Some(template_id) = spec.template_id() {
        next = next.with_template_id(template_id.to_owned());
    }
    if let Some(iso_id) = spec.iso_id() {
        next = next.with_iso_id(iso_id.to_owned());
    }
    Ok(next)
}
impl MockProvider {
    /// A mock serving the kinds it is built with.
    #[must_use]
    pub fn serving(kinds: &[InstanceKind]) -> Self {
        let mut media = BTreeMap::new();
        media.insert(
            "mock-template".to_owned(),
            MediaEntry {
                id: ExternalId::new("mock-template"),
                name: "alpine-3.22".to_owned(),
                kind: MediaKind::Template,
                available: true,
                size_bytes: 64 * 1024 * 1024,
            },
        );
        media.insert(
            "mock-iso".to_owned(),
            MediaEntry {
                id: ExternalId::new("mock-iso"),
                name: "rescue.iso".to_owned(),
                kind: MediaKind::Iso,
                available: true,
                size_bytes: 256 * 1024 * 1024,
            },
        );

        Self {
            kinds: kinds.to_vec(),
            instances: Mutex::new(BTreeMap::new()),
            media: Mutex::new(media),
            pools: Mutex::new(vec![PoolInfo {
                name: "local".to_owned(),
                kind: "file".to_owned(),
                total_bytes: Some(100 * 1024 * 1024 * 1024),
                used_bytes: Some(10 * 1024 * 1024 * 1024),
            }]),
            volumes: Mutex::new(BTreeMap::new()),
            orphans: Mutex::new(Vec::new()),
            passthrough: Mutex::new(Vec::new()),
            vnc_passwords: Mutex::new(BTreeMap::new()),
            firewall_rules: Mutex::new(BTreeMap::new()),
            bandwidth: Mutex::new(BTreeMap::new()),
            executed: Mutex::new(Vec::new()),
            files: Mutex::new(BTreeMap::new()),
            archives: Mutex::new(BTreeMap::new()),
            not_editable: Mutex::new(BTreeSet::new()),
            backups: Arc::new(Mutex::new(BTreeMap::new())),
            export_failure: None,
        }
    }

    /// A mock serving every kind: the default mode of `just agent`.
    #[must_use]
    pub fn every_kind() -> Self {
        Self::serving(&InstanceKind::all())
    }

    /// The capability operations the mock declares: it simulates every
    /// operation for every kind it serves.
    #[must_use]
    pub fn declaration(&self) -> ProviderDeclaration {
        ProviderDeclaration::new(self.kinds(), &CapabilityOperation::all())
    }

    /// Make every export fail with `reason`, for tests of failure reporting.
    #[must_use]
    pub fn with_export_failure(mut self, reason: impl Into<String>) -> Self {
        self.export_failure = Some(reason.into());
        self
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<ExternalId, MockInstance>> {
        self.instances
            .lock()
            .expect("no task panics while holding it")
    }

    /// The commands run through [`ExecProvider::exec`], in order.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    #[must_use]
    pub fn executed(&self) -> Vec<(ExternalId, Vec<String>)> {
        self.executed
            .lock()
            .expect("no task panics while holding it")
            .clone()
    }

    /// The spec one instance was created with.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    #[must_use]
    pub fn spec_of(&self, id: &ExternalId) -> Option<InstanceSpec> {
        self.lock().get(id).map(|instance| instance.spec.clone())
    }

    /// How many times a configuration change was applied to one instance.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    #[must_use]
    pub fn config_applications(&self, id: &ExternalId) -> u32 {
        self.lock()
            .get(id)
            .map_or(0, |instance| instance.config_applications)
    }

    /// The last configuration applied to one instance.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    #[must_use]
    pub fn configuration_of(&self, id: &ExternalId) -> Option<InstanceConfiguration> {
        self.lock()
            .get(id)
            .and_then(|instance| instance.config.clone())
    }

    /// Whether one instance is suspended.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    #[must_use]
    pub fn is_suspended(&self, id: &ExternalId) -> bool {
        self.lock()
            .get(id)
            .is_some_and(|instance| instance.suspended)
    }
}

#[async_trait]
impl InstanceProvider for MockProvider {
    fn kinds(&self) -> &[InstanceKind] {
        &self.kinds
    }

    fn declared_operations(&self) -> Vec<CapabilityOperation> {
        CapabilityOperation::all().to_vec()
    }

    async fn create(
        &self,
        spec: InstanceSpec,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError> {
        if !self.kinds.contains(&spec.kind()) {
            return Err(DomainError::validation(
                "kind",
                format!("no provider serves {}", spec.kind()),
            ));
        }

        let id = ExternalId::new(format!("mock-{}", self.lock().len()));

        progress.step("reserving resources", Some(10)).await;
        tokio::time::sleep(STEP_DELAY).await;
        progress
            .step(&format!("pulling image {}", spec.image()), Some(60))
            .await;
        tokio::time::sleep(STEP_DELAY).await;

        self.lock().insert(
            id.clone(),
            MockInstance {
                state: InstanceState::Running,
                spec,
                config: None,
                config_applications: 0,
                suspended: false,
                install_logs: String::new(),
            },
        );
        progress.succeeded(&id).await;

        Ok(id)
    }

    async fn delete(&self, id: &ExternalId) -> Result<(), DomainError> {
        self.lock()
            .remove(id)
            .map(|_| ())
            .ok_or_else(|| DomainError::not_found("instance"))
    }

    async fn power(&self, id: &ExternalId, action: PowerAction) -> Result<(), DomainError> {
        let mut instances = self.lock();
        let instance = instances
            .get_mut(id)
            .ok_or_else(|| DomainError::not_found("instance"))?;

        match (action, instance.state) {
            (PowerAction::Start | PowerAction::Restart, _) => {
                instance.state = InstanceState::Running;
            }
            (PowerAction::Stop | PowerAction::ForceStop, InstanceState::Running) => {
                instance.state = InstanceState::Stopped;
            }
            (PowerAction::Stop | PowerAction::ForceStop, current) => {
                return Err(DomainError::conflict(format!(
                    "a {current} instance cannot stop"
                )));
            }
        }

        Ok(())
    }

    async fn status(&self, id: &ExternalId) -> Result<InstanceState, DomainError> {
        self.lock()
            .get(id)
            .map(|instance| instance.state)
            .ok_or_else(|| DomainError::not_found("instance"))
    }

    async fn stats(&self, id: &ExternalId) -> Result<InstanceStats, DomainError> {
        let instances = self.lock();
        let instance = instances
            .get(id)
            .ok_or_else(|| DomainError::not_found("instance"))?;

        Ok(InstanceStats {
            provider_id: id.as_str().to_owned(),
            cpu_percent: 1.5,
            memory_used_mb: instance.spec.memory_mb() / 2,
            memory_limit_mb: instance.spec.memory_mb(),
            disk_used_bytes: instance.spec.disk_gb() / 2 * 1024 * 1024 * 1024,
            rx_bytes: 1_024,
            tx_bytes: 2_048,
            guest_ip: None,
        })
    }

    async fn console(&self, id: &ExternalId) -> Result<ConsoleSession, DomainError> {
        if !self.lock().contains_key(id) {
            return Err(DomainError::not_found("instance"));
        }

        let (input_tx, mut input_rx) = mpsc::channel::<ConsoleInput>(8);
        let (output_tx, output_rx) = mpsc::channel::<Vec<u8>>(8);

        tokio::spawn(async move {
            while let Some(message) = input_rx.recv().await {
                match message {
                    ConsoleInput::Data(bytes) => {
                        // A browser terminal needs CRLF: the Enter key sends a
                        // bare CR, which would return the cursor to column zero
                        // and make the next line overwrite the echo.
                        let echo = terminal_newlines(&bytes);

                        if output_tx.send(echo).await.is_err() {
                            break;
                        }
                    }
                    ConsoleInput::Resize { columns, rows } => {
                        if output_tx
                            .send(format!("resized to {columns}x{rows}\n").into_bytes())
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            }
        });

        Ok(ConsoleSession {
            output: Box::pin(stream::unfold(output_rx, |mut rx| async move {
                rx.recv().await.map(|bytes| (bytes, rx))
            })),
            input: input_tx,
        })
    }
}

#[async_trait]
impl MediaProvider for MockProvider {
    fn supports_media(&self) -> bool {
        true
    }

    fn supports_os_images(&self) -> bool {
        true
    }

    async fn list_os_images(&self) -> Result<Vec<OsImage>, DomainError> {
        Ok(vec![
            OsImage {
                alias: "debian/12".to_owned(),
                distribution: "Debian".to_owned(),
                release: "bookworm".to_owned(),
                variant: "default".to_owned(),
                architecture: "amd64".to_owned(),
                vm: true,
                container: true,
            },
            OsImage {
                alias: "ubuntu/24.04/cloud".to_owned(),
                distribution: "Ubuntu".to_owned(),
                release: "noble".to_owned(),
                variant: "cloud".to_owned(),
                architecture: "amd64".to_owned(),
                vm: true,
                container: true,
            },
            OsImage {
                alias: "alpine/3.22".to_owned(),
                distribution: "Alpine".to_owned(),
                release: "3.22".to_owned(),
                variant: "default".to_owned(),
                architecture: "amd64".to_owned(),
                vm: true,
                container: true,
            },
        ])
    }

    async fn list_media(&self, kind: MediaKind) -> Result<Vec<MediaEntry>, DomainError> {
        let media = self.media.lock().expect("no task panics while holding it");
        Ok(media
            .values()
            .filter(|entry| entry.kind == kind)
            .cloned()
            .collect())
    }

    async fn download_media(
        &self,
        request: MediaDownload,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError> {
        progress.step("downloading media", Some(50)).await;
        let entry = MediaEntry {
            id: request.id.clone(),
            name: request.name,
            kind: request.kind,
            available: true,
            size_bytes: 0,
        };
        self.media
            .lock()
            .expect("no task panics while holding it")
            .insert(request.id.as_str().to_owned(), entry);
        progress.succeeded(&request.id).await;
        Ok(request.id)
    }

    async fn delete_media(&self, kind: MediaKind, id: &ExternalId) -> Result<(), DomainError> {
        let mut media = self.media.lock().expect("no task panics while holding it");
        match media.remove(id.as_str()) {
            Some(entry) if entry.kind == kind => Ok(()),
            Some(_) | None => Err(DomainError::not_found("media")),
        }
    }

    async fn create_template(
        &self,
        _id: &ExternalId,
        name: &str,
        _description: &str,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError> {
        progress.step("capturing disks", Some(50)).await;
        let id = ExternalId::new(format!("template-{name}"));
        self.media
            .lock()
            .expect("no task panics while holding it")
            .insert(
                id.as_str().to_owned(),
                MediaEntry {
                    id: id.clone(),
                    name: name.to_owned(),
                    kind: MediaKind::Template,
                    available: true,
                    size_bytes: 0,
                },
            );
        progress.succeeded(&id).await;
        Ok(id)
    }

    async fn attach_iso(
        &self,
        _id: &ExternalId,
        _iso_id: &ExternalId,
        _slot: &str,
        _boot: bool,
    ) -> Result<(), DomainError> {
        Ok(())
    }

    async fn detach_iso(&self, _id: &ExternalId, _slot: &str) -> Result<(), DomainError> {
        Ok(())
    }
}

#[async_trait]
impl StorageProvider for MockProvider {
    fn supports_storage(&self) -> bool {
        true
    }

    async fn list_pools(&self) -> Result<Vec<PoolInfo>, DomainError> {
        Ok(self
            .pools
            .lock()
            .expect("no task panics while holding it")
            .clone())
    }

    async fn create_volume(
        &self,
        pool: &str,
        name: &str,
        size_gb: u64,
    ) -> Result<VolumeInfo, DomainError> {
        let volume = VolumeInfo {
            name: name.to_owned(),
            pool: pool.to_owned(),
            size_gb,
            attached_to: None,
        };
        self.volumes
            .lock()
            .expect("no task panics while holding it")
            .insert(name.to_owned(), volume.clone());
        Ok(volume)
    }

    async fn delete_volume(&self, _pool: &str, name: &str) -> Result<(), DomainError> {
        self.volumes
            .lock()
            .expect("no task panics while holding it")
            .remove(name)
            .map(|_| ())
            .ok_or_else(|| DomainError::not_found("volume"))
    }

    async fn resize_volume(
        &self,
        pool: &str,
        name: &str,
        size_gb: u64,
    ) -> Result<VolumeInfo, DomainError> {
        let mut volumes = self
            .volumes
            .lock()
            .expect("no task panics while holding it");
        let volume = volumes
            .get_mut(name)
            .ok_or_else(|| DomainError::not_found("volume"))?;
        volume.size_gb = size_gb;
        pool.clone_into(&mut volume.pool);
        Ok(volume.clone())
    }

    async fn resize_disk(
        &self,
        id: &ExternalId,
        _disk: &str,
        size_gb: u64,
        _resize_filesystem: bool,
    ) -> Result<DiskResizeResult, DomainError> {
        let mut instances = self.lock();
        let instance = instances
            .get_mut(id)
            .ok_or_else(|| DomainError::not_found("instance"))?;
        let spec = rebuild_spec(
            &instance.spec,
            instance.spec.cores(),
            instance.spec.memory_mb(),
            size_gb,
            instance.spec.image(),
        )?;
        instance.spec = spec;
        Ok(DiskResizeResult {
            volume_size_gb: size_gb,
            filesystem_error: None,
        })
    }

    async fn list_orphaned_disks(&self) -> Result<Vec<OrphanedDiskInfo>, DomainError> {
        Ok(self
            .orphans
            .lock()
            .expect("no task panics while holding it")
            .clone())
    }

    async fn remove_orphaned_disk(&self, id: &ExternalId) -> Result<(), DomainError> {
        let mut orphans = self
            .orphans
            .lock()
            .expect("no task panics while holding it");
        let before = orphans.len();
        orphans.retain(|disk| disk.id != *id);
        if orphans.len() == before {
            return Err(DomainError::not_found("orphaned disk"));
        }
        Ok(())
    }

    async fn list_smart(&self) -> Result<Vec<SmartDiskInfo>, DomainError> {
        Ok(Vec::new())
    }

    async fn list_raid(&self) -> Result<Vec<RaidArrayInfo>, DomainError> {
        Ok(Vec::new())
    }
}

#[async_trait]
impl LifecycleProvider for MockProvider {
    fn supports_lifecycle(&self) -> bool {
        true
    }

    async fn rebuild(
        &self,
        id: &ExternalId,
        _request: RebuildRequest,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        if !self.lock().contains_key(id) {
            return Err(DomainError::not_found("instance"));
        }
        progress.step("reinstalling", Some(50)).await;
        Ok(())
    }

    async fn clone(
        &self,
        id: &ExternalId,
        request: CloneRequest,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError> {
        let source = self
            .lock()
            .get(id)
            .cloned()
            .ok_or_else(|| DomainError::not_found("instance"))?;
        progress.step("cloning", Some(50)).await;
        let new_id = ExternalId::new(format!("mock-clone-{}", request.name));
        self.lock().insert(new_id.clone(), source);
        progress.succeeded(&new_id).await;
        Ok(new_id)
    }

    async fn rescue(&self, id: &ExternalId, _password: &str) -> Result<(), DomainError> {
        if !self.lock().contains_key(id) {
            return Err(DomainError::not_found("instance"));
        }
        Ok(())
    }

    async fn disable_rescue(&self, id: &ExternalId) -> Result<(), DomainError> {
        if !self.lock().contains_key(id) {
            return Err(DomainError::not_found("instance"));
        }
        Ok(())
    }

    async fn resize(
        &self,
        id: &ExternalId,
        request: ResizeRequest,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        {
            let mut instances = self.lock();
            let instance = instances
                .get_mut(id)
                .ok_or_else(|| DomainError::not_found("instance"))?;
            instance.spec = rebuild_spec(
                &instance.spec,
                request.cores,
                request.memory_mb,
                request.disk_gb,
                instance.spec.image(),
            )?;
        }
        progress.step("resized", Some(100)).await;
        Ok(())
    }

    async fn migrate(
        &self,
        id: &ExternalId,
        _request: MigrateRequest,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        if !self.lock().contains_key(id) {
            return Err(DomainError::not_found("instance"));
        }
        progress.step("migrated", Some(100)).await;
        Ok(())
    }

    async fn migrate_disk(
        &self,
        id: &ExternalId,
        _request: MigrateDiskRequest,
    ) -> Result<(), DomainError> {
        if !self.lock().contains_key(id) {
            return Err(DomainError::not_found("instance"));
        }
        Ok(())
    }

    async fn set_hostname(&self, id: &ExternalId, _hostname: &str) -> Result<(), DomainError> {
        if !self.lock().contains_key(id) {
            return Err(DomainError::not_found("instance"));
        }
        Ok(())
    }

    async fn set_root_password(&self, id: &ExternalId, _password: &str) -> Result<(), DomainError> {
        if !self.lock().contains_key(id) {
            return Err(DomainError::not_found("instance"));
        }
        Ok(())
    }

    async fn update_config(
        &self,
        id: &ExternalId,
        config: InstanceConfiguration,
    ) -> Result<(), DomainError> {
        let mut instances = self.lock();
        let instance = instances
            .get_mut(id)
            .ok_or_else(|| DomainError::not_found("instance"))?;
        if instance.config.as_ref() == Some(&config) {
            return Ok(());
        }
        instance.spec = rebuild_spec(
            &instance.spec,
            config.cores,
            config.memory_mb,
            config.disk_gb,
            &config.image,
        )?;
        instance.config = Some(config);
        instance.config_applications = instance.config_applications.saturating_add(1);
        Ok(())
    }

    async fn run_install_script(
        &self,
        id: &ExternalId,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        {
            let mut instances = self.lock();
            let instance = instances
                .get_mut(id)
                .ok_or_else(|| DomainError::not_found("instance"))?;
            instance.install_logs.push_str("install script ran\n");
        }
        progress.step("running the install script", Some(50)).await;
        Ok(())
    }

    async fn set_suspended(&self, id: &ExternalId, suspended: bool) -> Result<(), DomainError> {
        let mut instances = self.lock();
        let instance = instances
            .get_mut(id)
            .ok_or_else(|| DomainError::not_found("instance"))?;
        instance.suspended = suspended;
        Ok(())
    }

    async fn install_logs(&self, id: &ExternalId) -> Result<String, DomainError> {
        self.lock()
            .get(id)
            .map(|instance| instance.install_logs.clone())
            .ok_or_else(|| DomainError::not_found("instance"))
    }

    async fn restore_backup(&self, id: &ExternalId, _archive: &str) -> Result<(), DomainError> {
        if !self.lock().contains_key(id) {
            return Err(DomainError::not_found("instance"));
        }
        Ok(())
    }
}

#[async_trait]
impl NetworkProvider for MockProvider {
    fn supports_network(&self) -> bool {
        true
    }

    async fn apply_firewall(
        &self,
        id: &ExternalId,
        rules: &[FirewallRuleSpec],
    ) -> Result<(), DomainError> {
        if !self.lock().contains_key(id) {
            return Err(DomainError::not_found("instance"));
        }
        self.firewall_rules
            .lock()
            .expect("no task panics while holding it")
            .insert(id.clone(), rules.to_vec());
        Ok(())
    }

    async fn remove_firewall(&self, id: &ExternalId) -> Result<(), DomainError> {
        self.firewall_rules
            .lock()
            .expect("no task panics while holding it")
            .remove(id);
        Ok(())
    }

    async fn configure_vpc_subnet(&self, _config: &VpcSubnetConfig) -> Result<(), DomainError> {
        Ok(())
    }

    async fn configure_vpc_tunnel(&self, _config: &VpcTunnelConfig) -> Result<(), DomainError> {
        Ok(())
    }

    async fn rebuild_dhcp(&self, _network: &str) -> Result<(), DomainError> {
        Ok(())
    }

    async fn bandwidth_usage(&self, id: &ExternalId) -> Result<BandwidthUsage, DomainError> {
        if !self.lock().contains_key(id) {
            return Err(DomainError::not_found("instance"));
        }
        Ok(self
            .bandwidth
            .lock()
            .expect("no task panics while holding it")
            .get(id)
            .copied()
            .unwrap_or_default())
    }

    async fn apply_speed_caps(
        &self,
        id: &ExternalId,
        _upload_kbps: u64,
        _download_kbps: u64,
    ) -> Result<(), DomainError> {
        if !self.lock().contains_key(id) {
            return Err(DomainError::not_found("instance"));
        }
        Ok(())
    }
}

#[async_trait]
impl ConsoleProvider for MockProvider {
    fn supports_vnc(&self) -> bool {
        true
    }

    async fn open_vnc(&self, id: &ExternalId, keymap: &str) -> Result<VncSession, DomainError> {
        if !self.lock().contains_key(id) {
            return Err(DomainError::not_found("instance"));
        }
        let password = self
            .vnc_passwords
            .lock()
            .expect("no task panics while holding it")
            .get(id)
            .cloned()
            .unwrap_or_else(|| "mock-vnc".to_owned());
        Ok(VncSession {
            provider_id: id.clone(),
            host: "127.0.0.1".to_owned(),
            port: 5900,
            password,
            keymap: keymap.to_owned(),
            websocket_path: None,
        })
    }

    async fn set_vnc_password(&self, id: &ExternalId, password: &str) -> Result<(), DomainError> {
        if !self.lock().contains_key(id) {
            return Err(DomainError::not_found("instance"));
        }
        self.vnc_passwords
            .lock()
            .expect("no task panics while holding it")
            .insert(id.clone(), password.to_owned());
        Ok(())
    }

    fn vnc_keymaps(&self) -> Vec<String> {
        vec!["en-us".to_owned(), "de-de".to_owned(), "pt-br".to_owned()]
    }
}

#[async_trait]
impl PassthroughProvider for MockProvider {
    fn supports_passthrough(&self) -> bool {
        true
    }

    async fn list_passthrough_devices(&self) -> Result<Vec<PassthroughDeviceInfo>, DomainError> {
        Ok(self
            .passthrough
            .lock()
            .expect("no task panics while holding it")
            .clone())
    }

    async fn attach_passthrough_device(
        &self,
        id: &ExternalId,
        device_id: &ExternalId,
        _kind: PassthroughKind,
    ) -> Result<(), DomainError> {
        if !self.lock().contains_key(id) {
            return Err(DomainError::not_found("instance"));
        }
        let mut devices = self
            .passthrough
            .lock()
            .expect("no task panics while holding it");
        let device = devices
            .iter_mut()
            .find(|device| device.id == *device_id)
            .ok_or_else(|| DomainError::not_found("device"))?;
        if device.assigned_to.is_some() {
            return Err(DomainError::conflict("the device is already assigned"));
        }
        device.assigned_to = Some(id.clone());
        Ok(())
    }

    async fn detach_passthrough_device(
        &self,
        id: &ExternalId,
        device_id: &ExternalId,
    ) -> Result<(), DomainError> {
        let mut devices = self
            .passthrough
            .lock()
            .expect("no task panics while holding it");
        let device = devices
            .iter_mut()
            .find(|device| device.id == *device_id)
            .ok_or_else(|| DomainError::not_found("device"))?;
        if device.assigned_to.as_ref() != Some(id) {
            return Err(DomainError::conflict(
                "the device is not assigned to this instance",
            ));
        }
        device.assigned_to = None;
        Ok(())
    }
}

#[async_trait]
impl ExecProvider for MockProvider {
    fn supports_exec(&self) -> bool {
        true
    }

    async fn exec(&self, id: &ExternalId, command: &[String]) -> Result<ExecOutput, DomainError> {
        if !self.lock().contains_key(id) {
            return Err(DomainError::not_found("instance"));
        }
        self.executed
            .lock()
            .expect("no task panics while holding it")
            .push((id.clone(), command.to_vec()));
        Ok(ExecOutput {
            exit_code: 0,
            stdout: String::new(),
            stderr: String::new(),
        })
    }
}

impl MockProvider {
    /// Mark a file as protected from writes, for tests that exercise the
    /// not-editable refusal.
    ///
    /// # Panics
    ///
    /// Panics only if a test panicked while holding the internal lock.
    pub fn mark_not_editable(&self, id: &ExternalId, path: &RootPath) {
        self.not_editable
            .lock()
            .expect("no task panics while holding it")
            .insert((id.clone(), path.clone()));
        if let Some(file) = self
            .files
            .lock()
            .expect("no task panics while holding it")
            .get_mut(id)
            .and_then(|map| map.get_mut(path))
        {
            file.editable = false;
        }
    }

    fn ensure_mock_instance(&self, id: &ExternalId) -> Result<(), FileError> {
        if self.lock().contains_key(id) {
            Ok(())
        } else {
            Err(FileError::NotFound("instance".to_owned()))
        }
    }

    fn write_file_entry(
        &self,
        id: &ExternalId,
        path: &RootPath,
        content: &[u8],
        default_permissions: &str,
    ) -> Result<FileEntry, FileError> {
        if path.is_root() {
            return Err(FileError::InvalidPath(path.as_str().to_owned()));
        }
        self.ensure_mock_instance(id)?;

        let protected = self
            .not_editable
            .lock()
            .expect("no task panics while holding it")
            .contains(&(id.clone(), path.clone()));
        if protected {
            return Err(FileError::NotEditable(path.as_str().to_owned()));
        }

        let mut files = self.files.lock().expect("no task panics while holding it");
        let map = files.entry(id.clone()).or_default();
        ensure_parent(map, path)?;
        if map
            .get(path)
            .is_some_and(|existing| existing.kind == FileKind::Directory)
        {
            return Err(FileError::AlreadyExists(path.as_str().to_owned()));
        }

        let permissions = map.get(path).map_or_else(
            || default_permissions.to_owned(),
            |existing| existing.permissions.clone(),
        );
        let file = MockFile {
            kind: FileKind::File,
            content: content.to_vec(),
            permissions,
            modified_at_unix_ms: now_unix_ms(),
            editable: true,
        };
        let entry = entry_for(path, &file);
        map.insert(path.clone(), file);
        Ok(entry)
    }
}

#[async_trait]
impl FileProvider for MockProvider {
    fn supports_files(&self) -> bool {
        true
    }

    async fn list_files(
        &self,
        id: &ExternalId,
        path: &RootPath,
    ) -> Result<Vec<FileEntry>, FileError> {
        self.ensure_mock_instance(id)?;
        let files = self.files.lock().expect("no task panics while holding it");
        let map = files.get(id);

        if !path.is_root() {
            let is_directory = map
                .and_then(|map| map.get(path))
                .is_some_and(|entry| entry.kind == FileKind::Directory);
            if !is_directory {
                return Err(FileError::NotFound(path.as_str().to_owned()));
            }
        }

        let Some(map) = map else {
            return Ok(Vec::new());
        };

        Ok(map
            .iter()
            .filter(|(entry_path, _)| entry_path.parent().as_ref() == Some(path))
            .map(|(entry_path, file)| entry_for(entry_path, file))
            .collect())
    }

    async fn search_files(
        &self,
        id: &ExternalId,
        path: &RootPath,
        pattern: &str,
    ) -> Result<Vec<FileEntry>, FileError> {
        self.ensure_mock_instance(id)?;
        let files = self.files.lock().expect("no task panics while holding it");
        let map = files.get(id);

        if !path.is_root() {
            let is_directory = map
                .and_then(|map| map.get(path))
                .is_some_and(|entry| entry.kind == FileKind::Directory);
            if !is_directory {
                return Err(FileError::NotFound(path.as_str().to_owned()));
            }
        }

        let Some(map) = map else {
            return Ok(Vec::new());
        };

        let prefix = format!("{}/", path.as_str());
        Ok(map
            .iter()
            .filter(|(entry_path, file)| {
                let inside = path.is_root() || entry_path.as_str().starts_with(&prefix);
                let entry = entry_for(entry_path, file);
                inside && (entry.name.contains(pattern) || entry.path.contains(pattern))
            })
            .map(|(entry_path, file)| entry_for(entry_path, file))
            .collect())
    }

    async fn read_file(
        &self,
        id: &ExternalId,
        path: &RootPath,
        max_bytes: u64,
    ) -> Result<FileContent, FileError> {
        self.ensure_mock_instance(id)?;
        let files = self.files.lock().expect("no task panics while holding it");
        let file = files
            .get(id)
            .and_then(|map| map.get(path))
            .ok_or_else(|| FileError::NotFound(path.as_str().to_owned()))?;
        if file.kind != FileKind::File {
            return Err(FileError::Provider(format!(
                "{} is not a regular file",
                path.as_str()
            )));
        }

        let limit = if max_bytes == 0 {
            DEFAULT_READ_LIMIT_BYTES
        } else {
            max_bytes
        };
        let size = u64::try_from(file.content.len()).unwrap_or(u64::MAX);
        if size > limit {
            return Err(FileError::TooLarge(format!(
                "{} is {size} bytes, above the {limit} byte limit",
                path.as_str()
            )));
        }

        Ok(FileContent {
            content: file.content.clone(),
            entry: entry_for(path, file),
        })
    }

    async fn write_file(
        &self,
        id: &ExternalId,
        path: &RootPath,
        content: &[u8],
    ) -> Result<FileEntry, FileError> {
        self.write_file_entry(id, path, content, "644")
    }

    async fn create_directory(
        &self,
        id: &ExternalId,
        path: &RootPath,
    ) -> Result<FileEntry, FileError> {
        if path.is_root() {
            return Err(FileError::AlreadyExists("/".to_owned()));
        }
        self.ensure_mock_instance(id)?;

        let mut files = self.files.lock().expect("no task panics while holding it");
        let map = files.entry(id.clone()).or_default();
        if map.contains_key(path) {
            return Err(FileError::AlreadyExists(path.as_str().to_owned()));
        }
        ensure_parent(map, path)?;

        let directory = MockFile {
            kind: FileKind::Directory,
            content: Vec::new(),
            permissions: "755".to_owned(),
            modified_at_unix_ms: now_unix_ms(),
            editable: false,
        };
        let entry = entry_for(path, &directory);
        map.insert(path.clone(), directory);
        Ok(entry)
    }

    async fn rename_file(
        &self,
        id: &ExternalId,
        source: &RootPath,
        destination: &RootPath,
    ) -> Result<FileEntry, FileError> {
        if source.is_root() || destination.is_root() {
            return Err(FileError::InvalidPath(format!(
                "{} -> {}",
                source.as_str(),
                destination.as_str()
            )));
        }
        self.ensure_mock_instance(id)?;

        let mut files = self.files.lock().expect("no task panics while holding it");
        let map = files.entry(id.clone()).or_default();
        if !map.contains_key(source) {
            return Err(FileError::NotFound(source.as_str().to_owned()));
        }
        if map.contains_key(destination) {
            return Err(FileError::AlreadyExists(destination.as_str().to_owned()));
        }
        ensure_parent(map, destination)?;

        let moved = take_tree(map, source);
        for (old_path, file) in moved {
            map.insert(rebase(source, destination, &old_path), file);
        }

        map.get(destination)
            .map(|file| entry_for(destination, file))
            .ok_or_else(|| FileError::NotFound(destination.as_str().to_owned()))
    }

    async fn copy_file(
        &self,
        id: &ExternalId,
        source: &RootPath,
        destination: &RootPath,
    ) -> Result<FileEntry, FileError> {
        if source.is_root() || destination.is_root() {
            return Err(FileError::InvalidPath(format!(
                "{} -> {}",
                source.as_str(),
                destination.as_str()
            )));
        }
        self.ensure_mock_instance(id)?;

        let mut files = self.files.lock().expect("no task panics while holding it");
        let map = files.entry(id.clone()).or_default();
        if !map.contains_key(source) {
            return Err(FileError::NotFound(source.as_str().to_owned()));
        }
        if map.contains_key(destination) {
            return Err(FileError::AlreadyExists(destination.as_str().to_owned()));
        }
        ensure_parent(map, destination)?;

        let copied: Vec<(RootPath, MockFile)> = map
            .iter()
            .filter(|(entry_path, _)| is_within(source, entry_path))
            .map(|(entry_path, file)| (entry_path.clone(), file.clone()))
            .collect();
        for (old_path, file) in copied {
            map.insert(rebase(source, destination, &old_path), file);
        }

        map.get(destination)
            .map(|file| entry_for(destination, file))
            .ok_or_else(|| FileError::NotFound(destination.as_str().to_owned()))
    }

    async fn delete_files(
        &self,
        id: &ExternalId,
        paths: &[RootPath],
    ) -> Result<Vec<String>, FileError> {
        self.ensure_mock_instance(id)?;

        let mut files = self.files.lock().expect("no task panics while holding it");
        let map = files.entry(id.clone()).or_default();
        let mut targets: Vec<RootPath> = Vec::new();

        for path in paths {
            if path.is_root() {
                return Err(FileError::InvalidPath(path.as_str().to_owned()));
            }
            let text = path.as_str();
            if text.contains('*') || text.contains('?') {
                let Some(parent) = path.parent() else {
                    continue;
                };
                let pattern = path.name().unwrap_or("");
                let mut matched: Vec<RootPath> = map
                    .keys()
                    .filter(|entry_path| {
                        entry_path.parent().as_ref() == Some(&parent)
                            && entry_path
                                .name()
                                .is_some_and(|name| glob_match(pattern, name))
                    })
                    .cloned()
                    .collect();
                targets.append(&mut matched);
            } else if map.contains_key(path) {
                targets.push(path.clone());
            } else {
                return Err(FileError::NotFound(path.as_str().to_owned()));
            }
        }

        let mut deleted = Vec::new();
        for target in targets {
            if deleted.contains(&target.as_str().to_owned()) {
                continue;
            }
            deleted.push(target.as_str().to_owned());
            let removed: Vec<RootPath> = map
                .keys()
                .filter(|entry_path| is_within(&target, entry_path))
                .cloned()
                .collect();
            for entry_path in removed {
                map.remove(&entry_path);
            }
        }
        Ok(deleted)
    }

    async fn chmod_file(
        &self,
        id: &ExternalId,
        path: &RootPath,
        permissions: &str,
    ) -> Result<FileEntry, FileError> {
        validate_permissions(permissions)?;
        self.ensure_mock_instance(id)?;

        let mut files = self.files.lock().expect("no task panics while holding it");
        let file = files
            .get_mut(id)
            .and_then(|map| map.get_mut(path))
            .ok_or_else(|| FileError::NotFound(path.as_str().to_owned()))?;
        permissions.clone_into(&mut file.permissions);
        Ok(entry_for(path, file))
    }

    async fn compress_files(
        &self,
        id: &ExternalId,
        destination: &RootPath,
        sources: &[RootPath],
        _format: &str,
    ) -> Result<FileEntry, FileError> {
        if destination.is_root() {
            return Err(FileError::InvalidPath(destination.as_str().to_owned()));
        }
        if sources.is_empty() {
            return Err(FileError::Provider("no files to compress".to_owned()));
        }
        self.ensure_mock_instance(id)?;

        let mut files = self.files.lock().expect("no task panics while holding it");
        let map = files.entry(id.clone()).or_default();
        if map.contains_key(destination) {
            return Err(FileError::AlreadyExists(destination.as_str().to_owned()));
        }
        ensure_parent(map, destination)?;

        let mut entries: Vec<(RootPath, Vec<u8>)> = Vec::new();
        for source in sources {
            if !map.contains_key(source) {
                return Err(FileError::NotFound(source.as_str().to_owned()));
            }
            for (entry_path, file) in map.iter() {
                if is_within(source, entry_path) && file.kind == FileKind::File {
                    entries.push((entry_path.clone(), file.content.clone()));
                }
            }
        }
        if entries.is_empty() {
            return Err(FileError::Provider("no files to compress".to_owned()));
        }

        let archive = MockFile {
            kind: FileKind::File,
            content: b"leaf-mock-archive".to_vec(),
            permissions: "644".to_owned(),
            modified_at_unix_ms: now_unix_ms(),
            editable: true,
        };
        let entry = entry_for(destination, &archive);
        map.insert(destination.clone(), archive);
        drop(files);

        self.archives
            .lock()
            .expect("no task panics while holding it")
            .insert((id.clone(), destination.clone()), entries);
        Ok(entry)
    }

    async fn decompress_file(
        &self,
        id: &ExternalId,
        source: &RootPath,
        destination: &RootPath,
    ) -> Result<Vec<FileEntry>, FileError> {
        self.ensure_mock_instance(id)?;

        let entries = {
            let files = self.files.lock().expect("no task panics while holding it");
            if !files.get(id).is_some_and(|map| map.contains_key(source)) {
                return Err(FileError::NotFound(source.as_str().to_owned()));
            }
            self.archives
                .lock()
                .expect("no task panics while holding it")
                .get(&(id.clone(), source.clone()))
                .cloned()
                .ok_or_else(|| FileError::Provider("not a mock archive".to_owned()))?
        };

        let mut files = self.files.lock().expect("no task panics while holding it");
        let map = files.entry(id.clone()).or_default();
        if !destination.is_root()
            && !map
                .get(destination)
                .is_some_and(|entry| entry.kind == FileKind::Directory)
        {
            return Err(FileError::NotFound(destination.as_str().to_owned()));
        }

        let mut extracted = Vec::new();
        for (source_path, content) in entries {
            let name = source_path
                .name()
                .ok_or_else(|| FileError::InvalidPath(source_path.as_str().to_owned()))?;
            let target = destination.join(name)?;
            if map.contains_key(&target) {
                return Err(FileError::AlreadyExists(target.as_str().to_owned()));
            }
            let file = MockFile {
                kind: FileKind::File,
                content,
                permissions: "644".to_owned(),
                modified_at_unix_ms: now_unix_ms(),
                editable: true,
            };
            let entry = entry_for(&target, &file);
            map.insert(target, file);
            extracted.push(entry);
        }
        Ok(extracted)
    }

    async fn pull_file(
        &self,
        id: &ExternalId,
        url: &str,
        directory: &RootPath,
        filename: &str,
        _header: &str,
    ) -> Result<FileEntry, FileError> {
        self.ensure_mock_instance(id)?;

        let mut files = self.files.lock().expect("no task panics while holding it");
        let map = files.entry(id.clone()).or_default();
        if !directory.is_root()
            && !map
                .get(directory)
                .is_some_and(|entry| entry.kind == FileKind::Directory)
        {
            return Err(FileError::NotFound(directory.as_str().to_owned()));
        }
        let target = directory.join(filename)?;
        if map.contains_key(&target) {
            return Err(FileError::AlreadyExists(target.as_str().to_owned()));
        }

        let file = MockFile {
            kind: FileKind::File,
            content: format!("pulled from {url}").into_bytes(),
            permissions: "644".to_owned(),
            modified_at_unix_ms: now_unix_ms(),
            editable: true,
        };
        let entry = entry_for(&target, &file);
        map.insert(target, file);
        Ok(entry)
    }

    async fn download_file(
        &self,
        id: &ExternalId,
        path: &RootPath,
        token: &str,
    ) -> Result<Vec<u8>, FileError> {
        self.ensure_mock_instance(id)?;
        if token.trim().is_empty() {
            return Err(FileError::TransferRefused("missing token".to_owned()));
        }
        let files = self.files.lock().expect("no task panics while holding it");
        let file = files
            .get(id)
            .and_then(|map| map.get(path))
            .ok_or_else(|| FileError::NotFound(path.as_str().to_owned()))?;
        if file.kind != FileKind::File {
            return Err(FileError::NotFound(path.as_str().to_owned()));
        }
        Ok(file.content.clone())
    }

    async fn upload_file(
        &self,
        id: &ExternalId,
        path: &RootPath,
        content: &[u8],
        token: &str,
        max_bytes: u64,
    ) -> Result<FileEntry, FileError> {
        if token.trim().is_empty() {
            return Err(FileError::TransferRefused("missing token".to_owned()));
        }
        let limit = if max_bytes == 0 {
            DEFAULT_UPLOAD_LIMIT_BYTES
        } else {
            max_bytes
        };
        let size = u64::try_from(content.len()).unwrap_or(u64::MAX);
        if size > limit {
            return Err(FileError::TooLarge(format!(
                "{} bytes is above the {limit} byte upload limit",
                content.len()
            )));
        }
        self.write_file_entry(id, path, content, "644")
    }
}

#[async_trait]
impl BackupProvider for MockProvider {
    fn supports_backups(&self) -> bool {
        true
    }

    async fn create_backup(
        &self,
        id: &ExternalId,
        request: CreateBackupRequest,
        mut progress: Box<dyn BackupProgressSink>,
    ) -> Result<BackupArchive, DomainError> {
        if !self.lock().contains_key(id) {
            return Err(DomainError::not_found("instance"));
        }
        if request.backup_id.trim().is_empty() {
            return Err(DomainError::validation("backup_id", "must not be blank"));
        }
        if request.name.trim().is_empty() {
            return Err(DomainError::validation("name", "must not be blank"));
        }

        let key = (id.clone(), request.backup_id.clone());
        if self
            .backups
            .lock()
            .expect("no task panics while holding it")
            .contains_key(&key)
        {
            return Err(DomainError::conflict("the backup already exists"));
        }

        progress.step("archiving", Some(50)).await;

        let mut payload = format!("mock-backup:{}:{}", id.as_str(), request.backup_id).into_bytes();
        payload.extend_from_slice(&request.configuration);
        let location = if request.store.location().trim().is_empty() {
            format!("/backups/{}.tar.gz", request.backup_id)
        } else {
            request.store.location().to_owned()
        };
        let archive = BackupArchive {
            backup_id: request.backup_id.clone(),
            status: BackupStatus::Successful,
            size_bytes: u64::try_from(payload.len()).unwrap_or(u64::MAX).max(1),
            checksum: mock_checksum(&payload),
            location,
            completed_at_unix_ms: now_unix_ms(),
        };

        self.backups
            .lock()
            .expect("no task panics while holding it")
            .insert(
                key,
                MockBackup {
                    archive: archive.clone(),
                    store: request.store,
                    payload,
                },
            );
        Ok(archive)
    }

    async fn download_backup(
        &self,
        id: &ExternalId,
        request: DownloadBackupRequest,
    ) -> Result<Vec<u8>, DomainError> {
        if !self.lock().contains_key(id) {
            return Err(DomainError::not_found("instance"));
        }
        request.store.require_location()?;
        let key = (id.clone(), request.backup_id);
        let backups = self
            .backups
            .lock()
            .expect("no task panics while holding it");
        let stored = backups
            .get(&key)
            .ok_or_else(|| DomainError::not_found("backup"))?;
        if stored.store.schema() != request.store.schema()
            || stored.archive.location != request.store.location()
        {
            return Err(DomainError::not_found("backup"));
        }
        Ok(stored.payload.clone())
    }

    async fn delete_backup(
        &self,
        id: &ExternalId,
        request: DeleteBackupRequest,
    ) -> Result<(), DomainError> {
        if !self.lock().contains_key(id) {
            return Err(DomainError::not_found("instance"));
        }
        request.store.require_location()?;

        let key = (id.clone(), request.backup_id);
        let mut backups = self
            .backups
            .lock()
            .expect("no task panics while holding it");
        let stored = backups
            .get(&key)
            .ok_or_else(|| DomainError::not_found("backup"))?;
        if stored.store.schema() != request.store.schema()
            || stored.archive.location != request.store.location()
        {
            return Err(DomainError::not_found("backup"));
        }
        backups.remove(&key);
        Ok(())
    }

    async fn restore_backup(
        &self,
        id: &ExternalId,
        request: RestoreBackupRequest,
    ) -> Result<(), DomainError> {
        if !self.lock().contains_key(id) {
            return Err(DomainError::not_found("instance"));
        }
        request.store.require_location()?;

        if !request.backup_id.is_empty() {
            let key = (id.clone(), request.backup_id);
            let backups = self
                .backups
                .lock()
                .expect("no task panics while holding it");
            let stored = backups
                .get(&key)
                .ok_or_else(|| DomainError::not_found("backup"))?;
            if stored.store.schema() != request.store.schema()
                || stored.archive.location != request.store.location()
            {
                return Err(DomainError::not_found("backup"));
            }
            if stored.archive.status != BackupStatus::Successful {
                return Err(DomainError::conflict(
                    "only a successful backup can be restored",
                ));
            }
        }

        if request.truncate {
            self.files
                .lock()
                .expect("no task panics while holding it")
                .remove(id);
        }
        Ok(())
    }

    async fn restore_backup_from_url(
        &self,
        id: &ExternalId,
        url: &str,
        truncate: bool,
    ) -> Result<(), DomainError> {
        if !self.lock().contains_key(id) {
            return Err(DomainError::not_found("instance"));
        }
        if url.trim().is_empty() {
            return Err(DomainError::validation("url", "must not be blank"));
        }
        if truncate {
            self.files
                .lock()
                .expect("no task panics while holding it")
                .remove(id);
        }
        Ok(())
    }

    async fn stream_backup_download(
        &self,
        id: &ExternalId,
        request: DownloadBackupRequest,
    ) -> Result<crate::backups::BackupChunkStream, DomainError> {
        let payload = self.download_backup(id, request).await?;
        Ok(Box::pin(futures::stream::iter(vec![Ok(payload)])))
    }

    async fn stream_backup_upload(
        &self,
        id: &ExternalId,
        request: CreateBackupRequest,
    ) -> Result<Box<dyn crate::backups::BackupUploadSink>, DomainError> {
        if !self.lock().contains_key(id) {
            return Err(DomainError::not_found("instance"));
        }
        request.store.require_location()?;
        Ok(Box::new(MockBackupUpload {
            backups: Arc::clone(&self.backups),
            id: id.clone(),
            request,
            content: Vec::new(),
        }))
    }
}

struct MockBackupUpload {
    backups: Arc<Mutex<BTreeMap<(ExternalId, String), MockBackup>>>,
    id: ExternalId,
    request: CreateBackupRequest,
    content: Vec<u8>,
}

#[async_trait]
impl crate::backups::BackupUploadSink for MockBackupUpload {
    async fn write(&mut self, chunk: &[u8]) -> Result<(), DomainError> {
        self.content.extend_from_slice(chunk);
        Ok(())
    }

    async fn commit(self: Box<Self>) -> Result<BackupArchive, DomainError> {
        use sha2::Digest as _;

        let MockBackupUpload {
            backups,
            id,
            request,
            content,
        } = *self;
        let mut hasher = sha2::Sha256::new();
        hasher.update(&content);
        let mut checksum = String::with_capacity(64);
        for byte in hasher.finalize() {
            use std::fmt::Write as _;
            let _ = write!(checksum, "{byte:02x}");
        }
        let location = if request.store.location().trim().is_empty() {
            format!("/backups/{}.tar.gz", request.backup_id)
        } else {
            request.store.location().to_owned()
        };
        let archive = BackupArchive {
            backup_id: request.backup_id.clone(),
            status: BackupStatus::Successful,
            size_bytes: u64::try_from(content.len()).unwrap_or(u64::MAX),
            checksum,
            location,
            completed_at_unix_ms: now_unix_ms(),
        };
        backups
            .lock()
            .expect("no task panics while holding it")
            .insert(
                (id, request.backup_id),
                MockBackup {
                    archive: archive.clone(),
                    store: request.store,
                    payload: content,
                },
            );
        Ok(archive)
    }

    async fn discard(self: Box<Self>) {}
}

#[async_trait]
impl TransferProvider for MockProvider {
    fn supports_transfers(&self) -> bool {
        true
    }

    async fn export_instance(
        &self,
        id: &ExternalId,
        _request: ExportRequest,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<Vec<u8>, DomainError> {
        if let Some(reason) = &self.export_failure {
            return Err(DomainError::unavailable(reason.clone()));
        }
        progress.step("exporting the instance", Some(40)).await;
        let archive = {
            let instances = self.lock();
            let instance = instances
                .get(id)
                .ok_or_else(|| DomainError::not_found("instance"))?;
            let files = self.files.lock().expect("no task panics while holding it");
            let empty = BTreeMap::new();
            let files = files.get(id).unwrap_or(&empty);
            encode_mock_archive(instance, files)
        };
        progress.step("exported", Some(100)).await;
        Ok(archive)
    }

    async fn import_instance(
        &self,
        id: &ExternalId,
        _request: ImportRequest,
        archive: &[u8],
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        progress.step("importing the instance", Some(40)).await;
        let (instance, files) = decode_mock_archive(archive)?;
        self.lock().insert(id.clone(), instance);
        self.files
            .lock()
            .expect("no task panics while holding it")
            .insert(id.clone(), files);
        progress.step("imported", Some(100)).await;
        Ok(())
    }
}

const MOCK_ARCHIVE_MAGIC: &[u8] = b"leaf-mock-transfer-v1";

fn encode_mock_archive(instance: &MockInstance, files: &BTreeMap<RootPath, MockFile>) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(MOCK_ARCHIVE_MAGIC);
    push_str(&mut out, instance.state.as_str());
    push_str(&mut out, instance.spec.kind().as_str());
    out.extend_from_slice(&instance.spec.cores().to_le_bytes());
    out.extend_from_slice(&instance.spec.memory_mb().to_le_bytes());
    out.extend_from_slice(&instance.spec.disk_gb().to_le_bytes());
    push_str(&mut out, instance.spec.image());
    push_len(&mut out, instance.spec.extras().len());
    for (key, value) in instance.spec.extras() {
        push_str(&mut out, key);
        push_str(&mut out, value);
    }
    push_len(&mut out, files.len());
    for (path, file) in files {
        push_str(&mut out, path.as_str());
        out.push(match file.kind {
            FileKind::File => 0,
            FileKind::Directory => 1,
            FileKind::Symlink => 2,
        });
        push_bytes(&mut out, &file.content);
        push_str(&mut out, &file.permissions);
        out.extend_from_slice(&file.modified_at_unix_ms.to_le_bytes());
        out.push(u8::from(file.editable));
    }
    out
}

fn push_len(out: &mut Vec<u8>, len: usize) {
    let len = u32::try_from(len).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_le_bytes());
}

fn push_str(out: &mut Vec<u8>, text: &str) {
    push_bytes(out, text.as_bytes());
}

fn push_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    push_len(out, bytes.len());
    out.extend_from_slice(bytes);
}

struct MockArchiveReader<'a> {
    bytes: &'a [u8],
    cursor: usize,
}

impl<'a> MockArchiveReader<'a> {
    fn new(bytes: &'a [u8]) -> Result<Self, DomainError> {
        if !bytes.starts_with(MOCK_ARCHIVE_MAGIC) {
            return Err(DomainError::validation(
                "archive",
                "not a mock transfer archive",
            ));
        }
        Ok(Self {
            bytes,
            cursor: MOCK_ARCHIVE_MAGIC.len(),
        })
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8], DomainError> {
        let end = self
            .cursor
            .checked_add(len)
            .ok_or_else(|| DomainError::validation("archive", "truncated"))?;
        let slice = self
            .bytes
            .get(self.cursor..end)
            .ok_or_else(|| DomainError::validation("archive", "truncated"))?;
        self.cursor = end;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, DomainError> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, DomainError> {
        let bytes: [u8; 4] = self
            .take(4)?
            .try_into()
            .map_err(|_| DomainError::validation("archive", "truncated"))?;
        Ok(u32::from_le_bytes(bytes))
    }

    fn u64(&mut self) -> Result<u64, DomainError> {
        let bytes: [u8; 8] = self
            .take(8)?
            .try_into()
            .map_err(|_| DomainError::validation("archive", "truncated"))?;
        Ok(u64::from_le_bytes(bytes))
    }

    fn i64(&mut self) -> Result<i64, DomainError> {
        let bytes: [u8; 8] = self
            .take(8)?
            .try_into()
            .map_err(|_| DomainError::validation("archive", "truncated"))?;
        Ok(i64::from_le_bytes(bytes))
    }

    fn len(&mut self) -> Result<usize, DomainError> {
        usize::try_from(self.u32()?)
            .map_err(|_| DomainError::validation("archive", "invalid length"))
    }

    fn bytes(&mut self) -> Result<Vec<u8>, DomainError> {
        let len = self.len()?;
        Ok(self.take(len)?.to_vec())
    }

    fn string(&mut self) -> Result<String, DomainError> {
        let len = self.len()?;
        let slice = self.take(len)?;
        String::from_utf8(slice.to_vec())
            .map_err(|_| DomainError::validation("archive", "invalid text"))
    }

    fn finish(&self) -> Result<(), DomainError> {
        if self.cursor == self.bytes.len() {
            Ok(())
        } else {
            Err(DomainError::validation("archive", "trailing bytes"))
        }
    }
}

fn decode_mock_archive(
    archive: &[u8],
) -> Result<(MockInstance, BTreeMap<RootPath, MockFile>), DomainError> {
    let mut reader = MockArchiveReader::new(archive)?;
    let state = match reader.string()?.as_str() {
        "provisioning" => InstanceState::Provisioning,
        "running" => InstanceState::Running,
        "stopped" => InstanceState::Stopped,
        "error" => InstanceState::Error,
        "deleting" => InstanceState::Deleting,
        other => {
            return Err(DomainError::validation(
                "archive",
                format!("unknown instance state `{other}`"),
            ));
        }
    };
    let kind = reader.string()?.parse::<InstanceKind>()?;
    let cores = reader.u32()?;
    let memory_mb = reader.u64()?;
    let disk_gb = reader.u64()?;
    let image = reader.string()?;
    let extra_count = reader.len()?;
    let mut extras = BTreeMap::new();
    for _ in 0..extra_count {
        let key = reader.string()?;
        let value = reader.string()?;
        extras.insert(key, value);
    }
    let spec = InstanceSpec::new(kind, cores, memory_mb, disk_gb, image, extras)?;
    let file_count = reader.len()?;
    let mut files = BTreeMap::new();
    for _ in 0..file_count {
        let path = RootPath::parse(&reader.string()?)
            .map_err(|error| DomainError::validation("archive", error.to_string()))?;
        let kind = match reader.u8()? {
            0 => FileKind::File,
            1 => FileKind::Directory,
            2 => FileKind::Symlink,
            other => {
                return Err(DomainError::validation(
                    "archive",
                    format!("unknown file kind `{other}`"),
                ));
            }
        };
        let content = reader.bytes()?;
        let permissions = reader.string()?;
        let modified_at_unix_ms = reader.i64()?;
        let editable = reader.u8()? != 0;
        files.insert(
            path,
            MockFile {
                kind,
                content,
                permissions,
                modified_at_unix_ms,
                editable,
            },
        );
    }
    reader.finish()?;
    Ok((
        MockInstance {
            state,
            spec,
            config: None,
            config_applications: 0,
            suspended: false,
            install_logs: String::new(),
        },
        files,
    ))
}

fn entry_for(path: &RootPath, file: &MockFile) -> FileEntry {
    FileEntry {
        path: path.as_str().to_owned(),
        name: path.name().unwrap_or("/").to_owned(),
        kind: file.kind,
        size_bytes: if file.kind == FileKind::File {
            u64::try_from(file.content.len()).unwrap_or(u64::MAX)
        } else {
            0
        },
        permissions: file.permissions.clone(),
        modified_at_unix_ms: file.modified_at_unix_ms,
        editable: file.editable,
    }
}

fn ensure_parent(map: &BTreeMap<RootPath, MockFile>, path: &RootPath) -> Result<(), FileError> {
    let Some(parent) = path.parent() else {
        return Err(FileError::InvalidPath(path.as_str().to_owned()));
    };
    if parent.is_root() {
        return Ok(());
    }
    match map.get(&parent) {
        Some(entry) if entry.kind == FileKind::Directory => Ok(()),
        _ => Err(FileError::NotFound(parent.as_str().to_owned())),
    }
}

fn is_within(base: &RootPath, candidate: &RootPath) -> bool {
    if base == candidate {
        return true;
    }
    candidate
        .as_str()
        .strip_prefix(&format!("{}/", base.as_str()))
        .is_some()
}

fn take_tree(map: &mut BTreeMap<RootPath, MockFile>, base: &RootPath) -> Vec<(RootPath, MockFile)> {
    let keys: Vec<RootPath> = map
        .keys()
        .filter(|entry_path| is_within(base, entry_path))
        .cloned()
        .collect();
    keys.into_iter()
        .filter_map(|entry_path| map.remove(&entry_path).map(|file| (entry_path, file)))
        .collect()
}

fn rebase(source: &RootPath, destination: &RootPath, path: &RootPath) -> RootPath {
    if path == source {
        return destination.clone();
    }
    let prefix = format!("{}/", source.as_str());
    let suffix = path.as_str().strip_prefix(&prefix).unwrap_or("");
    let candidate = format!("{}/{}", destination.as_str(), suffix);
    RootPath::parse(&candidate).unwrap_or_else(|_| destination.clone())
}

fn glob_match(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let (mut p, mut t) = (0, 0);
    let (mut star, mut mark) = (None, 0);

    while t < text.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == text[t]) {
            p += 1;
            t += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some(p);
            p += 1;
            mark = t;
        } else if let Some(star_index) = star {
            p = star_index + 1;
            mark += 1;
            t = mark;
        } else {
            return false;
        }
    }

    while p < pattern.len() && pattern[p] == '*' {
        p += 1;
    }
    p == pattern.len()
}

fn now_unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
        })
}

fn mock_checksum(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("fnv1a64:{hash:016x}")
}
/// Echo bytes with every bare LF or CR turned into a CRLF pair, the line
/// ending a browser terminal renders as a new line.
fn terminal_newlines(bytes: &[u8]) -> Vec<u8> {
    let mut echo = Vec::with_capacity(bytes.len() + 4);
    let mut previous_ends_cr = false;

    for &byte in bytes {
        match byte {
            // The LF of a pair the terminal already carries is kept as is.
            b'\n' if previous_ends_cr => {
                echo.push(b'\n');
                previous_ends_cr = false;
            }
            b'\n' => echo.extend_from_slice(b"\r\n"),
            b'\r' => {
                echo.push(b'\r');
                previous_ends_cr = true;
            }
            _ => echo.push(byte),
        }

        if byte != b'\r' {
            previous_ends_cr = false;
        }
    }

    // A chunk that ends on the Enter key's bare CR still owes the line feed.
    if previous_ends_cr {
        echo.push(b'\n');
    }

    echo
}

/// A shared mock, for tests that assert after the registry took ownership.
#[must_use]
pub fn mock_provider(kinds: &[InstanceKind]) -> Arc<MockProvider> {
    Arc::new(MockProvider::serving(kinds))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn mock_provider_lists_the_curated_os_image_catalog() {
        let provider = MockProvider::every_kind();
        assert!(provider.supports_os_images());

        let images = provider
            .list_os_images()
            .await
            .expect("the mock serves OS images");

        assert_eq!(
            images,
            vec![
                OsImage {
                    alias: "debian/12".to_owned(),
                    distribution: "Debian".to_owned(),
                    release: "bookworm".to_owned(),
                    variant: "default".to_owned(),
                    architecture: "amd64".to_owned(),
                    vm: true,
                    container: true,
                },
                OsImage {
                    alias: "ubuntu/24.04/cloud".to_owned(),
                    distribution: "Ubuntu".to_owned(),
                    release: "noble".to_owned(),
                    variant: "cloud".to_owned(),
                    architecture: "amd64".to_owned(),
                    vm: true,
                    container: true,
                },
                OsImage {
                    alias: "alpine/3.22".to_owned(),
                    distribution: "Alpine".to_owned(),
                    release: "3.22".to_owned(),
                    variant: "default".to_owned(),
                    architecture: "amd64".to_owned(),
                    vm: true,
                    container: true,
                },
            ]
        );
    }
}
