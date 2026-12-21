//! `NodeGatewayParity` for [`AgentPool`]: media, storage, lifecycle, network,
//! VNC and passthrough calls over the agent's gRPC protocol.

use async_trait::async_trait;
use domain_nodes::gateway::{
    BackupArchive, BackupStore, BandwidthCounters, CloneSpec, CreateBackupSpec, DiskResizeOutcome,
    FileContent, FileEntry, FirewallRuleSpec, InstanceConfiguration, InstanceState, MediaEntry,
    MigrateDiskSpec, MigrateSpec, NodeGatewayParity, OrphanedDiskInfo, OsImage,
    PassthroughDeviceInfo, PoolInfo, RaidArrayInfo, SmartDiskInfo, VncSessionInfo, VolumeInfo,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use leaf_proto::agent::v1;
use leaf_proto::agent::v1::node_agent_client::NodeAgentClient;

use crate::{AgentPool, instance_error, reported_failure, unavailable};

/// Run one unary RPC with a retry on a fresh connection.
macro_rules! parity_call {
    ($self:ident, $node:ident, $request:expr, $method:ident) => {{
        let request = $request;
        $self
            .call($node, |mut client| {
                let request = request.clone();
                async move {
                    NodeAgentClient::$method(&mut client, request)
                        .await
                        .map(tonic::Response::into_inner)
                }
            })
            .await
    }};
}

/// Start one server-streaming RPC with a retry on a fresh connection.
macro_rules! parity_stream {
    ($self:ident, $node:ident, $request:expr, $method:ident) => {{
        let request = $request;
        $self
            .call($node, |mut client| {
                let request = request.clone();
                async move {
                    NodeAgentClient::$method(&mut client, request)
                        .await
                        .map(tonic::Response::into_inner)
                }
            })
            .await
    }};
}

/// Run one unary RPC with a retry, mapping failures through `map`.
macro_rules! parity_call_mapped {
    ($self:ident, $node:ident, $request:expr, $method:ident, $map:path) => {{
        let request = $request;
        $self
            .call_mapped(
                $node,
                |mut client| {
                    let request = request.clone();
                    async move {
                        NodeAgentClient::$method(&mut client, request)
                            .await
                            .map(tonic::Response::into_inner)
                    }
                },
                $map,
            )
            .await
    }};
}

/// Start one server-streaming RPC with a retry, mapping failures through `map`.
macro_rules! parity_stream_mapped {
    ($self:ident, $node:ident, $request:expr, $method:ident, $map:path) => {{
        let request = $request;
        $self
            .call_mapped(
                $node,
                |mut client| {
                    let request = request.clone();
                    async move {
                        NodeAgentClient::$method(&mut client, request)
                            .await
                            .map(tonic::Response::into_inner)
                    }
                },
                $map,
            )
            .await
    }};
}

#[async_trait]
impl NodeGatewayParity for AgentPool {
    async fn instance_state(
        &self,
        node: NodeId,
        provider_id: &str,
    ) -> Result<InstanceState, DomainError> {
        let response = parity_call_mapped!(
            self,
            node,
            v1::GetInstanceStateRequest {
                provider_id: provider_id.to_owned(),
            },
            get_instance_state,
            instance_error
        )?;
        let state = v1::InstanceState::try_from(response.state).map_err(|_| {
            DomainError::unavailable(format!("unknown instance state {}", response.state))
        })?;
        Ok(match state {
            v1::InstanceState::Provisioning => InstanceState::Provisioning,
            v1::InstanceState::Running => InstanceState::Running,
            v1::InstanceState::Stopped => InstanceState::Stopped,
            v1::InstanceState::Error => InstanceState::Error,
            v1::InstanceState::Deleting => InstanceState::Deleting,
            v1::InstanceState::Unspecified => {
                return Err(DomainError::unavailable(
                    "the instance state is unspecified".to_owned(),
                ));
            }
        })
    }

    async fn list_media(&self, node: NodeId, kind: &str) -> Result<Vec<MediaEntry>, DomainError> {
        let media_kind = media_kind_from_name(kind)?;
        let response = parity_call!(
            self,
            node,
            v1::ListMediaRequest { kind: media_kind },
            list_media
        )?;
        Ok(response
            .entries
            .into_iter()
            .map(|entry| MediaEntry {
                id: entry.id,
                name: entry.name,
                kind: match v1::MediaKind::try_from(entry.kind) {
                    Ok(v1::MediaKind::Template) => "template".to_owned(),
                    Ok(v1::MediaKind::Iso) => "iso".to_owned(),
                    _ => "unknown".to_owned(),
                },
                available: entry.available,
                size_bytes: entry.size_bytes,
            })
            .collect())
    }

    async fn list_os_images(&self, node: NodeId) -> Result<Vec<OsImage>, DomainError> {
        let response = parity_call!(self, node, v1::ListOsImagesRequest {}, list_os_images)?;
        Ok(response
            .images
            .into_iter()
            .map(os_image_from_proto)
            .collect())
    }

    async fn delete_media(&self, node: NodeId, kind: &str, id: &str) -> Result<(), DomainError> {
        let media_kind = media_kind_from_name(kind)?;
        let request = v1::DeleteMediaRequest {
            kind: media_kind,
            id: id.to_owned(),
        };
        parity_call!(self, node, request, delete_media).map(|_response| ())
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
        let media_kind = media_kind_from_name(kind)?;
        let request = v1::DownloadMediaRequest {
            kind: media_kind,
            id: id.to_owned(),
            name: name.to_owned(),
            source: source.to_owned(),
            source_kind: source_kind.to_owned(),
            instance_kind: instance_kind_from_name(image_kind) as i32,
        };
        let mut stream = parity_stream!(self, node, request, download_media)?;
        drain_progress(node, &mut stream).await
    }

    async fn create_template(
        &self,
        node: NodeId,
        provider_id: &str,
        name: &str,
        description: &str,
    ) -> Result<(), DomainError> {
        let request = v1::CreateTemplateRequest {
            provider_id: provider_id.to_owned(),
            name: name.to_owned(),
            description: description.to_owned(),
        };
        let mut stream = parity_stream!(self, node, request, create_template)?;
        drain_progress(node, &mut stream).await
    }

    async fn attach_iso(
        &self,
        node: NodeId,
        provider_id: &str,
        iso_id: &str,
        slot: &str,
        boot: bool,
    ) -> Result<(), DomainError> {
        let request = v1::AttachIsoRequest {
            provider_id: provider_id.to_owned(),
            iso_id: iso_id.to_owned(),
            slot: slot.to_owned(),
            boot,
        };
        parity_call!(self, node, request, attach_iso).map(|_response| ())
    }

    async fn detach_iso(
        &self,
        node: NodeId,
        provider_id: &str,
        slot: &str,
    ) -> Result<(), DomainError> {
        let request = v1::DetachIsoRequest {
            provider_id: provider_id.to_owned(),
            slot: slot.to_owned(),
        };
        parity_call!(self, node, request, detach_iso).map(|_response| ())
    }

    async fn list_pools(&self, node: NodeId) -> Result<Vec<PoolInfo>, DomainError> {
        let response = parity_call!(self, node, v1::ListPoolsRequest {}, list_pools)?;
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

    async fn create_volume(
        &self,
        node: NodeId,
        pool: &str,
        name: &str,
        size_gb: u64,
    ) -> Result<VolumeInfo, DomainError> {
        let request = v1::CreateVolumeRequest {
            pool: pool.to_owned(),
            name: name.to_owned(),
            size_gb,
        };
        let response = parity_call!(self, node, request, create_volume)?;
        Ok(volume_from_proto(response.volume))
    }

    async fn delete_volume(&self, node: NodeId, pool: &str, name: &str) -> Result<(), DomainError> {
        let request = v1::DeleteVolumeRequest {
            pool: pool.to_owned(),
            name: name.to_owned(),
        };
        parity_call!(self, node, request, delete_volume).map(|_response| ())
    }

    async fn resize_volume(
        &self,
        node: NodeId,
        pool: &str,
        name: &str,
        size_gb: u64,
    ) -> Result<VolumeInfo, DomainError> {
        let request = v1::ResizeVolumeRequest {
            pool: pool.to_owned(),
            name: name.to_owned(),
            size_gb,
        };
        let response = parity_call!(self, node, request, resize_volume)?;
        Ok(volume_from_proto(response.volume))
    }

    async fn resize_disk(
        &self,
        node: NodeId,
        provider_id: &str,
        disk: &str,
        size_gb: u64,
        resize_filesystem: bool,
    ) -> Result<DiskResizeOutcome, DomainError> {
        let request = v1::ResizeDiskRequest {
            provider_id: provider_id.to_owned(),
            disk: disk.to_owned(),
            size_gb,
            resize_filesystem,
        };
        let response = parity_call_mapped!(self, node, request, resize_disk, instance_error)?;
        Ok(DiskResizeOutcome {
            volume_size_gb: response.volume_size_gb,
            filesystem_error: if response.filesystem_error.is_empty() {
                None
            } else {
                Some(response.filesystem_error)
            },
        })
    }

    async fn list_orphaned_disks(
        &self,
        node: NodeId,
    ) -> Result<Vec<OrphanedDiskInfo>, DomainError> {
        let response = parity_call!(
            self,
            node,
            v1::ListOrphanedDisksRequest {},
            list_orphaned_disks
        )?;
        Ok(response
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
        let request = v1::RemoveOrphanedDiskRequest { id: id.to_owned() };
        parity_call!(self, node, request, remove_orphaned_disk).map(|_response| ())
    }

    async fn list_smart(&self, node: NodeId) -> Result<Vec<SmartDiskInfo>, DomainError> {
        let response = parity_call!(self, node, v1::ListSmartRequest {}, list_smart)?;
        Ok(response
            .disks
            .into_iter()
            .map(|disk| SmartDiskInfo {
                device: disk.device,
                health: disk.health,
            })
            .collect())
    }

    async fn list_raid(&self, node: NodeId) -> Result<Vec<RaidArrayInfo>, DomainError> {
        let response = parity_call!(self, node, v1::ListRaidRequest {}, list_raid)?;
        Ok(response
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
        let request = v1::RebuildRequest {
            provider_id: provider_id.to_owned(),
            template: template.to_owned(),
            root_password: root_password.to_owned(),
            hostname: hostname.unwrap_or_default().to_owned(),
        };
        let mut stream = parity_stream_mapped!(self, node, request, rebuild, instance_error)?;
        drain_progress(node, &mut stream).await
    }

    async fn clone(
        &self,
        node: NodeId,
        provider_id: &str,
        spec: &CloneSpec,
    ) -> Result<String, DomainError> {
        let request = v1::CloneRequest {
            provider_id: provider_id.to_owned(),
            name: spec.name.clone(),
            snapshot: spec.snapshot,
            include_disks: spec.include_disks,
            target_node: spec.target_node.clone().unwrap_or_default(),
        };
        let mut stream = parity_stream_mapped!(self, node, request, clone, instance_error)?;
        let mut id = None;
        while let Some(message) = stream
            .message()
            .await
            .map_err(|status| instance_error(node, &status))?
        {
            match message.event {
                Some(v1::provision_progress::Event::Success(success)) => {
                    id = Some(success.provider_id);
                }
                Some(v1::provision_progress::Event::Failure(failure)) => {
                    return Err(reported_failure(failure.error));
                }
                Some(v1::provision_progress::Event::Step(_)) | None => {}
            }
        }
        id.ok_or_else(|| {
            DomainError::unavailable("the clone stream ended without success".to_owned())
        })
    }

    async fn rescue(
        &self,
        node: NodeId,
        provider_id: &str,
        password: &str,
    ) -> Result<(), DomainError> {
        let request = v1::RescueRequest {
            provider_id: provider_id.to_owned(),
            password: password.to_owned(),
        };
        parity_call_mapped!(self, node, request, rescue, instance_error).map(|_response| ())
    }

    async fn disable_rescue(&self, node: NodeId, provider_id: &str) -> Result<(), DomainError> {
        let request = v1::DisableRescueRequest {
            provider_id: provider_id.to_owned(),
        };
        parity_call_mapped!(self, node, request, disable_rescue, instance_error).map(|_response| ())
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
        let request = v1::ResizeRequest {
            provider_id: provider_id.to_owned(),
            cores,
            memory_mb,
            disk_gb,
            live,
        };
        let mut stream = parity_stream_mapped!(self, node, request, resize, instance_error)?;
        drain_progress(node, &mut stream).await
    }

    async fn migrate(
        &self,
        node: NodeId,
        provider_id: &str,
        spec: &MigrateSpec,
    ) -> Result<(), DomainError> {
        let request = v1::MigrateRequest {
            provider_id: provider_id.to_owned(),
            target_node: spec.target_node.clone(),
            live: spec.live,
            disk_only: spec.disk_only,
            pool: spec.pool.clone().unwrap_or_default(),
            format: spec.format.clone().unwrap_or_default(),
        };
        let mut stream = parity_stream_mapped!(self, node, request, migrate, instance_error)?;
        drain_progress(node, &mut stream).await
    }

    async fn migrate_disk(
        &self,
        node: NodeId,
        provider_id: &str,
        spec: &MigrateDiskSpec,
    ) -> Result<(), DomainError> {
        let request = v1::MigrateDiskRequest {
            provider_id: provider_id.to_owned(),
            from_pool: spec.from_pool.clone(),
            to_pool: spec.to_pool.clone(),
            format: spec.format.clone().unwrap_or_default(),
        };
        parity_call_mapped!(self, node, request, migrate_disk, instance_error).map(|_response| ())
    }

    async fn cancel_transfer(&self, node: NodeId, provider_id: &str) -> Result<(), DomainError> {
        let request = v1::CancelTransferRequest {
            provider_id: provider_id.to_owned(),
        };
        parity_call_mapped!(self, node, request, cancel_transfer, instance_error)
            .map(|_response| ())
    }

    async fn transfer_instance(
        &self,
        node: NodeId,
        provider_id: &str,
        target_node: NodeId,
        allocations: &[String],
        credential: &str,
    ) -> Result<(), DomainError> {
        let export = v1::ExportInstanceRequest {
            provider_id: provider_id.to_owned(),
            source_node: node.to_string(),
            target_node: target_node.to_string(),
            allocations: allocations.to_vec(),
            credential: credential.to_owned(),
        };
        let mut stream = parity_stream_mapped!(self, node, export, export_instance, file_error)?;
        let archive = drain_transfer(node, &mut stream).await?;
        let import = v1::ImportInstanceRequest {
            provider_id: provider_id.to_owned(),
            source_node: node.to_string(),
            target_node: target_node.to_string(),
            allocations: allocations.to_vec(),
            credential: credential.to_owned(),
            archive,
        };
        let mut stream =
            parity_stream_mapped!(self, target_node, import, import_instance, file_error)?;
        drain_transfer(target_node, &mut stream).await.map(|_| ())
    }

    async fn set_hostname(
        &self,
        node: NodeId,
        provider_id: &str,
        hostname: &str,
    ) -> Result<(), DomainError> {
        let request = v1::SetHostnameRequest {
            provider_id: provider_id.to_owned(),
            hostname: hostname.to_owned(),
        };
        parity_call_mapped!(self, node, request, set_hostname, instance_error).map(|_response| ())
    }

    async fn update_instance_config(
        &self,
        node: NodeId,
        provider_id: &str,
        config: &InstanceConfiguration,
    ) -> Result<(), DomainError> {
        let request = v1::UpdateInstanceConfigRequest {
            provider_id: provider_id.to_owned(),
            cores: config.cores,
            memory_mb: config.memory_mb,
            disk_gb: config.disk_gb,
            image: config.image.clone(),
            environment: config
                .environment
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
            startup: config.startup.clone(),
            allocations: config
                .allocations
                .iter()
                .map(|allocation| v1::InstanceAllocation {
                    id: allocation.id.clone(),
                    ip: allocation.ip.clone(),
                    port: u32::from(allocation.port),
                    primary: allocation.primary,
                })
                .collect(),
            mounts: config
                .mounts
                .iter()
                .map(|mount| v1::InstanceMount {
                    source: mount.source.clone(),
                    target: mount.target.clone(),
                    read_only: mount.read_only,
                })
                .collect(),
            process_configuration: config.process_configuration.clone(),
            extras: config
                .extras
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        };
        parity_call_mapped!(self, node, request, update_instance_config, instance_error)
            .map(|_response| ())
    }

    async fn run_install_script(&self, node: NodeId, provider_id: &str) -> Result<(), DomainError> {
        let request = v1::RunInstallScriptRequest {
            provider_id: provider_id.to_owned(),
        };
        let mut stream =
            parity_stream_mapped!(self, node, request, run_install_script, instance_error)?;
        drain_progress(node, &mut stream).await
    }

    async fn set_suspended(
        &self,
        node: NodeId,
        provider_id: &str,
        suspended: bool,
    ) -> Result<(), DomainError> {
        let request = v1::SetInstanceSuspendedRequest {
            provider_id: provider_id.to_owned(),
            suspended,
        };
        parity_call_mapped!(self, node, request, set_instance_suspended, instance_error)
            .map(|_response| ())
    }

    async fn install_logs(&self, node: NodeId, provider_id: &str) -> Result<String, DomainError> {
        let request = v1::GetInstallLogsRequest {
            provider_id: provider_id.to_owned(),
        };
        let response = parity_call_mapped!(self, node, request, get_install_logs, instance_error)?;
        Ok(response.logs)
    }

    async fn set_root_password(
        &self,
        node: NodeId,
        provider_id: &str,
        password: &str,
    ) -> Result<(), DomainError> {
        let request = v1::SetRootPasswordRequest {
            provider_id: provider_id.to_owned(),
            password: password.to_owned(),
        };
        parity_call_mapped!(self, node, request, set_root_password, instance_error)
            .map(|_response| ())
    }

    async fn apply_firewall(
        &self,
        node: NodeId,
        provider_id: &str,
        target: &domain_nodes::gateway::FirewallTargetSpec,
        rules: &[FirewallRuleSpec],
    ) -> Result<(), DomainError> {
        let rules = rules
            .iter()
            .map(|rule| v1::FirewallRuleSpec {
                action: rule.action.clone(),
                protocol: rule.protocol.clone(),
                source: rule.source.clone(),
                destination: rule.destination.clone(),
                ports: rule.ports.clone(),
            })
            .collect();
        let kind = match target.kind.as_str() {
            "vm" => v1::InstanceKind::Vm,
            "container" => v1::InstanceKind::Container,
            "game" => v1::InstanceKind::Game,
            other => {
                return Err(DomainError::validation(
                    "kind",
                    format!("unknown instance kind `{other}`"),
                ));
            }
        };
        let request = v1::ApplyFirewallRequest {
            provider_id: provider_id.to_owned(),
            rules,
            kind: kind as i32,
            public_ip: target.public_ip.clone().unwrap_or_default(),
            public_ipv6: target.public_ipv6.clone().unwrap_or_default(),
            public_ipv6_prefix: target.public_ipv6_prefix.clone().unwrap_or_default(),
        };
        parity_call_mapped!(self, node, request, apply_firewall, instance_error).map(|_response| ())
    }

    async fn remove_firewall(&self, node: NodeId, provider_id: &str) -> Result<(), DomainError> {
        let request = v1::RemoveFirewallRequest {
            provider_id: provider_id.to_owned(),
        };
        parity_call_mapped!(self, node, request, remove_firewall, instance_error)
            .map(|_response| ())
    }

    async fn bandwidth_usage(
        &self,
        node: NodeId,
        provider_id: &str,
    ) -> Result<BandwidthCounters, DomainError> {
        let request = v1::GetBandwidthUsageRequest {
            provider_id: provider_id.to_owned(),
        };
        let response =
            parity_call_mapped!(self, node, request, get_bandwidth_usage, instance_error)?;
        Ok(BandwidthCounters {
            rx_bytes: response.rx_bytes,
            tx_bytes: response.tx_bytes,
        })
    }

    async fn apply_speed_caps(
        &self,
        node: NodeId,
        provider_id: &str,
        upload_kbps: u64,
        download_kbps: u64,
    ) -> Result<(), DomainError> {
        let request = v1::ApplySpeedCapsRequest {
            provider_id: provider_id.to_owned(),
            upload_kbps,
            download_kbps,
        };
        parity_call_mapped!(self, node, request, apply_speed_caps, instance_error)
            .map(|_response| ())
    }

    async fn open_vnc(
        &self,
        node: NodeId,
        provider_id: &str,
        keymap: &str,
    ) -> Result<VncSessionInfo, DomainError> {
        let request = v1::OpenVncRequest {
            provider_id: provider_id.to_owned(),
            keymap: keymap.to_owned(),
        };
        let response = parity_call_mapped!(self, node, request, open_vnc, instance_error)?;
        Ok(VncSessionInfo {
            host: response.host,
            port: u16::try_from(response.port).unwrap_or(0),
            password: response.password,
            keymap: response.keymap,
            websocket_path: if response.websocket_path.is_empty() {
                None
            } else {
                Some(response.websocket_path)
            },
        })
    }

    async fn set_vnc_password(
        &self,
        node: NodeId,
        provider_id: &str,
        password: &str,
    ) -> Result<(), DomainError> {
        let request = v1::SetVncPasswordRequest {
            provider_id: provider_id.to_owned(),
            password: password.to_owned(),
        };
        parity_call_mapped!(self, node, request, set_vnc_password, instance_error)
            .map(|_response| ())
    }

    async fn vnc_keymaps(&self, node: NodeId) -> Result<Vec<String>, DomainError> {
        let response = parity_call!(self, node, v1::ListVncKeymapsRequest {}, list_vnc_keymaps)?;
        Ok(response.keymaps)
    }

    async fn list_passthrough_devices(
        &self,
        node: NodeId,
    ) -> Result<Vec<PassthroughDeviceInfo>, DomainError> {
        let response = parity_call!(
            self,
            node,
            v1::ListPassthroughDevicesRequest {},
            list_passthrough_devices
        )?;
        Ok(response
            .devices
            .into_iter()
            .map(|device| PassthroughDeviceInfo {
                id: device.id,
                name: device.name,
                kind: device.kind,
                vendor: device.vendor,
                product: device.product,
                assigned_to: if device.assigned_to.is_empty() {
                    None
                } else {
                    Some(device.assigned_to)
                },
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
        let request = v1::AttachPassthroughDeviceRequest {
            provider_id: provider_id.to_owned(),
            device_id: device_id.to_owned(),
            kind: kind.to_owned(),
        };
        parity_call_mapped!(
            self,
            node,
            request,
            attach_passthrough_device,
            instance_error
        )
        .map(|_response| ())
    }

    async fn detach_passthrough_device(
        &self,
        node: NodeId,
        provider_id: &str,
        device_id: &str,
    ) -> Result<(), DomainError> {
        let request = v1::DetachPassthroughDeviceRequest {
            provider_id: provider_id.to_owned(),
            device_id: device_id.to_owned(),
        };
        parity_call_mapped!(
            self,
            node,
            request,
            detach_passthrough_device,
            instance_error
        )
        .map(|_response| ())
    }

    async fn restore_backup(
        &self,
        node: NodeId,
        provider_id: &str,
        archive: &str,
    ) -> Result<(), DomainError> {
        let request = v1::RestoreBackupRequest {
            provider_id: provider_id.to_owned(),
            archive: archive.to_owned(),
            truncate: false,
            backup_id: String::new(),
            store: None,
            url: String::new(),
        };
        parity_call!(self, node, request, restore_backup).map(|_response| ())
    }

    async fn configure_vpc_subnet(
        &self,
        node: NodeId,
        subnet_id: &str,
        cidr: &str,
        gateway: &str,
        dhcp: bool,
    ) -> Result<(), DomainError> {
        let request = v1::ConfigureVpcSubnetRequest {
            subnet_id: subnet_id.to_owned(),
            cidr: cidr.to_owned(),
            gateway: gateway.to_owned(),
            dhcp,
        };
        parity_call!(self, node, request, configure_vpc_subnet).map(|_response| ())
    }

    async fn configure_vpc_tunnel(
        &self,
        node: NodeId,
        peering_id: &str,
        local_vpc: &str,
        remote_vpc: &str,
        endpoint: &str,
    ) -> Result<(), DomainError> {
        let request = v1::ConfigureVpcTunnelRequest {
            peering_id: peering_id.to_owned(),
            local_vpc: local_vpc.to_owned(),
            remote_vpc: remote_vpc.to_owned(),
            endpoint: endpoint.to_owned(),
        };
        parity_call!(self, node, request, configure_vpc_tunnel).map(|_response| ())
    }

    async fn rebuild_dhcp(&self, node: NodeId, network: &str) -> Result<(), DomainError> {
        let request = v1::RebuildDhcpRequest {
            network: network.to_owned(),
        };
        parity_call!(self, node, request, rebuild_dhcp).map(|_response| ())
    }

    async fn exec(
        &self,
        node: NodeId,
        provider_id: &str,
        command: &[String],
    ) -> Result<domain_nodes::gateway::ExecOutput, DomainError> {
        let request = v1::ExecInstanceRequest {
            provider_id: provider_id.to_owned(),
            command: command.to_vec(),
        };
        let response = parity_call_mapped!(self, node, request, exec_instance, instance_error)?;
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
        let request = v1::ListFilesRequest {
            provider_id: provider_id.to_owned(),
            path: path.to_owned(),
        };
        let response = parity_call_mapped!(self, node, request, list_files, file_error)?;
        Ok(response
            .entries
            .into_iter()
            .map(|entry| file_entry_from_proto(Some(entry)))
            .collect())
    }

    async fn search_files(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
        pattern: &str,
    ) -> Result<Vec<FileEntry>, DomainError> {
        let request = v1::SearchFilesRequest {
            provider_id: provider_id.to_owned(),
            path: path.to_owned(),
            pattern: pattern.to_owned(),
        };
        let response = parity_call_mapped!(self, node, request, search_files, file_error)?;
        Ok(response
            .entries
            .into_iter()
            .map(|entry| file_entry_from_proto(Some(entry)))
            .collect())
    }

    async fn read_file(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
        max_bytes: u64,
    ) -> Result<FileContent, DomainError> {
        let request = v1::ReadFileRequest {
            provider_id: provider_id.to_owned(),
            path: path.to_owned(),
            max_bytes,
        };
        let response = parity_call_mapped!(self, node, request, read_file, file_error)?;
        Ok(FileContent {
            content: response.content,
            entry: file_entry_from_proto(response.entry),
        })
    }

    async fn write_file(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
        content: &[u8],
    ) -> Result<FileEntry, DomainError> {
        let request = v1::WriteFileRequest {
            provider_id: provider_id.to_owned(),
            path: path.to_owned(),
            content: content.to_vec(),
        };
        let response = parity_call_mapped!(self, node, request, write_file, file_error)?;
        Ok(file_entry_from_proto(response.entry))
    }

    async fn create_directory(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
    ) -> Result<FileEntry, DomainError> {
        let request = v1::CreateDirectoryRequest {
            provider_id: provider_id.to_owned(),
            path: path.to_owned(),
        };
        let response = parity_call_mapped!(self, node, request, create_directory, file_error)?;
        Ok(file_entry_from_proto(response.entry))
    }

    async fn rename_file(
        &self,
        node: NodeId,
        provider_id: &str,
        source: &str,
        destination: &str,
    ) -> Result<FileEntry, DomainError> {
        let request = v1::RenameFileRequest {
            provider_id: provider_id.to_owned(),
            source: source.to_owned(),
            destination: destination.to_owned(),
        };
        let response = parity_call_mapped!(self, node, request, rename_file, file_error)?;
        Ok(file_entry_from_proto(response.entry))
    }

    async fn copy_file(
        &self,
        node: NodeId,
        provider_id: &str,
        source: &str,
        destination: &str,
    ) -> Result<FileEntry, DomainError> {
        let request = v1::CopyFileRequest {
            provider_id: provider_id.to_owned(),
            source: source.to_owned(),
            destination: destination.to_owned(),
        };
        let response = parity_call_mapped!(self, node, request, copy_file, file_error)?;
        Ok(file_entry_from_proto(response.entry))
    }

    async fn delete_files(
        &self,
        node: NodeId,
        provider_id: &str,
        paths: &[String],
    ) -> Result<Vec<String>, DomainError> {
        let request = v1::DeleteFilesRequest {
            provider_id: provider_id.to_owned(),
            paths: paths.to_vec(),
        };
        let response = parity_call_mapped!(self, node, request, delete_files, file_error)?;
        Ok(response.deleted)
    }

    async fn chmod_file(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
        permissions: &str,
    ) -> Result<FileEntry, DomainError> {
        let request = v1::ChmodFileRequest {
            provider_id: provider_id.to_owned(),
            path: path.to_owned(),
            permissions: permissions.to_owned(),
        };
        let response = parity_call_mapped!(self, node, request, chmod_file, file_error)?;
        Ok(file_entry_from_proto(response.entry))
    }

    async fn compress_files(
        &self,
        node: NodeId,
        provider_id: &str,
        destination: &str,
        sources: &[String],
        format: &str,
    ) -> Result<FileEntry, DomainError> {
        let request = v1::CompressFilesRequest {
            provider_id: provider_id.to_owned(),
            destination: destination.to_owned(),
            sources: sources.to_vec(),
            format: format.to_owned(),
        };
        let response = parity_call_mapped!(self, node, request, compress_files, file_error)?;
        Ok(file_entry_from_proto(response.entry))
    }

    async fn decompress_file(
        &self,
        node: NodeId,
        provider_id: &str,
        source: &str,
        destination: &str,
    ) -> Result<Vec<FileEntry>, DomainError> {
        let request = v1::DecompressFileRequest {
            provider_id: provider_id.to_owned(),
            source: source.to_owned(),
            destination: destination.to_owned(),
        };
        let response = parity_call_mapped!(self, node, request, decompress_file, file_error)?;
        Ok(response
            .entries
            .into_iter()
            .map(|entry| file_entry_from_proto(Some(entry)))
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
        let request = v1::PullFileRequest {
            provider_id: provider_id.to_owned(),
            url: url.to_owned(),
            directory: directory.to_owned(),
            filename: filename.to_owned(),
            header: header.to_owned(),
        };
        let response = parity_call_mapped!(self, node, request, pull_file, file_error)?;
        Ok(file_entry_from_proto(response.entry))
    }

    async fn download_file(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
        token: &str,
    ) -> Result<Vec<u8>, DomainError> {
        let request = v1::DownloadFileRequest {
            provider_id: provider_id.to_owned(),
            path: path.to_owned(),
            token: token.to_owned(),
        };
        let response = parity_call_mapped!(self, node, request, download_file, file_error)?;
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
        let request = v1::UploadFileRequest {
            provider_id: provider_id.to_owned(),
            path: path.to_owned(),
            token: token.to_owned(),
            content: content.to_vec(),
            max_bytes,
        };
        let response = parity_call_mapped!(self, node, request, upload_file, file_error)?;
        Ok(file_entry_from_proto(response.entry))
    }

    async fn create_backup(
        &self,
        node: NodeId,
        provider_id: &str,
        spec: &CreateBackupSpec,
    ) -> Result<BackupArchive, DomainError> {
        let request = v1::CreateBackupRequest {
            provider_id: provider_id.to_owned(),
            backup_id: spec.backup_id.clone(),
            name: spec.name.clone(),
            ignored_files: spec.ignored_files.clone(),
            include_configuration: spec.include_configuration,
            configuration: spec.configuration.clone(),
            store: Some(store_to_proto(&spec.store)),
        };
        let mut stream = parity_stream_mapped!(self, node, request, create_backup, backup_error)?;
        while let Some(message) = stream
            .message()
            .await
            .map_err(|status| unavailable(node, &status))?
        {
            match message.event {
                Some(v1::backup_progress::Event::Completed(completed)) => {
                    return Ok(BackupArchive {
                        backup_id: completed.backup_id,
                        status: backup_status_from_proto(completed.status),
                        size_bytes: completed.size_bytes,
                        checksum: completed.checksum,
                        location: completed.location,
                        completed_at_unix_ms: completed.completed_at_unix_ms,
                    });
                }
                Some(v1::backup_progress::Event::Failed(failure)) => {
                    return Err(reported_failure(failure.error));
                }
                Some(v1::backup_progress::Event::Step(_)) | None => {}
            }
        }
        Err(DomainError::unavailable(
            "the backup stream ended without an outcome".to_owned(),
        ))
    }

    async fn delete_backup(
        &self,
        node: NodeId,
        provider_id: &str,
        backup_id: &str,
        store: &BackupStore,
    ) -> Result<(), DomainError> {
        let request = v1::DeleteBackupRequest {
            provider_id: provider_id.to_owned(),
            backup_id: backup_id.to_owned(),
            store: Some(store_to_proto(store)),
        };
        parity_call_mapped!(self, node, request, delete_backup, backup_error).map(|_response| ())
    }

    async fn restore_backup_from_store(
        &self,
        node: NodeId,
        provider_id: &str,
        backup_id: &str,
        store: &BackupStore,
        truncate: bool,
    ) -> Result<(), DomainError> {
        let request = v1::RestoreBackupRequest {
            provider_id: provider_id.to_owned(),
            archive: String::new(),
            truncate,
            backup_id: backup_id.to_owned(),
            store: Some(store_to_proto(store)),
            url: String::new(),
        };
        parity_call_mapped!(self, node, request, restore_backup, backup_error).map(|_response| ())
    }

    async fn restore_backup_from_key(
        &self,
        node: NodeId,
        provider_id: &str,
        store: &BackupStore,
        truncate: bool,
    ) -> Result<(), DomainError> {
        let request = v1::RestoreBackupRequest {
            provider_id: provider_id.to_owned(),
            archive: String::new(),
            truncate,
            backup_id: String::new(),
            store: Some(store_to_proto(store)),
            url: String::new(),
        };
        parity_call_mapped!(self, node, request, restore_backup, backup_error).map(|_response| ())
    }

    async fn restore_backup_from_url(
        &self,
        node: NodeId,
        provider_id: &str,
        url: &str,
        truncate: bool,
    ) -> Result<(), DomainError> {
        let request = v1::RestoreBackupRequest {
            provider_id: provider_id.to_owned(),
            archive: String::new(),
            truncate,
            backup_id: String::new(),
            store: None,
            url: url.to_owned(),
        };
        parity_call_mapped!(self, node, request, restore_backup, backup_error).map(|_response| ())
    }

    async fn download_backup(
        &self,
        node: NodeId,
        provider_id: &str,
        backup_id: &str,
        store: &BackupStore,
    ) -> Result<Vec<u8>, DomainError> {
        let request = v1::DownloadBackupRequest {
            provider_id: provider_id.to_owned(),
            backup_id: backup_id.to_owned(),
            store: Some(store_to_proto(store)),
        };
        let response = parity_call_mapped!(self, node, request, download_backup, backup_error)?;
        Ok(response.content)
    }
}

fn media_kind_from_name(kind: &str) -> Result<i32, DomainError> {
    match kind {
        "template" => Ok(v1::MediaKind::Template as i32),
        "iso" => Ok(v1::MediaKind::Iso as i32),
        other => Err(DomainError::validation(
            "kind",
            format!("unknown media kind `{other}`"),
        )),
    }
}

fn os_image_from_proto(image: v1::OsImage) -> OsImage {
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

/// Drain a progress stream, returning the failure text when the node reports one.
async fn drain_progress(
    node: NodeId,
    stream: &mut tonic::Streaming<v1::ProvisionProgress>,
) -> Result<(), DomainError> {
    while let Some(message) = stream
        .message()
        .await
        .map_err(|status| instance_error(node, &status))?
    {
        if let Some(v1::provision_progress::Event::Failure(failure)) = message.event {
            return Err(reported_failure(failure.error));
        }
    }
    Ok(())
}

/// Drain a transfer stream, returning the exported archive on completion.
async fn drain_transfer(
    node: NodeId,
    stream: &mut tonic::Streaming<v1::TransferProgress>,
) -> Result<Vec<u8>, DomainError> {
    while let Some(message) = stream
        .message()
        .await
        .map_err(|status| unavailable(node, &status))?
    {
        match message.event {
            Some(v1::transfer_progress::Event::Failed(failure)) => {
                return Err(reported_failure(failure.error));
            }
            Some(v1::transfer_progress::Event::Completed(completed)) => {
                return Ok(completed.archive);
            }
            Some(v1::transfer_progress::Event::Step(_)) | None => {}
        }
    }
    Err(DomainError::unavailable(
        "the transfer stream ended without a result".to_owned(),
    ))
}

/// The protocol form of a media image kind (`vm`, `container`, or empty).
fn instance_kind_from_name(kind: &str) -> v1::InstanceKind {
    match kind {
        "vm" => v1::InstanceKind::Vm,
        "container" => v1::InstanceKind::Container,
        _ => v1::InstanceKind::Unspecified,
    }
}

fn volume_from_proto(volume: Option<v1::VolumeInfo>) -> VolumeInfo {
    match volume {
        Some(volume) => VolumeInfo {
            name: volume.name,
            pool: volume.pool,
            size_gb: volume.size_gb,
            attached_to: if volume.attached_to.is_empty() {
                None
            } else {
                Some(volume.attached_to)
            },
        },
        None => VolumeInfo {
            name: String::new(),
            pool: String::new(),
            size_gb: 0,
            attached_to: None,
        },
    }
}

/// Map a file-operation status back into the panel's domain error.
fn file_error(node: NodeId, status: &tonic::Status) -> DomainError {
    match status.code() {
        tonic::Code::InvalidArgument => {
            DomainError::validation("path", status.message().to_owned())
        }
        tonic::Code::NotFound => DomainError::not_found("file"),
        tonic::Code::AlreadyExists | tonic::Code::FailedPrecondition => {
            DomainError::conflict(status.message().to_owned())
        }
        tonic::Code::ResourceExhausted => {
            DomainError::validation("content", status.message().to_owned())
        }
        tonic::Code::PermissionDenied => DomainError::Forbidden,
        tonic::Code::Unimplemented => DomainError::unsupported(status.message().to_owned()),
        _ => unavailable(node, status),
    }
}

/// Map a backup-operation status back into the panel's domain error.
fn backup_error(node: NodeId, status: &tonic::Status) -> DomainError {
    match status.code() {
        tonic::Code::InvalidArgument => {
            DomainError::validation("backup", status.message().to_owned())
        }
        tonic::Code::NotFound => DomainError::not_found("backup"),
        tonic::Code::FailedPrecondition => DomainError::conflict(status.message().to_owned()),
        tonic::Code::Unimplemented => DomainError::unsupported(status.message().to_owned()),
        _ => unavailable(node, status),
    }
}

fn file_kind_from_proto(kind: i32) -> String {
    match v1::FileKind::try_from(kind) {
        Ok(v1::FileKind::File) => "file".to_owned(),
        Ok(v1::FileKind::Directory) => "directory".to_owned(),
        Ok(v1::FileKind::Symlink) => "symlink".to_owned(),
        _ => "unknown".to_owned(),
    }
}

fn file_entry_from_proto(entry: Option<v1::FileEntry>) -> FileEntry {
    let entry = entry.unwrap_or_default();
    FileEntry {
        path: entry.path,
        name: entry.name,
        kind: file_kind_from_proto(entry.kind),
        size_bytes: entry.size_bytes,
        permissions: entry.permissions,
        modified_at_unix_ms: entry.modified_at_unix_ms,
        editable: entry.editable,
    }
}

fn backup_status_from_proto(status: i32) -> String {
    match v1::BackupStatus::try_from(status) {
        Ok(v1::BackupStatus::InProgress) => "in_progress".to_owned(),
        Ok(v1::BackupStatus::Successful) => "successful".to_owned(),
        Ok(v1::BackupStatus::Failed) => "failed".to_owned(),
        _ => "unknown".to_owned(),
    }
}

fn store_to_proto(store: &BackupStore) -> v1::BackupStore {
    v1::BackupStore {
        schema: store.schema.clone(),
        configuration: store
            .configuration
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
        location: store.location.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_statuses_map_to_distinct_domain_errors() {
        let node = NodeId::new();
        let errors: Vec<DomainError> = [
            tonic::Status::invalid_argument("bad path"),
            tonic::Status::not_found("missing"),
            tonic::Status::already_exists("taken"),
            tonic::Status::failed_precondition("not editable"),
            tonic::Status::resource_exhausted("too large"),
            tonic::Status::permission_denied("expired token"),
            tonic::Status::unimplemented("file write"),
        ]
        .iter()
        .map(|status| file_error(node, status))
        .collect();

        assert!(matches!(errors[0], DomainError::Validation { .. }));
        assert!(matches!(errors[1], DomainError::NotFound { .. }));
        assert!(matches!(errors[2], DomainError::Conflict(_)));
        assert!(matches!(errors[3], DomainError::Conflict(_)));
        assert!(matches!(errors[4], DomainError::Validation { .. }));
        assert!(matches!(errors[5], DomainError::Forbidden));
        assert!(matches!(errors[6], DomainError::Unsupported(_)));
    }

    #[test]
    fn backup_statuses_map_to_domain_errors() {
        let node = NodeId::new();

        assert!(matches!(
            backup_error(node, &tonic::Status::invalid_argument("blank")),
            DomainError::Validation { .. }
        ));
        assert!(matches!(
            backup_error(node, &tonic::Status::not_found("missing")),
            DomainError::NotFound { .. }
        ));
        assert!(matches!(
            backup_error(node, &tonic::Status::failed_precondition("busy")),
            DomainError::Conflict(_)
        ));
        assert!(matches!(
            backup_error(node, &tonic::Status::unimplemented("backups")),
            DomainError::Unsupported(_)
        ));
    }

    #[test]
    fn instance_statuses_map_to_domain_errors() {
        let node = NodeId::new();

        let missing = instance_error(node, &tonic::Status::not_found("instance not found"));
        assert!(matches!(missing, DomainError::NotFound { .. }), "{missing}");
        assert_eq!(missing.to_string(), "instance not found");

        let invalid = instance_error(node, &tonic::Status::invalid_argument("invalid kind: foo"));
        assert!(
            matches!(invalid, DomainError::Validation { .. }),
            "{invalid}"
        );

        let conflict = instance_error(node, &tonic::Status::failed_precondition("locked"));
        assert!(matches!(conflict, DomainError::Conflict(_)), "{conflict}");

        let forbidden = instance_error(node, &tonic::Status::permission_denied("forbidden"));
        assert!(matches!(forbidden, DomainError::Forbidden), "{forbidden}");

        let unsupported = instance_error(node, &tonic::Status::unimplemented("live migrate"));
        assert!(
            matches!(unsupported, DomainError::Unsupported(_)),
            "{unsupported}"
        );
        assert_eq!(
            unsupported.to_string(),
            "unsupported operation: live migrate"
        );

        let throttled = instance_error(node, &tonic::Status::resource_exhausted("slow down"));
        assert!(
            matches!(throttled, DomainError::TooManyRequests(_)),
            "{throttled}"
        );

        let unavailable = instance_error(node, &tonic::Status::unavailable("incus socket"));
        assert!(
            matches!(unavailable, DomainError::Unavailable(_)),
            "{unavailable}"
        );
        assert_eq!(unavailable.to_string(), "incus socket unavailable");

        let unknown = instance_error(node, &tonic::Status::unknown("boom"));
        assert!(matches!(unknown, DomainError::Unavailable(_)), "{unknown}");
    }

    #[test]
    fn os_images_map_from_proto() {
        let image = os_image_from_proto(v1::OsImage {
            alias: "debian/12".to_owned(),
            distribution: "debian".to_owned(),
            release: "bookworm".to_owned(),
            variant: "default".to_owned(),
            architecture: "amd64".to_owned(),
            vm: true,
            container: true,
        });

        assert_eq!(
            image,
            OsImage {
                alias: "debian/12".to_owned(),
                distribution: "debian".to_owned(),
                release: "bookworm".to_owned(),
                variant: "default".to_owned(),
                architecture: "amd64".to_owned(),
                vm: true,
                container: true,
            }
        );
    }

    #[test]
    fn a_reported_failure_keeps_the_nodes_message_without_the_node_id() {
        let error = reported_failure("the operation ended as Failure: boom".to_owned());

        assert_eq!(
            error.to_string(),
            "the operation ended as Failure: boom unavailable"
        );
    }
}
