//! The mock provider: a development backend that needs no Incus or Wings.
//!
//! It simulates provisioning with streamed progress, emits stats on demand and
//! echoes console input, so `just agent --mock`, the service tests and the E2E
//! flow all have a backend that behaves like a real one from the panel's side.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use futures::stream;
use leaf_kernel::error::DomainError;
use tokio::sync::mpsc;

use crate::console::{ConsoleProvider, VncSession};
use crate::exec::{ExecOutput, ExecProvider};
use crate::kind::InstanceKind;
use crate::lifecycle::{
    CloneRequest, LifecycleProvider, MigrateDiskRequest, MigrateRequest, RebuildRequest,
    ResizeRequest,
};
use crate::media::{MediaDownload, MediaEntry, MediaKind, MediaProvider};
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
    passthrough: Mutex<Vec<PassthroughDeviceInfo>>,
    vnc_passwords: Mutex<BTreeMap<ExternalId, String>>,
    firewall_rules: Mutex<BTreeMap<ExternalId, Vec<FirewallRuleSpec>>>,
    bandwidth: Mutex<BTreeMap<ExternalId, BandwidthUsage>>,
    executed: Mutex<Vec<(ExternalId, Vec<String>)>>,
}

#[derive(Debug, Clone)]
struct MockInstance {
    state: InstanceState,
    spec: InstanceSpec,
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
        }
    }

    /// A mock serving every kind: the default mode of `just agent`.
    #[must_use]
    pub fn every_kind() -> Self {
        Self::serving(&InstanceKind::all())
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
}

#[async_trait]
impl InstanceProvider for MockProvider {
    fn kinds(&self) -> &[InstanceKind] {
        &self.kinds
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
            disk_used_gb: instance.spec.disk_gb() / 2,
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
        let extras = instance.spec.extras().clone();
        let spec = InstanceSpec::new(
            instance.spec.kind(),
            instance.spec.cores(),
            instance.spec.memory_mb(),
            size_gb,
            instance.spec.image(),
            extras,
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
            let extras = instance.spec.extras().clone();
            instance.spec = InstanceSpec::new(
                instance.spec.kind(),
                request.cores,
                request.memory_mb,
                request.disk_gb,
                instance.spec.image(),
                extras,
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
