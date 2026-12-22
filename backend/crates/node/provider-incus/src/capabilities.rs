//! Capability traits on [`IncusProvider`]: media, storage, lifecycle, network,
//! console and passthrough over the Incus REST API.
//!
//! Every call maps to the daemon's own REST surface through [`IncusApi::request`],
//! so a fake transport can assert the exact requests a provider sends. An
//! operation Incus does not expose answers [`DomainError::Unsupported`].

use agent_core::InstanceKind;
use agent_core::backups::{
    BackupArchive, BackupProgressSink, BackupProvider, BackupStatus, BackupStore,
    CreateBackupRequest, DeleteBackupRequest, DownloadBackupRequest, RestoreBackupRequest,
    STORE_NODE_LOCAL,
};
use agent_core::console::{ConsoleProvider, VncSession};
use agent_core::exec::{ExecOutput, ExecProvider};
use agent_core::lifecycle::{
    CloneRequest, InstanceConfiguration, LifecycleProvider, MigrateDiskRequest, MigrateRequest,
    RebuildRequest, ResizeRequest,
};
use agent_core::media::{MediaDownload, MediaEntry, MediaKind, MediaProvider, OsImage};
use agent_core::network::{
    BandwidthUsage, FirewallRuleSpec, NetworkProvider, VpcSubnetConfig, VpcTunnelConfig,
};
use agent_core::passthrough::PassthroughProvider;
use agent_core::provider::{ExternalId, ProgressSink};
use agent_core::storage::{
    DiskResizeResult, OrphanedDiskInfo, PoolConfig, PoolInfo, RaidArrayInfo, SmartDiskInfo,
    StorageProvider, VolumeInfo,
};
use agent_core::transfer::{ExportRequest, ImportRequest, TransferProvider};
use async_trait::async_trait;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use leaf_kernel::error::DomainError;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::api::{IncusError, image_source};
use crate::catalog::{IMAGES_SERVER, simplestreams_arch};
use crate::provider::{ActiveTransfer, IncusProvider, TransferKind};

/// The Incus image type an instance kind downloads; a shared catalog alias
/// publishes both a container and a virtual-machine image under one name.
fn image_type(kind: InstanceKind) -> &'static str {
    match kind {
        InstanceKind::Vm => "virtual-machine",
        InstanceKind::Container | InstanceKind::Game => "container",
    }
}

/// Whether an image entry answers to the id: its fingerprint or one of its
/// aliases.
fn image_matches(entry: &Value, id: &str) -> bool {
    if entry.get("fingerprint").and_then(Value::as_str) == Some(id) {
        return true;
    }
    entry
        .get("aliases")
        .and_then(Value::as_array)
        .is_some_and(|aliases| {
            aliases
                .iter()
                .any(|alias| alias.get("name").and_then(Value::as_str) == Some(id))
        })
}

/// Turn an Incus failure into the domain's vocabulary, with unsupported for 501.
fn domain_error(error: &IncusError) -> DomainError {
    match error {
        IncusError::Refused { status: 501, .. } => DomainError::unsupported(error.to_string()),
        IncusError::Refused { status, .. } if *status == 404 => DomainError::not_found("resource"),
        IncusError::Refused { status, detail } if *status == 409 => {
            DomainError::conflict(detail.clone())
        }
        IncusError::Refused { detail, .. } | IncusError::Transport(detail) => {
            DomainError::unavailable(detail.clone())
        }
    }
}

/// The Incus backup name for a panel backup id.
///
/// Incus names a backup inside its instance, so the panel's id is mapped to a
/// stable, prefixed name with only the characters Incus accepts.
fn backup_name(backup_id: &str) -> String {
    let mut name = String::with_capacity(backup_id.len() + 12);
    name.push_str("leaf-backup-");
    for ch in backup_id.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            name.push(ch);
        } else {
            name.push('-');
        }
    }
    name
}

/// The Incus backup name a delete, restore, or download addresses.
fn backup_name_for(backup_id: &str, location: &str) -> Result<String, DomainError> {
    if !backup_id.trim().is_empty() {
        return Ok(backup_name(backup_id));
    }
    let name = location.rsplit('/').next().unwrap_or_default().trim();
    if name.is_empty() {
        return Err(DomainError::validation("location", "must name a backup"));
    }
    Ok(name.to_owned())
}

/// Incus keeps backups inside the daemon on its node.
fn require_node_local_store(store: &BackupStore) -> Result<(), DomainError> {
    if store.schema() == STORE_NODE_LOCAL {
        Ok(())
    } else {
        Err(DomainError::unsupported(format!(
            "backup store schema `{}` on incus",
            store.schema()
        )))
    }
}

/// The SHA-256 checksum of an archive as lowercase hex.
fn sha256_hex(bytes: &[u8]) -> String {
    let mut checksum = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        use std::fmt::Write as _;
        let _ = write!(checksum, "{byte:02x}");
    }
    checksum
}

/// The current time in milliseconds since the Unix epoch.
fn now_unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
        })
}

/// The Incus name of an instance, refusing an unknown one before the store is
/// inspected.
async fn instance_name(provider: &IncusProvider, id: &ExternalId) -> Result<String, DomainError> {
    let name = IncusProvider::name_of(id);
    provider
        .api()
        .request("GET", &format!("/instances/{name}"), None)
        .await
        .map_err(|error| domain_error(&error))?;
    Ok(name)
}

