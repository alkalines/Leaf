//! `NodeGatewayParity` for [`AgentPool`]: media, storage, lifecycle, network,
//! VNC, files and backups over the node's action endpoint.

use agent_api::{
    ApplyFirewallRequest, ApplySpeedCapsRequest, AttachIsoRequest, AttachPassthroughDeviceRequest,
    BackupArchive as ApiBackupArchive, BackupStatus, BandwidthUsage, ChmodFileRequest,
    CloneRequest, CompressFilesRequest, ConfigureVpcSubnetRequest, ConfigureVpcTunnelRequest,
    CopyFileRequest, CreateBackupRequest, CreateDirectoryRequest, CreateTemplateRequest,
    CreateVolumeRequest, DeleteBackupRequest, DeleteFilesRequest, DeleteMediaRequest,
    DeleteVolumeRequest, DetachPassthroughDeviceRequest, DisableRescueRequest,
    DownloadBackupRequest, DownloadBackupResponse, DownloadFileRequest, DownloadFileResponse,
    DownloadMediaRequest, ExecInstanceRequest, ExecInstanceResponse, ExportInstanceRequest,
    FileEntry as ApiFileEntry, FileEntryResponse, FileKind, FirewallRuleSpec as ApiFirewallRule,
    GetInstallLogsRequest, GetInstanceStateRequest, ImportInstanceRequest, InstanceAllocation,
    InstanceConfiguration as ApiInstanceConfiguration, InstanceMount, InstanceStateResponse,
    ListFilesRequest, ListFilesResponse, ListMediaRequest, ListMediaResponse, ListPoolsResponse,
    ListVncKeymapsResponse, MediaEntry as ApiMediaEntry, MediaKind, MigrateDiskRequest,
    MigrateRequest, OpenVncRequest, OrphanedDiskInfo as ApiOrphanedDiskInfo, OsImage as ApiOsImage,
    PassthroughDeviceInfo as ApiPassthroughDeviceInfo, PullFileRequest, ReadFileRequest,
    ReadFileResponse, RebuildDhcpRequest, RebuildRequest, RemoveFirewallRequest,
    RemoveOrphanedDiskRequest, RenameFileRequest, RescueRequest, ResizeRequest,
    RestoreBackupRequest, RunInstallScriptRequest, SearchFilesRequest, SearchFilesResponse,
    SetHostnameRequest, SetInstanceSuspendedRequest, SetRootPasswordRequest, SetVncPasswordRequest,
    UpdateInstanceConfigRequest, UploadFileRequest, UploadFileResponse,
    VolumeInfo as ApiVolumeInfo, VolumeResponse,
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use domain_nodes::gateway::{
    BackupArchive, BackupStore, BandwidthCounters, CloneSpec, CreateBackupSpec, DiskResizeOutcome,
    FileContent, FileEntry, FirewallRuleSpec, InstanceConfiguration, InstanceState, MediaEntry,
    MigrateDiskSpec, MigrateSpec, NodeGatewayParity, OrphanedDiskInfo, OsImage,
    PassthroughDeviceInfo, PoolConfig, PoolInfo, PoolSource, ProgressObserver, RaidArrayInfo,
    SmartDiskInfo, VncSessionInfo, VolumeInfo,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{AgentPool, actions, decode, kind_from_name};

#[derive(Debug, Serialize)]
struct ResizeDiskRequest<'a> {
    provider_id: &'a str,
    disk: &'a str,
    size_gb: u64,
    resize_filesystem: bool,
}

#[derive(Debug, Deserialize)]
struct ExportedArchive {
    archive: String,
}

fn media_kind_from_name(kind: &str) -> Result<MediaKind, DomainError> {
    match kind {
        "template" => Ok(MediaKind::Template),
        "iso" => Ok(MediaKind::Iso),
        other => Err(DomainError::validation(
            "kind",
            format!("unknown media kind `{other}`"),
        )),
    }
}

fn media_entry_from_api(entry: ApiMediaEntry) -> MediaEntry {
    MediaEntry {
        id: entry.id,
        name: entry.name,
        kind: match entry.kind {
            MediaKind::Template => "template".to_owned(),
            MediaKind::Iso => "iso".to_owned(),
        },
        available: entry.available,
        size_bytes: entry.size_bytes,
    }
}

fn os_image_from_api(image: ApiOsImage) -> OsImage {
    OsImage {
        alias: image.alias,
        distribution: image.distribution,
        release: image.release,
        variant: image.variant,
        architecture: image.architecture,
        vm: image.vm,
        container: image.container,
    }
}

fn volume_from_api(volume: ApiVolumeInfo) -> VolumeInfo {
    VolumeInfo {
        name: volume.name,
        pool: volume.pool,
        size_gb: volume.size_gb,
        attached_to: volume.attached_to,
    }
}

pub(crate) fn instance_state_from_api(state: agent_api::InstanceState) -> InstanceState {
    match state {
        agent_api::InstanceState::Provisioning => InstanceState::Provisioning,
        agent_api::InstanceState::Starting => InstanceState::Starting,
        agent_api::InstanceState::Running => InstanceState::Running,
        agent_api::InstanceState::Stopping => InstanceState::Stopping,
        agent_api::InstanceState::Stopped => InstanceState::Stopped,
        agent_api::InstanceState::Error => InstanceState::Error,
        agent_api::InstanceState::Deleting => InstanceState::Deleting,
    }
}

pub(crate) fn file_entry_from_api(entry: ApiFileEntry) -> FileEntry {
    FileEntry {
        path: entry.path,
        name: entry.name,
        kind: match entry.kind {
            FileKind::File => "file".to_owned(),
            FileKind::Directory => "directory".to_owned(),
            FileKind::Symlink => "symlink".to_owned(),
        },
        size_bytes: entry.size_bytes,
        permissions: entry.permissions,
        modified_at_unix_ms: entry.modified_at_unix_ms,
        editable: entry.editable,
    }
}

fn backup_status_from_api(status: BackupStatus) -> String {
    match status {
        BackupStatus::InProgress => "in_progress".to_owned(),
        BackupStatus::Successful => "successful".to_owned(),
        BackupStatus::Failed => "failed".to_owned(),
    }
}

fn store_to_api(store: &BackupStore) -> agent_api::BackupStore {
    agent_api::BackupStore {
        schema: store.schema.clone(),
        configuration: store.configuration.clone(),
        location: store.location.clone(),
    }
}

fn configuration_to_api(config: &InstanceConfiguration) -> ApiInstanceConfiguration {
    ApiInstanceConfiguration {
        cores: config.cores,
        memory_mb: config.memory_mb,
        disk_gb: config.disk_gb,
        image: config.image.clone(),
        environment: config.environment.clone(),
        startup: config.startup.clone(),
        allocations: config
            .allocations
            .iter()
            .map(|allocation| InstanceAllocation {
                id: allocation.id.clone(),
                ip: allocation.ip.clone(),
                port: allocation.port,
                primary: allocation.primary,
            })
            .collect(),
        mounts: config
            .mounts
            .iter()
            .map(|mount| InstanceMount {
                source: mount.source.clone(),
                target: mount.target.clone(),
                read_only: mount.read_only,
            })
            .collect(),
        process_configuration: config.process_configuration.clone(),
        extras: config.extras.clone(),
    }
}

#[async_trait::async_trait]
impl NodeGatewayParity for AgentPool {
    async fn instance_state(
        &self,
        node: NodeId,
        provider_id: &str,
    ) -> Result<InstanceState, DomainError> {
        let response: InstanceStateResponse = decode(
            actions::INSTANCE_STATE,
            self.action(
                node,
                actions::INSTANCE_STATE,
                &GetInstanceStateRequest {
                    provider_id: provider_id.to_owned(),
                },
            )
            .await?,
        )?;
        Ok(instance_state_from_api(response.state))
    }

    async fn list_media(&self, node: NodeId, kind: &str) -> Result<Vec<MediaEntry>, DomainError> {
        let request = ListMediaRequest {
            kind: media_kind_from_name(kind)?,
        };
        let response: ListMediaResponse = decode(
            actions::MEDIA_LIST,
            self.action(node, actions::MEDIA_LIST, &request).await?,
        )?;
        Ok(response
            .entries
            .into_iter()
            .map(media_entry_from_api)
            .collect())
    }

    async fn list_os_images(&self, node: NodeId) -> Result<Vec<OsImage>, DomainError> {
        #[derive(Deserialize)]
        struct OsImages {
            images: Vec<ApiOsImage>,
        }
        let images: OsImages = decode(
            actions::MEDIA_OS_IMAGES,
            self.action(node, actions::MEDIA_OS_IMAGES, &json!({}))
                .await?,
        )?;
        Ok(images.images.into_iter().map(os_image_from_api).collect())
    }

    async fn delete_media(&self, node: NodeId, kind: &str, id: &str) -> Result<(), DomainError> {
        let request = DeleteMediaRequest {
            kind: media_kind_from_name(kind)?,
            id: id.to_owned(),
        };
        self.action(node, actions::MEDIA_DELETE, &request)
            .await
            .map(|_| ())
    }

    async fn download_media(
        &self,
        node: NodeId,
        kind: &str,
        id: &str,
        name: &str,
        source: &str,
        source_kind: &str,
        image_kind: &str,
    ) -> Result<(), DomainError> {
        self.download_media_with_progress(
            node,
            kind,
            id,
            name,
            source,
            source_kind,
            image_kind,
            None,
        )
        .await
    }

    async fn download_media_with_progress(
        &self,
        node: NodeId,
        kind: &str,
        id: &str,
        name: &str,
        source: &str,
        source_kind: &str,
        image_kind: &str,
        progress: Option<&dyn ProgressObserver>,
    ) -> Result<(), DomainError> {
        let instance_kind = if image_kind.trim().is_empty() {
            None
        } else {
            Some(kind_from_name(image_kind)?)
        };
        let request = DownloadMediaRequest {
            kind: media_kind_from_name(kind)?,
            id: id.to_owned(),
            name: name.to_owned(),
            source: source.to_owned(),
            source_kind: source_kind.to_owned(),
            instance_kind,
        };
        self.run_operation_unit(node, actions::MEDIA_DOWNLOAD, &request, progress)
            .await
    }

    async fn create_template(
        &self,
        node: NodeId,
        provider_id: &str,
        name: &str,
        description: &str,
    ) -> Result<(), DomainError> {
        self.create_template_with_progress(node, provider_id, name, description, None)
            .await
    }

    async fn create_template_with_progress(
        &self,
        node: NodeId,
        provider_id: &str,
        name: &str,
        description: &str,
        progress: Option<&dyn ProgressObserver>,
    ) -> Result<(), DomainError> {
        let request = CreateTemplateRequest {
            provider_id: provider_id.to_owned(),
            name: name.to_owned(),
            description: description.to_owned(),
        };
        self.run_operation_unit(node, actions::MEDIA_CREATE_TEMPLATE, &request, progress)
            .await
    }

    async fn attach_iso(
        &self,
        node: NodeId,
        provider_id: &str,
        iso_id: &str,
        slot: &str,
        boot: bool,
    ) -> Result<(), DomainError> {
        let request = AttachIsoRequest {
            provider_id: provider_id.to_owned(),
            iso_id: iso_id.to_owned(),
            slot: slot.to_owned(),
            boot,
        };
        self.action(node, actions::MEDIA_ATTACH_ISO, &request)
            .await
            .map(|_| ())
    }

    async fn detach_iso(
        &self,
        node: NodeId,
        provider_id: &str,
        slot: &str,
    ) -> Result<(), DomainError> {
        let request = agent_api::media::DetachIsoRequest {
            provider_id: provider_id.to_owned(),
            slot: slot.to_owned(),
        };
        self.action(node, actions::MEDIA_DETACH_ISO, &request)
            .await
            .map(|_| ())
    }

    async fn list_pools(&self, node: NodeId) -> Result<Vec<PoolInfo>, DomainError> {
        let response: ListPoolsResponse = decode(
            actions::STORAGE_LIST_POOLS,
            self.action(node, actions::STORAGE_LIST_POOLS, &json!({}))
                .await?,
        )?;
        Ok(response
            .pools
            .into_iter()
            .map(|pool| PoolInfo {
                name: pool.name,
                kind: pool.kind,
                total_bytes: pool.total_bytes,
                used_bytes: pool.used_bytes,
            })
            .collect())
    }

    async fn create_pool(
        &self,
        node: NodeId,
        spec: &domain_nodes::gateway::NewPoolSpec,
    ) -> Result<PoolConfig, DomainError> {
        let request = agent_api::storage::CreatePoolRequest {
            name: spec.name.clone(),
            driver: spec.driver.clone(),
            source: pool_source_to_api(&spec.source),
            configuration: spec.configuration.clone(),
        };
        let response: agent_api::storage::PoolConfig = decode(
            actions::INCUS_POOL_CREATE,
            self.action(node, actions::INCUS_POOL_CREATE, &request)
                .await?,
        )?;
        Ok(pool_config_from_api(response))
    }

    async fn update_pool(
        &self,
        node: NodeId,
        name: &str,
        source: Option<&PoolSource>,
        configuration: &std::collections::BTreeMap<String, String>,
    ) -> Result<PoolConfig, DomainError> {
        let request = agent_api::storage::UpdatePoolRequest {
            name: name.to_owned(),
            source: source.map(pool_source_to_api),
            configuration: configuration.clone(),
        };
        let response: agent_api::storage::PoolConfig = decode(
            actions::INCUS_POOL_UPDATE,
            self.action(node, actions::INCUS_POOL_UPDATE, &request)
                .await?,
        )?;
        Ok(pool_config_from_api(response))
    }

    async fn delete_pool(&self, node: NodeId, name: &str) -> Result<(), DomainError> {
        let request = agent_api::storage::DeletePoolRequest {
            name: name.to_owned(),
        };
        self.action(node, actions::INCUS_POOL_DELETE, &request)
            .await
            .map(|_| ())
    }

    async fn pool_config(&self, node: NodeId, name: &str) -> Result<PoolConfig, DomainError> {
        let request = agent_api::storage::GetPoolConfigRequest {
            name: name.to_owned(),
        };
        let response: agent_api::storage::PoolConfig = decode(
            actions::INCUS_POOL_CONFIG,
            self.action(node, actions::INCUS_POOL_CONFIG, &request)
                .await?,
        )?;
        Ok(pool_config_from_api(response))
    }

    async fn console_ticket(
        &self,
        node: NodeId,
        provider_id: &str,
        vnc: bool,
    ) -> Result<domain_nodes::DataPortTicket, DomainError> {
        let request = agent_api::ConsoleTicketRequest {
            provider_id: provider_id.to_owned(),
            vnc,
        };
        let ticket: agent_api::DataPortTicket = decode(
            actions::INSTANCE_CONSOLE_TICKET,
            self.action(node, actions::INSTANCE_CONSOLE_TICKET, &request)
                .await?,
        )?;
        Ok(data_port_ticket_from_api(ticket))
    }

    async fn file_ticket(
        &self,
        node: NodeId,
        provider_id: &str,
        action: domain_nodes::FileTicketAction,
        path: &str,
    ) -> Result<domain_nodes::DataPortTicket, DomainError> {
        let request = agent_api::FileTicketRequest {
            provider_id: provider_id.to_owned(),
            action: match action {
                domain_nodes::FileTicketAction::Download => agent_api::FileTicketAction::Download,
                domain_nodes::FileTicketAction::Upload => agent_api::FileTicketAction::Upload,
            },
            path: path.to_owned(),
        };
        let ticket: agent_api::DataPortTicket = decode(
            actions::INSTANCE_FILE_TICKET,
            self.action(node, actions::INSTANCE_FILE_TICKET, &request)
                .await?,
        )?;
        Ok(data_port_ticket_from_api(ticket))
    }

    async fn create_volume(
        &self,
        node: NodeId,
        pool: &str,
        name: &str,
        size_gb: u64,
    ) -> Result<VolumeInfo, DomainError> {
        let request = CreateVolumeRequest {
            pool: pool.to_owned(),
            name: name.to_owned(),
            size_gb,
        };
        let response: VolumeResponse = decode(
            actions::STORAGE_CREATE_VOLUME,
            self.action(node, actions::STORAGE_CREATE_VOLUME, &request)
                .await?,
        )?;
        Ok(volume_from_api(response.volume))
    }

    async fn delete_volume(&self, node: NodeId, pool: &str, name: &str) -> Result<(), DomainError> {
        let request = DeleteVolumeRequest {
            pool: pool.to_owned(),
            name: name.to_owned(),
        };
        self.action(node, actions::STORAGE_DELETE_VOLUME, &request)
            .await
            .map(|_| ())
    }

    async fn resize_volume(
        &self,
        node: NodeId,
        pool: &str,
        name: &str,
        size_gb: u64,
    ) -> Result<VolumeInfo, DomainError> {
        let request = agent_api::storage::ResizeVolumeRequest {
            pool: pool.to_owned(),
            name: name.to_owned(),
            size_gb,
        };
        let response: VolumeResponse = decode(
            actions::STORAGE_RESIZE_VOLUME,
            self.action(node, actions::STORAGE_RESIZE_VOLUME, &request)
                .await?,
        )?;
        Ok(volume_from_api(response.volume))
    }

    async fn resize_disk(
        &self,
        node: NodeId,
        provider_id: &str,
        disk: &str,
        size_gb: u64,
        resize_filesystem: bool,
    ) -> Result<DiskResizeOutcome, DomainError> {
        let request = ResizeDiskRequest {
            provider_id,
            disk,
            size_gb,
            resize_filesystem,
        };
        let result: agent_api::DiskResizeResult = decode(
            actions::STORAGE_RESIZE_DISK,
            self.action(node, actions::STORAGE_RESIZE_DISK, &request)
                .await?,
        )?;
        Ok(DiskResizeOutcome {
            volume_size_gb: result.volume_size_gb,
            filesystem_error: result.filesystem_error,
        })
    }

    async fn list_orphaned_disks(
        &self,
        node: NodeId,
    ) -> Result<Vec<OrphanedDiskInfo>, DomainError> {
        #[derive(Deserialize)]
        struct Disks {
            disks: Vec<ApiOrphanedDiskInfo>,
        }
        let disks: Disks = decode(
            actions::STORAGE_LIST_ORPHANED_DISKS,
            self.action(node, actions::STORAGE_LIST_ORPHANED_DISKS, &json!({}))
                .await?,
        )?;
        Ok(disks
            .disks
            .into_iter()
            .map(|disk| OrphanedDiskInfo {
                id: disk.id,
                pool: disk.pool,
                size_gb: disk.size_gb,
            })
            .collect())
    }

    async fn remove_orphaned_disk(&self, node: NodeId, id: &str) -> Result<(), DomainError> {
        let request = RemoveOrphanedDiskRequest { id: id.to_owned() };
        self.action(node, actions::STORAGE_REMOVE_ORPHANED_DISK, &request)
            .await
            .map(|_| ())
    }

    async fn list_smart(&self, node: NodeId) -> Result<Vec<SmartDiskInfo>, DomainError> {
        #[derive(Deserialize)]
        struct SmartDisks {
            disks: Vec<agent_api::SmartDiskInfo>,
        }
        let disks: SmartDisks = decode(
            actions::STORAGE_LIST_SMART,
            self.action(node, actions::STORAGE_LIST_SMART, &json!({}))
                .await?,
        )?;
        Ok(disks
            .disks
            .into_iter()
            .map(|disk| SmartDiskInfo {
                device: disk.device,
                health: disk.health,
            })
            .collect())
    }

    async fn list_raid(&self, node: NodeId) -> Result<Vec<RaidArrayInfo>, DomainError> {
        #[derive(Deserialize)]
        struct RaidArrays {
            arrays: Vec<agent_api::RaidArrayInfo>,
        }
        let arrays: RaidArrays = decode(
            actions::STORAGE_LIST_RAID,
            self.action(node, actions::STORAGE_LIST_RAID, &json!({}))
                .await?,
        )?;
        Ok(arrays
            .arrays
            .into_iter()
            .map(|array| RaidArrayInfo {
                device: array.device,
                state: array.state,
            })
            .collect())
    }

    async fn rebuild(
        &self,
        node: NodeId,
        provider_id: &str,
        template: &str,
        root_password: &str,
        hostname: Option<&str>,
    ) -> Result<(), DomainError> {
        self.rebuild_with_progress(node, provider_id, template, root_password, hostname, None)
            .await
    }

    async fn rebuild_with_progress(
        &self,
        node: NodeId,
        provider_id: &str,
        template: &str,
        root_password: &str,
        hostname: Option<&str>,
        progress: Option<&dyn ProgressObserver>,
    ) -> Result<(), DomainError> {
        let request = RebuildRequest {
            provider_id: provider_id.to_owned(),
            template: template.to_owned(),
            root_password: root_password.to_owned(),
            hostname: hostname.map(str::to_owned),
        };
        self.run_operation_unit(node, actions::INSTANCE_REBUILD, &request, progress)
            .await
    }

    async fn clone(
        &self,
        node: NodeId,
        provider_id: &str,
        spec: &CloneSpec,
    ) -> Result<String, DomainError> {
        self.clone_with_progress(node, provider_id, spec, None)
            .await
    }

    async fn clone_with_progress(
        &self,
        node: NodeId,
        provider_id: &str,
        spec: &CloneSpec,
        progress: Option<&dyn ProgressObserver>,
    ) -> Result<String, DomainError> {
        let request = CloneRequest {
            provider_id: provider_id.to_owned(),
            name: spec.name.clone(),
            snapshot: spec.snapshot,
            include_disks: spec.include_disks,
            target_node: spec.target_node.clone(),
        };
        self.run_operation_for_id(node, actions::INSTANCE_CLONE, &request, progress)
            .await
    }

    async fn rescue(
        &self,
        node: NodeId,
        provider_id: &str,
        password: &str,
    ) -> Result<(), DomainError> {
        let request = RescueRequest {
            provider_id: provider_id.to_owned(),
            password: password.to_owned(),
        };
        self.action(node, actions::INSTANCE_RESCUE, &request)
            .await
            .map(|_| ())
    }

    async fn disable_rescue(&self, node: NodeId, provider_id: &str) -> Result<(), DomainError> {
        let request = DisableRescueRequest {
            provider_id: provider_id.to_owned(),
        };
        self.action(node, actions::INSTANCE_DISABLE_RESCUE, &request)
            .await
            .map(|_| ())
    }

    async fn resize(
        &self,
        node: NodeId,
        provider_id: &str,
        cores: u32,
        memory_mb: u64,
        disk_gb: u64,
        live: bool,
    ) -> Result<(), DomainError> {
        self.resize_with_progress(node, provider_id, cores, memory_mb, disk_gb, live, None)
            .await
    }

    async fn resize_with_progress(
        &self,
        node: NodeId,
        provider_id: &str,
        cores: u32,
        memory_mb: u64,
        disk_gb: u64,
        live: bool,
        progress: Option<&dyn ProgressObserver>,
    ) -> Result<(), DomainError> {
        let request = ResizeRequest {
            provider_id: provider_id.to_owned(),
            cores,
            memory_mb,
            disk_gb,
            live,
        };
        self.run_operation_unit(node, actions::INSTANCE_RESIZE, &request, progress)
            .await
    }

    async fn migrate(
        &self,
        node: NodeId,
        provider_id: &str,
        spec: &MigrateSpec,
    ) -> Result<(), DomainError> {
        self.migrate_with_progress(node, provider_id, spec, None)
            .await
    }

    async fn migrate_with_progress(
        &self,
        node: NodeId,
        provider_id: &str,
        spec: &MigrateSpec,
        progress: Option<&dyn ProgressObserver>,
    ) -> Result<(), DomainError> {
        let request = MigrateRequest {
            provider_id: provider_id.to_owned(),
            target_node: spec.target_node.clone(),
            live: spec.live,
            disk_only: spec.disk_only,
            pool: spec.pool.clone(),
            format: spec.format.clone(),
        };
        self.run_operation_unit(node, actions::INSTANCE_MIGRATE, &request, progress)
            .await
    }

    async fn migrate_disk(
        &self,
        node: NodeId,
        provider_id: &str,
        spec: &MigrateDiskSpec,
    ) -> Result<(), DomainError> {
        let request = MigrateDiskRequest {
            provider_id: provider_id.to_owned(),
            from_pool: spec.from_pool.clone(),
            to_pool: spec.to_pool.clone(),
            format: spec.format.clone(),
        };
        self.action(node, actions::INSTANCE_MIGRATE_DISK, &request)
            .await
            .map(|_| ())
    }

    async fn cancel_transfer(&self, node: NodeId, provider_id: &str) -> Result<(), DomainError> {
        let request = agent_api::CancelTransferRequest {
            provider_id: provider_id.to_owned(),
        };
        self.action(node, actions::INSTANCE_CANCEL_TRANSFER, &request)
            .await
            .map(|_| ())
    }

    async fn transfer_instance(
        &self,
        node: NodeId,
        provider_id: &str,
        target_node: NodeId,
        allocations: &[String],
        credential: &str,
    ) -> Result<(), DomainError> {
        self.transfer_instance_with_progress(
            node,
            provider_id,
            target_node,
            allocations,
            credential,
            None,
        )
        .await
    }

    async fn transfer_instance_with_progress(
        &self,
        node: NodeId,
        provider_id: &str,
        target_node: NodeId,
        allocations: &[String],
        credential: &str,
        progress: Option<&dyn ProgressObserver>,
    ) -> Result<(), DomainError> {
        let export = ExportInstanceRequest {
            provider_id: provider_id.to_owned(),
            source_node: node.to_string(),
            target_node: target_node.to_string(),
            allocations: allocations.to_vec(),
            credential: credential.to_owned(),
        };
        let data = self
            .run_operation(node, actions::INSTANCE_EXPORT, &export, progress)
            .await?;
        let archive: ExportedArchive = decode(actions::INSTANCE_EXPORT, data)?;
        let archive = STANDARD.decode(archive.archive).map_err(|error| {
            DomainError::unavailable(format!("the node returned an invalid archive: {error}"))
        })?;
        let import = ImportInstanceRequest {
            provider_id: provider_id.to_owned(),
            source_node: node.to_string(),
            target_node: target_node.to_string(),
            allocations: allocations.to_vec(),
            credential: credential.to_owned(),
            archive,
        };
        self.run_operation_unit(target_node, actions::INSTANCE_IMPORT, &import, progress)
            .await
    }

    async fn set_hostname(
        &self,
        node: NodeId,
        provider_id: &str,
        hostname: &str,
    ) -> Result<(), DomainError> {
        let request = SetHostnameRequest {
            provider_id: provider_id.to_owned(),
            hostname: hostname.to_owned(),
        };
        self.action(node, actions::INSTANCE_SET_HOSTNAME, &request)
            .await
            .map(|_| ())
    }

    async fn update_instance_config(
        &self,
        node: NodeId,
        provider_id: &str,
        config: &InstanceConfiguration,
    ) -> Result<(), DomainError> {
        let request = UpdateInstanceConfigRequest {
            provider_id: provider_id.to_owned(),
            config: configuration_to_api(config),
        };
        self.action(node, actions::INSTANCE_UPDATE_CONFIG, &request)
            .await
            .map(|_| ())
    }

    async fn run_install_script(&self, node: NodeId, provider_id: &str) -> Result<(), DomainError> {
        self.run_install_script_with_progress(node, provider_id, None)
            .await
    }

    async fn run_install_script_with_progress(
        &self,
        node: NodeId,
        provider_id: &str,
        progress: Option<&dyn ProgressObserver>,
    ) -> Result<(), DomainError> {
        let request = RunInstallScriptRequest {
            provider_id: provider_id.to_owned(),
        };
        self.run_operation_unit(
            node,
            actions::INSTANCE_RUN_INSTALL_SCRIPT,
            &request,
            progress,
        )
        .await
    }

    async fn set_suspended(
        &self,
        node: NodeId,
        provider_id: &str,
        suspended: bool,
    ) -> Result<(), DomainError> {
        let request = SetInstanceSuspendedRequest {
            provider_id: provider_id.to_owned(),
            suspended,
        };
        self.action(node, actions::INSTANCE_SET_SUSPENDED, &request)
            .await
            .map(|_| ())
    }

    async fn install_logs(&self, node: NodeId, provider_id: &str) -> Result<String, DomainError> {
        let request = GetInstallLogsRequest {
            provider_id: provider_id.to_owned(),
        };
        let response: agent_api::GetInstallLogsResponse = decode(
            actions::INSTANCE_INSTALL_LOGS,
            self.action(node, actions::INSTANCE_INSTALL_LOGS, &request)
                .await?,
        )?;
        Ok(response.logs)
    }

    async fn set_root_password(
        &self,
        node: NodeId,
        provider_id: &str,
        password: &str,
    ) -> Result<(), DomainError> {
        let request = SetRootPasswordRequest {
            provider_id: provider_id.to_owned(),
            password: password.to_owned(),
        };
        self.action(node, actions::INSTANCE_SET_ROOT_PASSWORD, &request)
            .await
            .map(|_| ())
    }

    async fn apply_firewall(
        &self,
        node: NodeId,
        provider_id: &str,
        target: &domain_nodes::gateway::FirewallTargetSpec,
        rules: &[FirewallRuleSpec],
    ) -> Result<(), DomainError> {
        let request = ApplyFirewallRequest {
            provider_id: provider_id.to_owned(),
            kind: kind_from_name(&target.kind)?,
            public_ip: target.public_ip.clone(),
            public_ipv6: target.public_ipv6.clone(),
            public_ipv6_prefix: target.public_ipv6_prefix.clone(),
            public_ports: target
                .public_ports
                .iter()
                .map(|port| agent_api::PublicPort {
                    protocol: port.protocol.clone(),
                    port: port.port,
                })
                .collect(),
            rules: rules
                .iter()
                .map(|rule| ApiFirewallRule {
                    action: rule.action.clone(),
                    protocol: rule.protocol.clone(),
                    source: rule.source.clone(),
                    destination: rule.destination.clone(),
                    ports: rule.ports.clone(),
                })
                .collect(),
        };
        self.action(node, actions::FIREWALL_APPLY, &request)
            .await
            .map(|_| ())
    }

    async fn remove_firewall(&self, node: NodeId, provider_id: &str) -> Result<(), DomainError> {
        let request = RemoveFirewallRequest {
            provider_id: provider_id.to_owned(),
        };
        self.action(node, actions::FIREWALL_REMOVE, &request)
            .await
            .map(|_| ())
    }

    async fn bandwidth_usage(
        &self,
        node: NodeId,
        provider_id: &str,
    ) -> Result<BandwidthCounters, DomainError> {
        let usage: BandwidthUsage = decode(
            actions::FIREWALL_BANDWIDTH_USAGE,
            self.action(
                node,
                actions::FIREWALL_BANDWIDTH_USAGE,
                &json!({ "provider_id": provider_id }),
            )
            .await?,
        )?;
        Ok(BandwidthCounters {
            rx_bytes: usage.rx_bytes,
            tx_bytes: usage.tx_bytes,
        })
    }

    async fn apply_speed_caps(
        &self,
        node: NodeId,
        provider_id: &str,
        upload_kbps: u64,
        download_kbps: u64,
    ) -> Result<(), DomainError> {
        let request = ApplySpeedCapsRequest {
            provider_id: provider_id.to_owned(),
            upload_kbps,
            download_kbps,
        };
        self.action(node, actions::FIREWALL_APPLY_SPEED_CAPS, &request)
            .await
            .map(|_| ())
    }

    async fn open_vnc(
        &self,
        node: NodeId,
        provider_id: &str,
        keymap: &str,
    ) -> Result<VncSessionInfo, DomainError> {
        let request = OpenVncRequest {
            provider_id: provider_id.to_owned(),
            keymap: keymap.to_owned(),
        };
        let response: agent_api::VncSessionResponse = decode(
            actions::INSTANCE_OPEN_VNC,
            self.action(node, actions::INSTANCE_OPEN_VNC, &request)
                .await?,
        )?;
        Ok(VncSessionInfo {
            host: response.host,
            port: response.port,
            password: response.password,
            keymap: response.keymap,
            websocket_path: response.websocket_path,
        })
    }

    async fn set_vnc_password(
        &self,
        node: NodeId,
        provider_id: &str,
        password: &str,
    ) -> Result<(), DomainError> {
        let request = SetVncPasswordRequest {
            provider_id: provider_id.to_owned(),
            password: password.to_owned(),
        };
        self.action(node, actions::INSTANCE_SET_VNC_PASSWORD, &request)
            .await
            .map(|_| ())
    }

    async fn vnc_keymaps(&self, node: NodeId) -> Result<Vec<String>, DomainError> {
        let response: ListVncKeymapsResponse = decode(
            actions::INSTANCE_LIST_VNC_KEYMAPS,
            self.action(node, actions::INSTANCE_LIST_VNC_KEYMAPS, &json!({}))
                .await?,
        )?;
        Ok(response.keymaps)
    }

    async fn list_passthrough_devices(
        &self,
        node: NodeId,
    ) -> Result<Vec<PassthroughDeviceInfo>, DomainError> {
        #[derive(Deserialize)]
        struct Devices {
            devices: Vec<ApiPassthroughDeviceInfo>,
        }
        let devices: Devices = decode(
            actions::INSTANCE_LIST_PASSTHROUGH,
            self.action(node, actions::INSTANCE_LIST_PASSTHROUGH, &json!({}))
                .await?,
        )?;
        Ok(devices
            .devices
            .into_iter()
            .map(|device| PassthroughDeviceInfo {
                id: device.id,
                name: device.name,
                kind: device.kind,
                vendor: device.vendor,
                product: device.product,
                assigned_to: device.assigned_to,
            })
            .collect())
    }

    async fn attach_passthrough_device(
        &self,
        node: NodeId,
        provider_id: &str,
        device_id: &str,
        kind: &str,
    ) -> Result<(), DomainError> {
        let request = AttachPassthroughDeviceRequest {
            provider_id: provider_id.to_owned(),
            device_id: device_id.to_owned(),
            kind: kind.to_owned(),
        };
        self.action(node, actions::INSTANCE_ATTACH_PASSTHROUGH, &request)
            .await
            .map(|_| ())
    }

    async fn detach_passthrough_device(
        &self,
        node: NodeId,
        provider_id: &str,
        device_id: &str,
    ) -> Result<(), DomainError> {
        let request = DetachPassthroughDeviceRequest {
            provider_id: provider_id.to_owned(),
            device_id: device_id.to_owned(),
        };
        self.action(node, actions::INSTANCE_DETACH_PASSTHROUGH, &request)
            .await
            .map(|_| ())
    }

    async fn restore_backup(
        &self,
        node: NodeId,
        provider_id: &str,
        archive: &str,
    ) -> Result<(), DomainError> {
        let request = RestoreBackupRequest {
            provider_id: provider_id.to_owned(),
            archive: archive.to_owned(),
            truncate: false,
            backup_id: String::new(),
            store: None,
            url: None,
        };
        self.action(node, actions::INSTANCE_RESTORE_BACKUP, &request)
            .await
            .map(|_| ())
    }

    async fn configure_vpc_subnet(
        &self,
        node: NodeId,
        subnet_id: &str,
        cidr: &str,
        gateway: &str,
        dhcp: bool,
    ) -> Result<(), DomainError> {
        let request = ConfigureVpcSubnetRequest {
            subnet_id: subnet_id.to_owned(),
            cidr: cidr.to_owned(),
            gateway: gateway.to_owned(),
            dhcp,
        };
        self.action(node, actions::FIREWALL_CONFIGURE_VPC_SUBNET, &request)
            .await
            .map(|_| ())
    }

    async fn configure_vpc_tunnel(
        &self,
        node: NodeId,
        peering_id: &str,
        local_vpc: &str,
        remote_vpc: &str,
        endpoint: &str,
    ) -> Result<(), DomainError> {
        let request = ConfigureVpcTunnelRequest {
            peering_id: peering_id.to_owned(),
            local_vpc: local_vpc.to_owned(),
            remote_vpc: remote_vpc.to_owned(),
            endpoint: endpoint.to_owned(),
        };
        self.action(node, actions::FIREWALL_CONFIGURE_VPC_TUNNEL, &request)
            .await
            .map(|_| ())
    }

    async fn rebuild_dhcp(&self, node: NodeId, network: &str) -> Result<(), DomainError> {
        let request = RebuildDhcpRequest {
            network: network.to_owned(),
        };
        self.action(node, actions::FIREWALL_REBUILD_DHCP, &request)
            .await
            .map(|_| ())
    }

    async fn exec(
        &self,
        node: NodeId,
        provider_id: &str,
        command: &[String],
    ) -> Result<domain_nodes::gateway::ExecOutput, DomainError> {
        let request = ExecInstanceRequest {
            provider_id: provider_id.to_owned(),
            command: command.to_vec(),
        };
        let response: ExecInstanceResponse = decode(
            actions::INSTANCE_EXEC,
            self.action(node, actions::INSTANCE_EXEC, &request).await?,
        )?;
        Ok(domain_nodes::gateway::ExecOutput {
            exit_code: response.exit_code,
            stdout: response.stdout,
            stderr: response.stderr,
        })
    }

    async fn list_files(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
    ) -> Result<Vec<FileEntry>, DomainError> {
        let request = ListFilesRequest {
            provider_id: provider_id.to_owned(),
            path: path.to_owned(),
        };
        let response: ListFilesResponse = decode(
            actions::INSTANCE_LIST_FILES,
            self.action(node, actions::INSTANCE_LIST_FILES, &request)
                .await?,
        )?;
        Ok(response
            .entries
            .into_iter()
            .map(file_entry_from_api)
            .collect())
    }

    async fn search_files(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
        pattern: &str,
    ) -> Result<Vec<FileEntry>, DomainError> {
        let request = SearchFilesRequest {
            provider_id: provider_id.to_owned(),
            path: path.to_owned(),
            pattern: pattern.to_owned(),
        };
        let response: SearchFilesResponse = decode(
            actions::INSTANCE_SEARCH_FILES,
            self.action(node, actions::INSTANCE_SEARCH_FILES, &request)
                .await?,
        )?;
        Ok(response
            .entries
            .into_iter()
            .map(file_entry_from_api)
            .collect())
    }

    async fn read_file(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
        max_bytes: u64,
    ) -> Result<FileContent, DomainError> {
        let request = ReadFileRequest {
            provider_id: provider_id.to_owned(),
            path: path.to_owned(),
            max_bytes,
        };
        let response: ReadFileResponse = decode(
            actions::INSTANCE_READ_FILE,
            self.action(node, actions::INSTANCE_READ_FILE, &request)
                .await?,
        )?;
        Ok(FileContent {
            content: response.content,
            entry: file_entry_from_api(response.entry),
        })
    }

    async fn write_file(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
        content: &[u8],
    ) -> Result<FileEntry, DomainError> {
        let request = agent_api::WriteFileRequest {
            provider_id: provider_id.to_owned(),
            path: path.to_owned(),
            content: content.to_vec(),
        };
        let response: FileEntryResponse = decode(
            actions::INSTANCE_WRITE_FILE,
            self.action(node, actions::INSTANCE_WRITE_FILE, &request)
                .await?,
        )?;
        Ok(file_entry_from_api(response.entry))
    }

    async fn create_directory(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
    ) -> Result<FileEntry, DomainError> {
        let request = CreateDirectoryRequest {
            provider_id: provider_id.to_owned(),
            path: path.to_owned(),
        };
        let response: FileEntryResponse = decode(
            actions::INSTANCE_CREATE_DIRECTORY,
            self.action(node, actions::INSTANCE_CREATE_DIRECTORY, &request)
                .await?,
        )?;
        Ok(file_entry_from_api(response.entry))
    }

    async fn rename_file(
        &self,
        node: NodeId,
        provider_id: &str,
        source: &str,
        destination: &str,
    ) -> Result<FileEntry, DomainError> {
        let request = RenameFileRequest {
            provider_id: provider_id.to_owned(),
            source: source.to_owned(),
            destination: destination.to_owned(),
        };
        let response: FileEntryResponse = decode(
            actions::INSTANCE_RENAME_FILE,
            self.action(node, actions::INSTANCE_RENAME_FILE, &request)
                .await?,
        )?;
        Ok(file_entry_from_api(response.entry))
    }

    async fn copy_file(
        &self,
        node: NodeId,
        provider_id: &str,
        source: &str,
        destination: &str,
    ) -> Result<FileEntry, DomainError> {
        let request = CopyFileRequest {
            provider_id: provider_id.to_owned(),
            source: source.to_owned(),
            destination: destination.to_owned(),
        };
        let response: FileEntryResponse = decode(
            actions::INSTANCE_COPY_FILE,
            self.action(node, actions::INSTANCE_COPY_FILE, &request)
                .await?,
        )?;
        Ok(file_entry_from_api(response.entry))
    }

    async fn delete_files(
        &self,
        node: NodeId,
        provider_id: &str,
        paths: &[String],
    ) -> Result<Vec<String>, DomainError> {
        let request = DeleteFilesRequest {
            provider_id: provider_id.to_owned(),
            paths: paths.to_vec(),
        };
        let response: agent_api::DeleteFilesResponse = decode(
            actions::INSTANCE_DELETE_FILES,
            self.action(node, actions::INSTANCE_DELETE_FILES, &request)
                .await?,
        )?;
        Ok(response.deleted)
    }

    async fn chmod_file(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
        permissions: &str,
    ) -> Result<FileEntry, DomainError> {
        let request = ChmodFileRequest {
            provider_id: provider_id.to_owned(),
            path: path.to_owned(),
            permissions: permissions.to_owned(),
        };
        let response: FileEntryResponse = decode(
            actions::INSTANCE_CHMOD_FILE,
            self.action(node, actions::INSTANCE_CHMOD_FILE, &request)
                .await?,
        )?;
        Ok(file_entry_from_api(response.entry))
    }

    async fn compress_files(
        &self,
        node: NodeId,
        provider_id: &str,
        destination: &str,
        sources: &[String],
        format: &str,
    ) -> Result<FileEntry, DomainError> {
        let request = CompressFilesRequest {
            provider_id: provider_id.to_owned(),
            destination: destination.to_owned(),
            sources: sources.to_vec(),
            format: format.to_owned(),
        };
        let response: FileEntryResponse = decode(
            actions::INSTANCE_COMPRESS_FILES,
            self.action(node, actions::INSTANCE_COMPRESS_FILES, &request)
                .await?,
        )?;
        Ok(file_entry_from_api(response.entry))
    }

    async fn decompress_file(
        &self,
        node: NodeId,
        provider_id: &str,
        source: &str,
        destination: &str,
    ) -> Result<Vec<FileEntry>, DomainError> {
        let request = agent_api::DecompressFileRequest {
            provider_id: provider_id.to_owned(),
            source: source.to_owned(),
            destination: destination.to_owned(),
        };
        let response: agent_api::DecompressFileResponse = decode(
            actions::INSTANCE_DECOMPRESS_FILE,
            self.action(node, actions::INSTANCE_DECOMPRESS_FILE, &request)
                .await?,
        )?;
        Ok(response
            .entries
            .into_iter()
            .map(file_entry_from_api)
            .collect())
    }

    async fn pull_file(
        &self,
        node: NodeId,
        provider_id: &str,
        url: &str,
        directory: &str,
        filename: &str,
        header: &str,
    ) -> Result<FileEntry, DomainError> {
        let request = PullFileRequest {
            provider_id: provider_id.to_owned(),
            url: url.to_owned(),
            directory: directory.to_owned(),
            filename: filename.to_owned(),
            header: header.to_owned(),
        };
        let response: FileEntryResponse = decode(
            actions::INSTANCE_PULL_FILE,
            self.action(node, actions::INSTANCE_PULL_FILE, &request)
                .await?,
        )?;
        Ok(file_entry_from_api(response.entry))
    }

    async fn download_file(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
        token: &str,
    ) -> Result<Vec<u8>, DomainError> {
        let request = DownloadFileRequest {
            provider_id: provider_id.to_owned(),
            path: path.to_owned(),
            token: token.to_owned(),
        };
        let response: DownloadFileResponse = decode(
            actions::INSTANCE_DOWNLOAD_FILE,
            self.action(node, actions::INSTANCE_DOWNLOAD_FILE, &request)
                .await?,
        )?;
        Ok(response.content)
    }

    async fn upload_file(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
        content: &[u8],
        token: &str,
        max_bytes: u64,
    ) -> Result<FileEntry, DomainError> {
        let request = UploadFileRequest {
            provider_id: provider_id.to_owned(),
            path: path.to_owned(),
            token: token.to_owned(),
            content: content.to_vec(),
            max_bytes,
        };
        let response: UploadFileResponse = decode(
            actions::INSTANCE_UPLOAD_FILE,
            self.action(node, actions::INSTANCE_UPLOAD_FILE, &request)
                .await?,
        )?;
        Ok(file_entry_from_api(response.entry))
    }

    async fn relay_download_file(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
    ) -> Result<Vec<u8>, DomainError> {
        AgentPool::relay_download_file(self, node, provider_id, path).await
    }

    async fn relay_upload_file(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
        content: &[u8],
    ) -> Result<FileEntry, DomainError> {
        AgentPool::relay_upload_file(self, node, provider_id, path, content).await
    }

    async fn create_backup(
        &self,
        node: NodeId,
        provider_id: &str,
        spec: &CreateBackupSpec,
    ) -> Result<BackupArchive, DomainError> {
        let request = CreateBackupRequest {
            provider_id: provider_id.to_owned(),
            backup_id: spec.backup_id.clone(),
            name: spec.name.clone(),
            ignored_files: spec.ignored_files.clone(),
            include_configuration: spec.include_configuration,
            configuration: spec.configuration.clone(),
            store: store_to_api(&spec.store),
        };
        let archive: ApiBackupArchive = decode(
            actions::INSTANCE_CREATE_BACKUP,
            self.run_operation(node, actions::INSTANCE_CREATE_BACKUP, &request, None)
                .await?,
        )?;
        Ok(BackupArchive {
            backup_id: archive.backup_id,
            status: backup_status_from_api(archive.status),
            size_bytes: archive.size_bytes,
            checksum: archive.checksum,
            location: archive.location,
            completed_at_unix_ms: archive.completed_at_unix_ms,
        })
    }

    async fn delete_backup(
        &self,
        node: NodeId,
        provider_id: &str,
        backup_id: &str,
        store: &BackupStore,
    ) -> Result<(), DomainError> {
        let request = DeleteBackupRequest {
            provider_id: provider_id.to_owned(),
            backup_id: backup_id.to_owned(),
            store: store_to_api(store),
        };
        self.action(node, actions::INSTANCE_DELETE_BACKUP, &request)
            .await
            .map(|_| ())
    }

    async fn restore_backup_from_store(
        &self,
        node: NodeId,
        provider_id: &str,
        backup_id: &str,
        store: &BackupStore,
        truncate: bool,
    ) -> Result<(), DomainError> {
        let request = RestoreBackupRequest {
            provider_id: provider_id.to_owned(),
            archive: String::new(),
            truncate,
            backup_id: backup_id.to_owned(),
            store: Some(store_to_api(store)),
            url: None,
        };
        self.action(node, actions::INSTANCE_RESTORE_BACKUP, &request)
            .await
            .map(|_| ())
    }

    async fn restore_backup_from_key(
        &self,
        node: NodeId,
        provider_id: &str,
        store: &BackupStore,
        truncate: bool,
    ) -> Result<(), DomainError> {
        let request = RestoreBackupRequest {
            provider_id: provider_id.to_owned(),
            archive: String::new(),
            truncate,
            backup_id: String::new(),
            store: Some(store_to_api(store)),
            url: None,
        };
        self.action(node, actions::INSTANCE_RESTORE_BACKUP, &request)
            .await
            .map(|_| ())
    }

    async fn restore_backup_from_url(
        &self,
        node: NodeId,
        provider_id: &str,
        url: &str,
        truncate: bool,
    ) -> Result<(), DomainError> {
        let request = RestoreBackupRequest {
            provider_id: provider_id.to_owned(),
            archive: String::new(),
            truncate,
            backup_id: String::new(),
            store: None,
            url: Some(url.to_owned()),
        };
        self.action(node, actions::INSTANCE_RESTORE_BACKUP, &request)
            .await
            .map(|_| ())
    }

    async fn download_backup(
        &self,
        node: NodeId,
        provider_id: &str,
        backup_id: &str,
        store: &BackupStore,
    ) -> Result<Vec<u8>, DomainError> {
        let request = DownloadBackupRequest {
            provider_id: provider_id.to_owned(),
            backup_id: backup_id.to_owned(),
            store: store_to_api(store),
        };
        let response: DownloadBackupResponse = decode(
            actions::INSTANCE_DOWNLOAD_BACKUP,
            self.action(node, actions::INSTANCE_DOWNLOAD_BACKUP, &request)
                .await?,
        )?;
        Ok(response.content)
    }
}

fn pool_source_to_api(source: &PoolSource) -> agent_api::PoolSource {
    match source {
        PoolSource::Directory { path } => agent_api::PoolSource::Directory { path: path.clone() },
        PoolSource::ZfsDataset { dataset } => agent_api::PoolSource::ZfsDataset {
            dataset: dataset.clone(),
        },
        PoolSource::LvmVolumeGroup { volume_group } => agent_api::PoolSource::LvmVolumeGroup {
            volume_group: volume_group.clone(),
        },
        PoolSource::CephPool { pool } => agent_api::PoolSource::CephPool { pool: pool.clone() },
    }
}

fn pool_source_from_api(source: agent_api::PoolSource) -> PoolSource {
    match source {
        agent_api::PoolSource::Directory { path } => PoolSource::Directory { path },
        agent_api::PoolSource::ZfsDataset { dataset } => PoolSource::ZfsDataset { dataset },
        agent_api::PoolSource::LvmVolumeGroup { volume_group } => {
            PoolSource::LvmVolumeGroup { volume_group }
        }
        agent_api::PoolSource::CephPool { pool } => PoolSource::CephPool { pool },
    }
}

fn pool_config_from_api(config: agent_api::storage::PoolConfig) -> PoolConfig {
    PoolConfig {
        name: config.name,
        driver: config.driver,
        source: pool_source_from_api(config.source),
        configuration: config.configuration,
        total_bytes: config.total_bytes,
        used_bytes: config.used_bytes,
    }
}

fn data_port_ticket_from_api(ticket: agent_api::DataPortTicket) -> domain_nodes::DataPortTicket {
    domain_nodes::DataPortTicket {
        url: ticket.url,
        ticket: ticket.ticket,
        expires_at_unix_ms: ticket.expires_at_unix_ms,
    }
}
