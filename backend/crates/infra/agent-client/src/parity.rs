//! `NodeGatewayParity` for [`AgentPool`]: media, storage, lifecycle, network,
//! VNC and passthrough calls over the agent's gRPC protocol.

use async_trait::async_trait;
use domain_nodes::gateway::{
    BandwidthCounters, CloneSpec, DiskResizeOutcome, FirewallRuleSpec, MediaEntry, MigrateDiskSpec,
    MigrateSpec, NodeGatewayParity, OrphanedDiskInfo, PassthroughDeviceInfo, PoolInfo,
    RaidArrayInfo, SmartDiskInfo, VncSessionInfo, VolumeInfo,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use leaf_proto::agent::v1;
use leaf_proto::agent::v1::node_agent_client::NodeAgentClient;

use crate::{AgentPool, unavailable};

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

#[async_trait]
impl NodeGatewayParity for AgentPool {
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
    ) -> Result<(), DomainError> {
        let media_kind = media_kind_from_name(kind)?;
        let request = v1::DownloadMediaRequest {
            kind: media_kind,
            id: id.to_owned(),
            name: name.to_owned(),
            source: source.to_owned(),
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
        let response = parity_call!(self, node, request, resize_disk)?;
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
        let mut stream = parity_stream!(self, node, request, rebuild)?;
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
        let mut stream = parity_stream!(self, node, request, clone)?;
        let mut id = None;
        while let Some(message) = stream
            .message()
            .await
            .map_err(|status| unavailable(node, &status))?
        {
            match message.event {
                Some(v1::provision_progress::Event::Success(success)) => {
                    id = Some(success.provider_id);
                }
                Some(v1::provision_progress::Event::Failure(failure)) => {
                    return Err(DomainError::unavailable(format!(
                        "node {node}: {}",
                        failure.error
                    )));
                }
                Some(v1::provision_progress::Event::Step(_)) | None => {}
            }
        }
        id.ok_or_else(|| {
            DomainError::unavailable(format!(
                "node {node}: the clone stream ended without success"
            ))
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
        parity_call!(self, node, request, rescue).map(|_response| ())
    }

    async fn disable_rescue(&self, node: NodeId, provider_id: &str) -> Result<(), DomainError> {
        let request = v1::DisableRescueRequest {
            provider_id: provider_id.to_owned(),
        };
        parity_call!(self, node, request, disable_rescue).map(|_response| ())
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
        let mut stream = parity_stream!(self, node, request, resize)?;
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
        let mut stream = parity_stream!(self, node, request, migrate)?;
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
        parity_call!(self, node, request, migrate_disk).map(|_response| ())
    }

    async fn cancel_transfer(&self, node: NodeId, provider_id: &str) -> Result<(), DomainError> {
        let request = v1::CancelTransferRequest {
            provider_id: provider_id.to_owned(),
        };
        parity_call!(self, node, request, cancel_transfer).map(|_response| ())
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
        parity_call!(self, node, request, set_hostname).map(|_response| ())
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
        parity_call!(self, node, request, set_root_password).map(|_response| ())
    }

    async fn apply_firewall(
        &self,
        node: NodeId,
        provider_id: &str,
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
        let request = v1::ApplyFirewallRequest {
            provider_id: provider_id.to_owned(),
            rules,
        };
        parity_call!(self, node, request, apply_firewall).map(|_response| ())
    }

    async fn remove_firewall(&self, node: NodeId, provider_id: &str) -> Result<(), DomainError> {
        let request = v1::RemoveFirewallRequest {
            provider_id: provider_id.to_owned(),
        };
        parity_call!(self, node, request, remove_firewall).map(|_response| ())
    }

    async fn bandwidth_usage(
        &self,
        node: NodeId,
        provider_id: &str,
    ) -> Result<BandwidthCounters, DomainError> {
        let request = v1::GetBandwidthUsageRequest {
            provider_id: provider_id.to_owned(),
        };
        let response = parity_call!(self, node, request, get_bandwidth_usage)?;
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
        parity_call!(self, node, request, apply_speed_caps).map(|_response| ())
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
        let response = parity_call!(self, node, request, open_vnc)?;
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
        parity_call!(self, node, request, set_vnc_password).map(|_response| ())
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
        parity_call!(self, node, request, attach_passthrough_device).map(|_response| ())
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
        parity_call!(self, node, request, detach_passthrough_device).map(|_response| ())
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
        let response = parity_call!(self, node, request, exec_instance)?;
        Ok(domain_nodes::gateway::ExecOutput {
            exit_code: response.exit_code,
            stdout: response.stdout,
            stderr: response.stderr,
        })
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

/// Drain a progress stream, returning the failure text when the node reports one.
async fn drain_progress(
    node: NodeId,
    stream: &mut tonic::Streaming<v1::ProvisionProgress>,
) -> Result<(), DomainError> {
    while let Some(message) = stream
        .message()
        .await
        .map_err(|status| unavailable(node, &status))?
    {
        if let Some(v1::provision_progress::Event::Failure(failure)) = message.event {
            return Err(DomainError::unavailable(format!(
                "node {node}: {}",
                failure.error
            )));
        }
    }
    Ok(())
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