/// The metadata array of a recursive list response.
pub(crate) fn metadata_array(response: &Value) -> Vec<Value> {
    response
        .get("metadata")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// Read one string field from a JSON object.
pub(crate) fn string_field(value: &Value, field: &str) -> String {
    value
        .get(field)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// The CD-ROM device name for a slot.
fn cdrom_device(slot: &str) -> &'static str {
    if slot == "secondary" {
        "cdrom2"
    } else {
        "cdrom"
    }
}

/// Parse an Incus size string like `10GiB` into gigabytes.
fn parse_gib(text: &str) -> Option<u64> {
    text.strip_suffix("GiB")
        .and_then(|value| value.parse().ok())
}

/// The display name of an Incus media entry: an image's first alias, else its
/// description or legacy name; a custom volume's own name.
fn media_name(entry: &Value, kind: MediaKind) -> String {
    if kind == MediaKind::Iso {
        return string_field(entry, "name");
    }
    entry
        .get("aliases")
        .and_then(Value::as_array)
        .and_then(|aliases| aliases.first())
        .and_then(|alias| alias.get("name"))
        .and_then(Value::as_str)
        .or_else(|| {
            entry
                .get("properties")
                .and_then(|properties| properties.get("description"))
                .and_then(Value::as_str)
        })
        .map_or_else(|| string_field(entry, "name"), str::to_owned)
}

#[async_trait]
impl MediaProvider for IncusProvider {
    fn supports_media(&self) -> bool {
        true
    }

    fn supports_os_images(&self) -> bool {
        true
    }

    async fn list_os_images(&self) -> Result<Vec<OsImage>, DomainError> {
        let info = self.api().request("GET", "", None).await.map_err(|error| {
            DomainError::unavailable(format!("cannot read the incus environment: {error}"))
        })?;
        let architecture =
            crate::catalog::node_architecture(&info).unwrap_or(std::env::consts::ARCH);
        let architecture = simplestreams_arch(architecture);
        let body = self
            .fetcher()
            .fetch(&format!("{IMAGES_SERVER}/streams/v1/images.json"), "")
            .await
            .map_err(|reason| {
                DomainError::unavailable(format!("cannot fetch the incus image catalog: {reason}"))
            })?;

        crate::catalog::parse_images(&body, architecture).map_err(DomainError::unavailable)
    }

    async fn list_media(&self, kind: MediaKind) -> Result<Vec<MediaEntry>, DomainError> {
        let (path, media_kind) = match kind {
            MediaKind::Template => ("/images?recursion=1", MediaKind::Template),
            MediaKind::Iso => (
                "/storage-pools/leaf/volumes/custom?recursion=1",
                MediaKind::Iso,
            ),
        };
        let response = self
            .api()
            .request("GET", path, None)
            .await
            .map_err(|error| domain_error(&error))?;

        Ok(metadata_array(&response)
            .into_iter()
            .map(|entry| MediaEntry {
                id: ExternalId::new(
                    entry
                        .get("fingerprint")
                        .or_else(|| entry.get("name"))
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                ),
                name: media_name(&entry, media_kind),
                kind: media_kind,
                available: true,
                size_bytes: entry.get("size").and_then(Value::as_u64).unwrap_or(0),
            })
            .collect())
    }

    async fn download_media(
        &self,
        request: MediaDownload,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError> {
        let incus_image = request.source_kind == "incus";
        progress.step("requesting the image", Some(10)).await;
        let (path, body) = match request.kind {
            MediaKind::Template if incus_image => {
                let mut source = json!({
                    "type": "image",
                    "mode": "pull",
                    "protocol": "simplestreams",
                    "server": IMAGES_SERVER,
                    "alias": request.source,
                });
                if let Some(kind) = request.instance_kind
                    && let Some(object) = source.as_object_mut()
                {
                    object.insert("image_type".to_owned(), json!(image_type(kind)));
                }
                (
                    "/images",
                    json!({
                        "aliases": [{ "name": request.name }],
                        "source": source,
                    }),
                )
            }
            MediaKind::Template => (
                "/images",
                json!({
                    "source": { "type": "url", "url": request.source },
                    // The alias is created with the image, so the template name
                    // resolves as the instance image even though the download is
                    // an async operation whose final body carries no fingerprint.
                    "aliases": [{ "name": request.name }],
                }),
            ),
            MediaKind::Iso => (
                "/storage-pools/leaf/volumes/custom",
                json!({
                    "name": request.name,
                    "source": { "type": "url", "url": request.source },
                }),
            ),
        };
        let response = self
            .api()
            .request("POST", path, Some(body))
            .await
            .map_err(|error| domain_error(&error))?;
        let id = response
            .get("metadata")
            .and_then(|metadata| metadata.get("fingerprint").or_else(|| metadata.get("name")))
            .and_then(Value::as_str)
            .map_or_else(|| request.id.as_str().to_owned(), str::to_owned);
        progress.step("downloaded", Some(100)).await;
        Ok(ExternalId::new(id))
    }

    async fn delete_media(&self, kind: MediaKind, id: &ExternalId) -> Result<(), DomainError> {
        let path = match kind {
            // Incus addresses images by fingerprint; the panel knows a
            // template by the alias name it created at download.
            MediaKind::Template => {
                let response = self
                    .api()
                    .request("GET", "/images?recursion=1", None)
                    .await
                    .map_err(|error| domain_error(&error))?;
                let fingerprint = metadata_array(&response)
                    .into_iter()
                    .find(|entry| image_matches(entry, id.as_str()))
                    .and_then(|entry| {
                        entry
                            .get("fingerprint")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    })
                    .ok_or_else(|| DomainError::not_found("image"))?;
                format!("/images/{fingerprint}")
            }
            MediaKind::Iso => format!("/storage-pools/leaf/volumes/custom/{}", id.as_str()),
        };
        self.api()
            .request("DELETE", &path, None)
            .await
            .map_err(|error| domain_error(&error))
            .map(|_| ())
    }

    async fn create_template(
        &self,
        id: &ExternalId,
        name: &str,
        description: &str,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError> {
        progress.step("snapshotting the instance", Some(30)).await;
        let snapshot = "leaf-template";
        let instance = IncusProvider::name_of(id);
        self.api()
            .request(
                "POST",
                &format!("/instances/{instance}/snapshots"),
                Some(json!({ "name": snapshot })),
            )
            .await
            .map_err(|error| domain_error(&error))?;
        progress.step("publishing the image", Some(70)).await;
        let response = self
            .api()
            .request(
                "POST",
                "/images",
                Some(json!({
                    "aliases": [{ "name": name }],
                    "properties": { "description": description },
                    "source": {
                        "type": "snapshot",
                        "name": format!("{instance}/{snapshot}"),
                    },
                })),
            )
            .await
            .map_err(|error| domain_error(&error))?;
        let fingerprint = response
            .get("metadata")
            .and_then(|metadata| metadata.get("fingerprint"))
            .and_then(Value::as_str)
            .unwrap_or(name);
        progress.step("published", Some(100)).await;
        Ok(ExternalId::new(fingerprint))
    }

    async fn attach_iso(
        &self,
        id: &ExternalId,
        iso_id: &ExternalId,
        slot: &str,
        boot: bool,
    ) -> Result<(), DomainError> {
        let device = cdrom_device(slot);
        let body = json!({
            "devices": {
                (device): {
                    "type": "disk",
                    "source": iso_id.as_str(),
                    "path": "",
                    "pool": "leaf",
                    "boot.priority": i32::from(boot),
                },
            },
        });
        self.api()
            .request(
                "PATCH",
                &format!("/instances/{}", IncusProvider::name_of(id)),
                Some(body),
            )
            .await
            .map_err(|error| domain_error(&error))
            .map(|_| ())
    }

    async fn detach_iso(&self, id: &ExternalId, slot: &str) -> Result<(), DomainError> {
        let device = cdrom_device(slot);
        let body = json!({ "devices": { (device): Value::Null } });
        self.api()
            .request(
                "PATCH",
                &format!("/instances/{}", IncusProvider::name_of(id)),
                Some(body),
            )
            .await
            .map_err(|error| domain_error(&error))
            .map(|_| ())
    }
}

#[async_trait]
impl StorageProvider for IncusProvider {
    fn supports_storage(&self) -> bool {
        true
    }

    async fn list_pools(&self) -> Result<Vec<PoolInfo>, DomainError> {
        let response = self
            .api()
            .request("GET", "/storage-pools?recursion=1", None)
            .await
            .map_err(|error| domain_error(&error))?;
        Ok(metadata_array(&response)
            .iter()
            .map(crate::pool::parse_pool_info)
            .collect())
    }

    async fn pool_config(&self, name: &str) -> Result<PoolConfig, DomainError> {
        let response = self
            .api()
            .request("GET", &format!("/storage-pools/{name}"), None)
            .await
            .map_err(|error| crate::pool::pool_error(&error))?;
        let metadata = response
            .get("metadata")
            .ok_or_else(|| DomainError::unavailable("the answer carries no storage pool"))?;
        Ok(crate::pool::parse_pool_config(metadata))
    }

    async fn create_pool(&self, pool: &PoolConfig) -> Result<PoolConfig, DomainError> {
        if pool.name.trim().is_empty() {
            return Err(DomainError::validation("name", "must not be blank"));
        }
        if pool.driver.trim().is_empty() {
            return Err(DomainError::validation("driver", "must not be blank"));
        }
        let body = json!({
            "name": pool.name,
            "driver": pool.driver,
            "config": pool.request_configuration(),
        });
        self.api()
            .request("POST", "/storage-pools", Some(body))
            .await
            .map_err(|error| crate::pool::pool_error(&error))?;
        Ok(PoolConfig {
            total_bytes: None,
            used_bytes: None,
            ..pool.clone()
        })
    }

    async fn update_pool(&self, pool: &PoolConfig) -> Result<PoolConfig, DomainError> {
        if pool.name.trim().is_empty() {
            return Err(DomainError::validation("name", "must not be blank"));
        }
        let body = json!({ "config": pool.request_configuration() });
        self.api()
            .request("PUT", &format!("/storage-pools/{}", pool.name), Some(body))
            .await
            .map_err(|error| crate::pool::pool_error(&error))?;
        Ok(pool.clone())
    }

    async fn delete_pool(&self, name: &str) -> Result<(), DomainError> {
        self.api()
            .request("DELETE", &format!("/storage-pools/{name}"), None)
            .await
            .map_err(|error| crate::pool::pool_error(&error))
            .map(|_| ())
    }

    async fn create_volume(
        &self,
        pool: &str,
        name: &str,
        size_gb: u64,
    ) -> Result<VolumeInfo, DomainError> {
        self.api()
            .request(
                "POST",
                &format!("/storage-pools/{pool}/volumes/custom"),
                Some(json!({
                    "name": name,
                    "type": "custom",
                    "config": { "size": format!("{size_gb}GiB") },
                })),
            )
            .await
            .map_err(|error| domain_error(&error))?;
        Ok(VolumeInfo {
            name: name.to_owned(),
            pool: pool.to_owned(),
            size_gb,
            attached_to: None,
        })
    }

    async fn delete_volume(&self, pool: &str, name: &str) -> Result<(), DomainError> {
        self.api()
            .request(
                "DELETE",
                &format!("/storage-pools/{pool}/volumes/custom/{name}"),
                None,
            )
            .await
            .map_err(|error| domain_error(&error))
            .map(|_| ())
    }

    async fn resize_volume(
        &self,
        pool: &str,
        name: &str,
        size_gb: u64,
    ) -> Result<VolumeInfo, DomainError> {
        self.api()
            .request(
                "PUT",
                &format!("/storage-pools/{pool}/volumes/custom/{name}"),
                Some(json!({ "config": { "size": format!("{size_gb}GiB") } })),
            )
            .await
            .map_err(|error| domain_error(&error))?;
        Ok(VolumeInfo {
            name: name.to_owned(),
            pool: pool.to_owned(),
            size_gb,
            attached_to: None,
        })
    }

    async fn resize_disk(
        &self,
        id: &ExternalId,
        disk: &str,
        size_gb: u64,
        resize_filesystem: bool,
    ) -> Result<DiskResizeResult, DomainError> {
        let instance = IncusProvider::name_of(id);
        self.api()
            .request(
                "PATCH",
                &format!("/instances/{instance}"),
                Some(json!({
                    "devices": { (disk): { "size": format!("{size_gb}GiB") } },
                })),
            )
            .await
            .map_err(|error| domain_error(&error))?;

        let mut filesystem_error = None;
        if resize_filesystem
            && let Err(error) = self
                .api()
                .request(
                    "POST",
                    &format!("/instances/{instance}/exec"),
                    Some(json!({
                        "command": ["resize2fs", "/dev/root"],
                        "wait-for-completion": true,
                    })),
                )
                .await
        {
            filesystem_error = Some(error.to_string());
        }

        Ok(DiskResizeResult {
            volume_size_gb: size_gb,
            filesystem_error,
        })
    }

    async fn list_orphaned_disks(&self) -> Result<Vec<OrphanedDiskInfo>, DomainError> {
        let pools = self
            .api()
            .request("GET", "/storage-pools?recursion=1", None)
            .await
            .map_err(|error| domain_error(&error))?;
        let mut disks = Vec::new();
        for pool in metadata_array(&pools) {
            let pool_name = string_field(&pool, "name");
            if pool_name.is_empty() {
                continue;
            }
            let response = self
                .api()
                .request(
                    "GET",
                    &format!("/storage-pools/{pool_name}/volumes/custom?recursion=1"),
                    None,
                )
                .await
                .map_err(|error| domain_error(&error))?;
            for volume in metadata_array(&response) {
                disks.push(OrphanedDiskInfo {
                    id: ExternalId::new(string_field(&volume, "name")),
                    pool: pool_name.clone(),
                    size_gb: volume
                        .get("config")
                        .and_then(|config| config.get("size"))
                        .and_then(Value::as_str)
                        .and_then(parse_gib)
                        .unwrap_or(0),
                });
            }
        }
        Ok(disks)
    }

    async fn remove_orphaned_disk(&self, id: &ExternalId) -> Result<(), DomainError> {
        let pools = self
            .api()
            .request("GET", "/storage-pools?recursion=1", None)
            .await
            .map_err(|error| domain_error(&error))?;
        for pool in metadata_array(&pools) {
            let pool_name = string_field(&pool, "name");
            if pool_name.is_empty() {
                continue;
            }
            match self
                .api()
                .request(
                    "DELETE",
                    &format!("/storage-pools/{pool_name}/volumes/custom/{}", id.as_str()),
                    None,
                )
                .await
            {
                Ok(_) => return Ok(()),
                Err(IncusError::Refused { status: 404, .. }) => {}
                Err(error) => return Err(domain_error(&error)),
            }
        }
        Err(DomainError::not_found("orphaned disk"))
    }

    async fn list_smart(&self) -> Result<Vec<SmartDiskInfo>, DomainError> {
        Err(DomainError::unsupported("smart health"))
    }

    async fn list_raid(&self) -> Result<Vec<RaidArrayInfo>, DomainError> {
        Err(DomainError::unsupported("raid health"))
    }
}

impl IncusProvider {
    /// The pool holding an instance's root disk, defaulting to `leaf`.
    async fn root_pool(&self, instance: &str) -> Result<String, DomainError> {
        let existing = self
            .api()
            .request("GET", &format!("/instances/{instance}"), None)
            .await
            .map_err(|error| domain_error(&error))?;
        Ok(existing
            .pointer("/metadata/devices/root/pool")
            .and_then(Value::as_str)
            .unwrap_or("leaf")
            .to_owned())
    }
}

impl IncusProvider {
    /// Set the root password, waiting for a VM's guest agent to answer.
    ///
    /// A VM's agent only starts once the guest boots, so a freshly started VM
    /// can refuse exec for a short window. Containers answer immediately.
    async fn set_root_password_when_ready(
        &self,
        id: &ExternalId,
        is_vm: bool,
        password: &str,
    ) -> Result<(), DomainError> {
        if !is_vm {
            return self.set_root_password(id, password).await;
        }
        let attempts = 30;
        let mut last = None;
        for attempt in 0..attempts {
            match self.set_root_password(id, password).await {
                Ok(()) => return Ok(()),
                Err(error) => {
                    last = Some(error);
                    if attempt + 1 < attempts {
                        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                    }
                }
            }
        }
        Err(last.unwrap_or_else(|| DomainError::unavailable("the guest agent did not answer")))
    }
}
#[async_trait]
impl LifecycleProvider for IncusProvider {
    fn supports_lifecycle(&self) -> bool {
        true
    }

    async fn rebuild(
        &self,
        id: &ExternalId,
        request: RebuildRequest,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        let instance = IncusProvider::name_of(id);
        let current = self
            .api()
            .request("GET", &format!("/instances/{instance}"), None)
            .await
            .map_err(|error| domain_error(&error))?;
        let is_vm =
            current.pointer("/metadata/type").and_then(Value::as_str) == Some("virtual-machine");
        let status = current
            .pointer("/metadata/status")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        // A VM hostname is set inside the guest, which Incus only allows
        // through exec; refuse before touching the instance.
        if is_vm && request.hostname.is_some() {
            return Err(DomainError::unsupported(
                "hostname change on a virtual machine",
            ));
        }
        let was_running = status == "Running";
        // Incus rebuilds only a stopped instance.
        if was_running {
            self.api()
                .force_stop(&instance)
                .await
                .map_err(|error| domain_error(&error))?;
        }
        progress.step("reinstalling the image", Some(30)).await;
        self.api()
            .request(
                "POST",
                &format!("/instances/{instance}/rebuild"),
                Some(json!({ "source": image_source(&request.template) })),
            )
            .await
            .map_err(|error| domain_error(&error))?;
        self.ensure_running(&instance).await?;
        if let Some(hostname) = request.hostname {
            self.set_hostname(id, &hostname).await?;
        }
        self.set_root_password_when_ready(id, is_vm, &request.root_password)
            .await?;
        if !was_running {
            self.api()
                .force_stop(&instance)
                .await
                .map_err(|error| domain_error(&error))?;
        }
        progress.step("reinstalled", Some(100)).await;
        Ok(())
    }

    async fn clone(
        &self,
        id: &ExternalId,
        request: CloneRequest,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError> {
        progress.step("copying the instance", Some(30)).await;
        let source = json!({
            "type": "copy",
            "source": IncusProvider::name_of(id),
            "refresh": false,
            "live": request.include_disks && request.snapshot,
        });
        let path = match request.target_node.as_deref() {
            Some(target) if !target.trim().is_empty() => {
                let encoded: String =
                    url::form_urlencoded::byte_serialize(target.as_bytes()).collect();
                format!("/instances?target={encoded}")
            }
            _ => "/instances".to_owned(),
        };
        self.api()
            .request(
                "POST",
                &path,
                Some(json!({ "name": request.name, "source": source })),
            )
            .await
            .map_err(|error| domain_error(&error))?;
        progress.step("cloned", Some(100)).await;
        Ok(ExternalId::new(request.name))
    }

    async fn rescue(&self, _id: &ExternalId, _password: &str) -> Result<(), DomainError> {
        Err(DomainError::unsupported("rescue mode"))
    }

    async fn disable_rescue(&self, _id: &ExternalId) -> Result<(), DomainError> {
        Err(DomainError::unsupported("rescue mode"))
    }

    async fn resize(
        &self,
        id: &ExternalId,
        request: ResizeRequest,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        progress.step("applying resources", Some(40)).await;
        let name = IncusProvider::name_of(id);
        let pool = self.root_pool(&name).await?;
        let body = json!({
            "config": {
                "limits.cpu": request.cores.to_string(),
                "limits.memory": format!("{}MiB", request.memory_mb),
            },
            "devices": {
                "root": {
                    "type": "disk",
                    "path": "/",
                    "pool": pool,
                    "size": format!("{}GiB", request.disk_gb),
                },
            },
        });
        self.api()
            .request("PATCH", &format!("/instances/{name}"), Some(body))
            .await
            .map_err(|error| domain_error(&error))?;
        progress.step("resized", Some(100)).await;
        Ok(())
    }

    async fn migrate(
        &self,
        id: &ExternalId,
        request: MigrateRequest,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        progress.step("migrating the instance", Some(40)).await;
        let name = IncusProvider::name_of(id);
        // Incus moves an instance between cluster members with a migration
        // POST to the instance itself; the target member is a query parameter.
        let target: String =
            url::form_urlencoded::byte_serialize(request.target_node.as_bytes()).collect();
        let body = json!({
            "name": name,
            "migration": true,
            "live": request.live,
        });
        self.api()
            .request(
                "POST",
                &format!("/instances/{name}?target={target}"),
                Some(body),
            )
            .await
            .map_err(|error| domain_error(&error))?;
        progress.step("migrated", Some(100)).await;
        Ok(())
    }

    async fn migrate_disk(
        &self,
        id: &ExternalId,
        request: MigrateDiskRequest,
    ) -> Result<(), DomainError> {
        let name = IncusProvider::name_of(id);
        // A same-node pool move is a stateless migration of the instance to
        // the destination pool; Incus rejects it while the instance runs.
        let body = json!({
            "migration": true,
            "pool": request.to_pool,
        });
        self.api()
            .request("POST", &format!("/instances/{name}"), Some(body))
            .await
            .map_err(|error| domain_error(&error))
            .map(|_| ())
    }

    async fn set_hostname(&self, id: &ExternalId, hostname: &str) -> Result<(), DomainError> {
        let name = IncusProvider::name_of(id);
        let instance = self
            .api()
            .request("GET", &format!("/instances/{name}"), None)
            .await
            .map_err(|error| domain_error(&error))?;
        if instance.pointer("/metadata/type").and_then(Value::as_str) == Some("virtual-machine") {
            return Err(DomainError::unsupported(
                "hostname change on a virtual machine",
            ));
        }
        let script = "hostname \"$1\" && printf '%s\\n' \"$1\" > /etc/hostname";
        let body = json!({
            "command": ["sh", "-c", script, "sh", hostname],
            "wait-for-completion": true,
        });
        self.api()
            .request("POST", &format!("/instances/{name}/exec"), Some(body))
            .await
            .map_err(|error| domain_error(&error))
            .map(|_| ())
    }

    async fn set_root_password(&self, id: &ExternalId, password: &str) -> Result<(), DomainError> {
        let body = json!({
            "command": [
                "sh",
                "-c",
                r#"printf '%s\n' "$INPUT" | chpasswd"#,
            ],
            "environment": { "INPUT": format!("root:{password}") },
            "wait-for-completion": true,
        });
        self.api()
            .request(
                "POST",
                &format!("/instances/{}/exec", IncusProvider::name_of(id)),
                Some(body),
            )
            .await
            .map_err(|error| domain_error(&error))
            .map(|_| ())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "the configuration maps every panel field to its Incus settings and devices in one request"
    )]
    async fn update_config(
        &self,
        id: &ExternalId,
        config: InstanceConfiguration,
    ) -> Result<(), DomainError> {
        if config.cores == 0 || config.memory_mb == 0 || config.disk_gb == 0 {
            return Err(DomainError::validation(
                "configuration",
                "resources must be positive",
            ));
        }
        if config.image.trim().is_empty() {
            return Err(DomainError::validation("image", "blank"));
        }
        let process_configuration = if config.process_configuration.trim().is_empty() {
            "{}"
        } else {
            config.process_configuration.trim()
        };
        let process_document: Value = serde_json::from_str(process_configuration)
            .map_err(|error| DomainError::validation("process_configuration", error.to_string()))?;
        if !process_document.is_object() {
            return Err(DomainError::validation(
                "process_configuration",
                "must be a JSON object",
            ));
        }
        let allocations = config
            .allocations
            .iter()
            .map(|allocation| {
                json!({
                    "id": allocation.id,
                    "ip": allocation.ip,
                    "port": allocation.port,
                    "primary": allocation.primary,
                })
            })
            .collect::<Vec<_>>();
        let allocations_json = serde_json::to_string(&allocations)
            .map_err(|error| DomainError::unavailable(error.to_string()))?;
        let mut settings = Map::new();
        settings.insert(
            "limits.cpu".to_owned(),
            Value::String(config.cores.to_string()),
        );
        settings.insert(
            "limits.memory".to_owned(),
            Value::String(format!("{}MiB", config.memory_mb)),
        );
        for (key, value) in &config.environment {
            settings.insert(format!("environment.{key}"), Value::String(value.clone()));
        }
        settings.insert(
            "user.leaf.image".to_owned(),
            Value::String(config.image.clone()),
        );
        settings.insert(
            "user.leaf.startup".to_owned(),
            Value::String(config.startup.clone()),
        );
        settings.insert(
            "user.leaf.process_configuration".to_owned(),
            Value::String(process_configuration.to_owned()),
        );
        settings.insert(
            "user.leaf.allocations".to_owned(),
            Value::String(allocations_json),
        );

        let name = IncusProvider::name_of(id);
        let existing = self
            .api()
            .request("GET", &format!("/instances/{name}"), None)
            .await
            .map_err(|error| domain_error(&error))?;
        let existing_devices = existing
            .pointer("/metadata/devices")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let pool = existing
            .pointer("/metadata/devices/root/pool")
            .and_then(Value::as_str)
            .unwrap_or("leaf")
            .to_owned();
        let mut devices = Map::new();
        devices.insert(
            "root".to_owned(),
            json!({
                "type": "disk",
                "path": "/",
                "pool": pool,
                "size": format!("{}GiB", config.disk_gb),
            }),
        );
        let mut mount_names = BTreeSet::new();
        for (index, mount) in config.mounts.iter().enumerate() {
            if mount.source.trim().is_empty() {
                return Err(DomainError::validation(
                    "mounts",
                    "source must not be blank",
                ));
            }
            if mount.target.trim().is_empty() {
                return Err(DomainError::validation(
                    "mounts",
                    "target must not be blank",
                ));
            }
            let device = format!("leaf-mount-{index}");
            mount_names.insert(device.clone());
            devices.insert(
                device,
                json!({
                    "type": "disk",
                    "source": mount.source,
                    "path": mount.target,
                    "readonly": mount.read_only,
                }),
            );
        }
        for existing_name in existing_devices.keys() {
            if existing_name.starts_with("leaf-mount-") && !mount_names.contains(existing_name) {
                devices.insert(existing_name.clone(), Value::Null);
            }
        }
        let body = json!({
            "config": Value::Object(settings),
            "devices": Value::Object(devices),
        });
        self.api()
            .request("PATCH", &format!("/instances/{name}"), Some(body))
            .await
            .map_err(|error| domain_error(&error))
            .map(|_| ())
    }

    async fn set_suspended(&self, id: &ExternalId, suspended: bool) -> Result<(), DomainError> {
        let body = json!({
            "config": {
                "user.leaf.suspended": if suspended { "true" } else { "false" },
            },
        });
        self.api()
            .request(
                "PATCH",
                &format!("/instances/{}", IncusProvider::name_of(id)),
                Some(body),
            )
            .await
            .map_err(|error| domain_error(&error))
            .map(|_| ())
    }

    async fn install_logs(&self, _id: &ExternalId) -> Result<String, DomainError> {
        Ok(String::new())
    }

    async fn cancel_transfer(&self, id: &ExternalId) -> Result<(), DomainError> {
        let name = IncusProvider::name_of(id);
        let active = self.transfers().remove(&name);
        match active {
            Some(transfer) => {
                transfer.cancelled.store(true, Ordering::SeqCst);
                match transfer.kind {
                    TransferKind::Export { backup } => {
                        let _ = self.api().delete_backup(&name, &backup).await;
                    }
                    TransferKind::Import { operation } => {
                        if let Some(operation) = operation {
                            let _ = self.api().cancel_operation(&operation).await;
                        }
                        let _ = self.api().delete(&name).await;
                    }
                }
                Ok(())
            }
            None => self
                .api()
                .get(&name)
                .await
                .map(|_| ())
                .map_err(|error| domain_error(&error)),
        }
    }
}

#[async_trait]
impl NetworkProvider for IncusProvider {
    fn supports_network(&self) -> bool {
        true
    }

    async fn apply_firewall(
        &self,
        _id: &ExternalId,
        _rules: &[FirewallRuleSpec],
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("instance firewall"))
    }

    async fn remove_firewall(&self, _id: &ExternalId) -> Result<(), DomainError> {
        Err(DomainError::unsupported("instance firewall"))
    }

    async fn configure_vpc_subnet(&self, config: &VpcSubnetConfig) -> Result<(), DomainError> {
        let body = json!({
            "config": {
                "ipv4.address": config.gateway,
                "ipv4.nat": "true",
            },
        });
        self.api()
            .request(
                "PUT",
                &format!("/networks/{}", config.subnet_id),
                Some(body),
            )
            .await
            .map_err(|error| domain_error(&error))
            .map(|_| ())
    }

    async fn configure_vpc_tunnel(&self, _config: &VpcTunnelConfig) -> Result<(), DomainError> {
        Err(DomainError::unsupported("vpc tunnel"))
    }

    async fn rebuild_dhcp(&self, network: &str) -> Result<(), DomainError> {
        let body = json!({ "config": { "dns.mode": "managed" } });
        self.api()
            .request("PUT", &format!("/networks/{network}"), Some(body))
            .await
            .map_err(|error| domain_error(&error))
            .map(|_| ())
    }

    async fn bandwidth_usage(&self, id: &ExternalId) -> Result<BandwidthUsage, DomainError> {
        let response = self
            .api()
            .request(
                "GET",
                &format!("/instances/{}/state", IncusProvider::name_of(id)),
                None,
            )
            .await
            .map_err(|error| domain_error(&error))?;
        let mut usage = BandwidthUsage::default();
        if let Some(interfaces) = response
            .get("metadata")
            .and_then(|metadata| metadata.get("network"))
            .and_then(Value::as_object)
        {
            for interface in interfaces.values() {
                let counters = interface.get("counters");
                usage.rx_bytes += counters
                    .and_then(|value| value.get("bytes_received"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                usage.tx_bytes += counters
                    .and_then(|value| value.get("bytes_sent"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
            }
        }
        Ok(usage)
    }

    async fn apply_speed_caps(
        &self,
        id: &ExternalId,
        upload_kbps: u64,
        download_kbps: u64,
    ) -> Result<(), DomainError> {
        // Zero means unlimited, which Incus expresses by clearing the limit.
        let rate = |kbps: u64| {
            if kbps == 0 {
                Value::Null
            } else {
                Value::String(format!("{kbps}kbit"))
            }
        };
        let body = json!({
            "config": {
                "limits.network.egress.rate": rate(upload_kbps),
                "limits.network.ingress.rate": rate(download_kbps),
            },
        });
        self.api()
            .request(
                "PATCH",
                &format!("/instances/{}", IncusProvider::name_of(id)),
                Some(body),
            )
            .await
            .map_err(|error| domain_error(&error))
            .map(|_| ())
    }
}

#[async_trait]
impl ConsoleProvider for IncusProvider {
    fn supports_vnc(&self) -> bool {
        true
    }

    async fn open_vnc(&self, id: &ExternalId, keymap: &str) -> Result<VncSession, DomainError> {
        let name = IncusProvider::name_of(id);
        let ports = crate::vnc::ports(&name);
        let desired = crate::vnc::raw_qemu(keymap, ports);
        let instance = self
            .api()
            .request("GET", &format!("/instances/{name}"), None)
            .await
            .map_err(|error| domain_error(&error))?;
        let metadata = instance.get("metadata").cloned().unwrap_or(Value::Null);
        let current_raw = metadata
            .pointer("/config/raw.qemu")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let stored_password = metadata
            .pointer("/config/user.leaf.vnc_password")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let running = metadata.get("status").and_then(Value::as_str) == Some("Running");
        let password = if let Some(password) = stored_password {
            password
        } else {
            let generated = crate::vnc::fresh_password();
            self.api()
                .request(
                    "PATCH",
                    &format!("/instances/{name}"),
                    Some(json!({
                        "config": { "user.leaf.vnc_password": generated },
                    })),
                )
                .await
                .map_err(|error| domain_error(&error))?;
            generated
        };

        // The keymap and websocket binding are QEMU command-line flags: they
        // can only change while the VM is stopped.
        if current_raw != desired {
            if running {
                return Err(DomainError::conflict(
                    "the virtual machine must be restarted to apply the VNC keymap",
                ));
            }
            self.api()
                .request(
                    "PATCH",
                    &format!("/instances/{name}"),
                    Some(json!({ "config": { "raw.qemu": desired } })),
                )
                .await
                .map_err(|error| domain_error(&error))?;
        }

        if running {
            crate::vnc::set_password(ports.qmp, &password)
                .await
                .map_err(|error| DomainError::unavailable(error.to_string()))?;
        }

        Ok(VncSession {
            provider_id: id.clone(),
            host: self.vnc_host().to_owned(),
            port: ports.websocket,
            password,
            keymap: keymap.to_owned(),
            websocket_path: Some("/".to_owned()),
        })
    }

    async fn set_vnc_password(&self, id: &ExternalId, password: &str) -> Result<(), DomainError> {
        let name = IncusProvider::name_of(id);
        self.api()
            .request(
                "PATCH",
                &format!("/instances/{name}"),
                Some(json!({ "config": { "user.leaf.vnc_password": password } })),
            )
            .await
            .map_err(|error| domain_error(&error))?;

        // Apply to a running VM immediately; a stopped VM takes the stored
        // password when its session opens.
        if let Ok(instance) = self
            .api()
            .request("GET", &format!("/instances/{name}"), None)
            .await
            && instance.pointer("/metadata/status").and_then(Value::as_str) == Some("Running")
        {
            let ports = crate::vnc::ports(&name);
            crate::vnc::set_password(ports.qmp, password)
                .await
                .map_err(|error| DomainError::unavailable(error.to_string()))?;
        }

        Ok(())
    }

    fn vnc_keymaps(&self) -> Vec<String> {
        vec!["en-us".to_owned(), "de-de".to_owned(), "pt-br".to_owned()]
    }
}

#[async_trait]
impl PassthroughProvider for IncusProvider {
    fn supports_passthrough(&self) -> bool {
        false
    }
}

#[async_trait]
impl ExecProvider for IncusProvider {
    fn supports_exec(&self) -> bool {
        true
    }

    async fn exec(&self, id: &ExternalId, command: &[String]) -> Result<ExecOutput, DomainError> {
        if command.is_empty() {
            return Err(DomainError::validation("command", "blank"));
        }
        let name = IncusProvider::name_of(id);
        let instance = self
            .api()
            .get(&name)
            .await
            .map_err(|error| domain_error(&error))?;
        if instance.status != crate::api::IncusStatus::Running {
            return Err(DomainError::conflict("the instance is not running"));
        }
        let response = self
            .api()
            .request(
                "POST",
                &format!("/instances/{name}/exec"),
                Some(json!({
                    "command": command,
                    "wait-for-websocket": false,
                    "record-output": true,
                    "interactive": false,
                })),
            )
            .await
            .map_err(|error| domain_error(&error))?;
        // The exec answer is an async operation; its final state carries the
        // exit code and the URLs of the recorded stdout and stderr logs.
        let operation = match response
            .get("operation")
            .and_then(Value::as_str)
            .and_then(|url| url.rsplit('/').next())
        {
            Some(operation_id) => self
                .api()
                .request("GET", &format!("/operations/{operation_id}"), None)
                .await
                .map_err(|error| domain_error(&error))?,
            None => response,
        };
        let metadata = operation.get("metadata").cloned().unwrap_or(Value::Null);
        let exec_metadata = metadata.get("metadata").cloned().unwrap_or(metadata);
        let exit_code = exec_metadata
            .get("return")
            .and_then(Value::as_i64)
            .map_or(-1, |code| i32::try_from(code).unwrap_or(i32::MAX));
        let output = exec_metadata.get("output");
        let stdout = exec_output(self, &name, output.and_then(|output| output.get("1"))).await?;
        let stderr = exec_output(self, &name, output.and_then(|output| output.get("2"))).await?;
        Ok(ExecOutput {
            exit_code,
            stdout,
            stderr,
        })
    }
}

#[async_trait]
impl BackupProvider for IncusProvider {
    fn supports_backups(&self) -> bool {
        true
    }

    async fn create_backup(
        &self,
        id: &ExternalId,
        request: CreateBackupRequest,
        mut progress: Box<dyn BackupProgressSink>,
    ) -> Result<BackupArchive, DomainError> {
        if request.backup_id.trim().is_empty() {
            return Err(DomainError::validation("backup_id", "must not be blank"));
        }
        if request.name.trim().is_empty() {
            return Err(DomainError::validation("name", "must not be blank"));
        }
        let name = instance_name(self, id).await?;
        require_node_local_store(&request.store)?;
        let backup = backup_name(&request.backup_id);
        progress.step("creating the backup", Some(30)).await;
        self.api()
            .create_backup(&name, &backup, None)
            .await
            .map_err(|error| domain_error(&error))?;
        // The archive is exported once to measure it and checksum it; the
        // panel reports both with the storage location inside Incus.
        let archive = match self.api().export_backup_file(&name, &backup).await {
            Ok(archive) => archive,
            Err(error) => {
                let _ = self.api().delete_backup(&name, &backup).await;
                return Err(domain_error(&error));
            }
        };
        let size_bytes = u64::try_from(archive.len()).unwrap_or(u64::MAX);
        let checksum = sha256_hex(&archive);
        progress.step("the backup completed", Some(100)).await;
        Ok(BackupArchive {
            backup_id: request.backup_id,
            status: BackupStatus::Successful,
            size_bytes,
            checksum,
            location: format!("{name}/{backup}"),
            completed_at_unix_ms: now_unix_ms(),
        })
    }

    async fn delete_backup(
        &self,
        id: &ExternalId,
        request: DeleteBackupRequest,
    ) -> Result<(), DomainError> {
        let name = instance_name(self, id).await?;
        require_node_local_store(&request.store)?;
        let location = request.store.require_location()?;
        let backup = backup_name_for(&request.backup_id, location)?;
        self.api()
            .delete_backup(&name, &backup)
            .await
            .map_err(|error| domain_error(&error))
    }

    async fn restore_backup(
        &self,
        id: &ExternalId,
        request: RestoreBackupRequest,
    ) -> Result<(), DomainError> {
        let name = instance_name(self, id).await?;
        require_node_local_store(&request.store)?;
        let location = request.store.require_location()?;
        let backup = backup_name_for(&request.backup_id, location)?;
        self.api()
            .restore_backup(&name, &backup)
            .await
            .map_err(|error| domain_error(&error))
    }

    async fn download_backup(
        &self,
        id: &ExternalId,
        request: DownloadBackupRequest,
    ) -> Result<Vec<u8>, DomainError> {
        let name = instance_name(self, id).await?;
        require_node_local_store(&request.store)?;
        let location = request.store.require_location()?;
        let backup = backup_name_for(&request.backup_id, location)?;
        self.api()
            .export_backup_file(&name, &backup)
            .await
            .map_err(|error| domain_error(&error))
    }
}

#[async_trait]
impl TransferProvider for IncusProvider {
    fn supports_transfers(&self) -> bool {
        true
    }

    async fn export_instance(
        &self,
        id: &ExternalId,
        _request: ExportRequest,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<Vec<u8>, DomainError> {
        let name = IncusProvider::name_of(id);
        let backup = format!("leaf-transfer-{}", uuid::Uuid::now_v7());
        let cancelled = Arc::new(AtomicBool::new(false));
        self.transfers().insert(
            name.clone(),
            ActiveTransfer {
                kind: TransferKind::Export {
                    backup: backup.clone(),
                },
                cancelled: cancelled.clone(),
            },
        );
        progress.step("exporting the instance", Some(30)).await;
        let result = async {
            self.api()
                .create_backup(&name, &backup, None)
                .await
                .map_err(|error| domain_error(&error))?;
            if cancelled.load(Ordering::SeqCst) {
                return Err(DomainError::conflict("the transfer was cancelled"));
            }
            let archive = self
                .api()
                .export_backup_file(&name, &backup)
                .await
                .map_err(|error| domain_error(&error))?;
            if cancelled.load(Ordering::SeqCst) {
                return Err(DomainError::conflict("the transfer was cancelled"));
            }
            Ok(archive)
        }
        .await;
        let _ = self.api().delete_backup(&name, &backup).await;
        self.transfers().remove(&name);
        match result {
            Ok(archive) => {
                progress.step("exported", Some(100)).await;
                Ok(archive)
            }
            Err(error) => Err(error),
        }
    }

    async fn import_instance(
        &self,
        id: &ExternalId,
        _request: ImportRequest,
        archive: &[u8],
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<(), DomainError> {
        let name = IncusProvider::name_of(id);
        let cancelled = Arc::new(AtomicBool::new(false));
        self.transfers().insert(
            name.clone(),
            ActiveTransfer {
                kind: TransferKind::Import { operation: None },
                cancelled: cancelled.clone(),
            },
        );
        progress.step("importing the instance", Some(30)).await;
        let result = async {
            let operation = self
                .api()
                .start_import(archive)
                .await
                .map_err(|error| domain_error(&error))?;
            if let Some(operation) = operation {
                if let Some(active) = self.transfers().get_mut(&name) {
                    active.kind = TransferKind::Import {
                        operation: Some(operation.clone()),
                    };
                }
                if cancelled.load(Ordering::SeqCst) {
                    let _ = self.api().cancel_operation(&operation).await;
                    return Err(DomainError::conflict("the transfer was cancelled"));
                }
                self.api()
                    .wait(&operation)
                    .await
                    .map_err(|error| domain_error(&error))?;
            }
            if cancelled.load(Ordering::SeqCst) {
                return Err(DomainError::conflict("the transfer was cancelled"));
            }
            Ok(())
        }
        .await;
        if result.is_err() && cancelled.load(Ordering::SeqCst) {
            let _ = self.api().delete(&name).await;
        }
        self.transfers().remove(&name);
        match result {
            Ok(()) => {
                progress.step("imported", Some(100)).await;
                Ok(())
            }
            Err(error) => Err(error),
        }
    }
}

/// Read one recorded exec output log by the URL the operation metadata names.
async fn exec_output(
    provider: &IncusProvider,
    instance: &str,
    url: Option<&Value>,
) -> Result<String, DomainError> {
    let Some(url) = url.and_then(Value::as_str).filter(|url| !url.is_empty()) else {
        return Ok(String::new());
    };
    let path = if let Some(stripped) = url.strip_prefix("/1.0") {
        stripped.to_owned()
    } else if url.starts_with('/') {
        url.to_owned()
    } else {
        format!("/instances/{instance}/logs/exec-output/{url}")
    };
    provider
        .api()
        .text("GET", &path)
        .await
        .map_err(|error| domain_error(&error))
}
