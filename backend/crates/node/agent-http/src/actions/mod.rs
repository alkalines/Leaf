//! The action dispatch table: every action name maps to the registry,
//! provider, firewall, or agent-local call it serves.

mod files;
mod firewall;
mod instance;
mod media;
mod storage;

use std::future::Future;
use std::sync::Arc;

use agent_api::{
    ActionError, ActionRequest, ActionResponse, ActivityRecord, AddressList, DrainActivityResponse,
    ErrorCode, NodeDiagnostics, NodeInfo, NodeStats, NodeSystemInfo, OperationHandle,
    StoragePoolUsage,
};
use agent_core::backups::BackupProgressSink;
use agent_core::provider::ProgressSink;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::convert::kind_to_api;
use crate::error::action_error;
use crate::server::ActionServer;

impl ActionServer {
    /// Dispatch one parsed action request.
    #[expect(
        clippy::too_many_lines,
        reason = "the action dispatch table maps every action in one place"
    )]
    pub async fn dispatch(self: &Arc<Self>, request: &ActionRequest) -> ActionResponse {
        let action = request.action();
        let data = request.data().clone();
        let result = match action {
            "node.info" => self.node_info(),
            "node.status" => self.node_status().await,
            "node.configure" => self.node_configure(data).await,
            "node.operation" => self.node_operation(data),
            "node.diagnostics" => self.node_diagnostics(),
            "node.stats" => self.node_stats(),
            "node.system_info" => self.node_system_info(),
            "node.addresses" => self.node_addresses(),
            "node.drain_activity" => self.node_drain_activity(),
            "instance.create" => self.instance_create(data, None),
            "instance.delete" => self.instance_delete(data).await,
            "instance.power" => self.instance_power(data).await,
            "instance.state" => self.instance_state(data).await,
            "instance.stats" => self.instance_stats(data).await,
            "instance.console_ticket" => self.instance_console_ticket(data),
            "instance.file_ticket" => self.instance_file_ticket(data),
            "instance.rebuild" => self.instance_rebuild(data).await,
            "instance.clone" => self.instance_clone(data).await,
            "instance.rescue" => self.instance_rescue(data).await,
            "instance.disable_rescue" => self.instance_disable_rescue(data).await,
            "instance.resize" => self.instance_resize(data).await,
            "instance.migrate" => self.instance_migrate(data).await,
            "instance.migrate_disk" => self.instance_migrate_disk(data).await,
            "instance.cancel_transfer" => self.instance_cancel_transfer(data).await,
            "instance.update_config" => self.instance_update_config(data).await,
            "instance.run_install_script" => self.instance_run_install_script(data).await,
            "instance.set_suspended" => self.instance_set_suspended(data).await,
            "instance.install_logs" => self.instance_install_logs(data).await,
            "instance.exec" => self.instance_exec(data).await,
            "instance.restore_backup" => self.instance_restore_backup(data).await,
            "instance.export" => self.instance_export(data).await,
            "instance.import" => self.instance_import(data).await,
            "instance.open_vnc" => self.instance_open_vnc(data).await,
            "instance.set_vnc_password" => self.instance_set_vnc_password(data).await,
            "instance.list_vnc_keymaps" => self.instance_list_vnc_keymaps(),
            "instance.list_passthrough_devices" => self.instance_list_passthrough_devices().await,
            "instance.attach_passthrough_device" => self.instance_attach_passthrough(data).await,
            "instance.detach_passthrough_device" => self.instance_detach_passthrough(data).await,
            "instance.set_hostname" => self.instance_set_hostname(data).await,
            "instance.set_root_password" => self.instance_set_root_password(data).await,
            "instance.place_data" => self.instance_place_data(data),
            "instance.list_files" => self.instance_list_files(data).await,
            "instance.search_files" => self.instance_search_files(data).await,
            "instance.read_file" => self.instance_read_file(data).await,
            "instance.write_file" => self.instance_write_file(data).await,
            "instance.create_directory" => self.instance_create_directory(data).await,
            "instance.rename_file" => self.instance_rename_file(data).await,
            "instance.copy_file" => self.instance_copy_file(data).await,
            "instance.delete_files" => self.instance_delete_files(data).await,
            "instance.chmod_file" => self.instance_chmod_file(data).await,
            "instance.compress_files" => self.instance_compress_files(data).await,
            "instance.decompress_file" => self.instance_decompress_file(data).await,
            "instance.pull_file" => self.instance_pull_file(data).await,
            "instance.download_file" => self.instance_download_file(data).await,
            "instance.upload_file" => self.instance_upload_file(data).await,
            "instance.create_backup" => self.instance_create_backup(data).await,
            "instance.delete_backup" => self.instance_delete_backup(data).await,
            "instance.download_backup" => self.instance_download_backup(data).await,
            "wings.create_server" => self.wings_create_server(data),
            "wings.delete_server" => self.wings_delete_server(data).await,
            "wings.power_server" => self.wings_power_server(data).await,
            "wings.server_state" => self.wings_server_state(data).await,
            "wings.recreate_needed" => self.wings_recreate_needed(data).await,
            "wings.recreate_server" => self.wings_recreate_server(data).await,
            "incus.create_instance" => self.incus_create_instance(data),
            "incus.delete_instance" => self.incus_delete_instance(data).await,
            "incus.power_instance" => self.incus_power_instance(data).await,
            "incus.instance_state" => self.incus_instance_state(data).await,
            "incus.pool_list" => self.incus_pool_list().await,
            "incus.pool_create" => self.incus_pool_create(data).await,
            "incus.pool_update" => self.incus_pool_update(data).await,
            "incus.pool_delete" => self.incus_pool_delete(data).await,
            "incus.pool_config" => self.incus_pool_config(data).await,
            "storage.list_pools" => self.storage_list_pools().await,
            "storage.create_volume" => self.storage_create_volume(data).await,
            "storage.delete_volume" => self.storage_delete_volume(data).await,
            "storage.resize_volume" => self.storage_resize_volume(data).await,
            "storage.resize_disk" => self.storage_resize_disk(data).await,
            "storage.list_orphaned_disks" => self.storage_list_orphaned_disks().await,
            "storage.remove_orphaned_disk" => self.storage_remove_orphaned_disk(data).await,
            "storage.list_smart" => self.storage_list_smart().await,
            "storage.list_raid" => self.storage_list_raid().await,
            "firewall.apply" => self.firewall_apply(data).await,
            "firewall.remove" => self.firewall_remove(data).await,
            "firewall.get" => self.firewall_get(data).await,
            "firewall.add_mapping" => self.firewall_add_mapping(data).await,
            "firewall.remove_mapping" => self.firewall_remove_mapping(data).await,
            "firewall.configure_vpc_subnet" => self.firewall_configure_vpc_subnet(data).await,
            "firewall.configure_vpc_tunnel" => self.firewall_configure_vpc_tunnel(data).await,
            "firewall.rebuild_dhcp" => self.firewall_rebuild_dhcp(data).await,
            "firewall.bandwidth_usage" => self.firewall_bandwidth_usage(data).await,
            "firewall.apply_speed_caps" => self.firewall_apply_speed_caps(data).await,
            "media.list" => self.media_list(data).await,
            "media.list_os_images" => self.media_list_os_images().await,
            "media.download" => self.media_download(data),
            "media.delete" => self.media_delete(data).await,
            "media.create_template" => self.media_create_template(data).await,
            "media.attach_iso" => self.media_attach_iso(data).await,
            "media.detach_iso" => self.media_detach_iso(data).await,
            _ => return ActionResponse::unknown_action(action),
        };
        result.unwrap_or_else(ActionResponse::error)
    }

    pub(crate) fn node_info(&self) -> Result<ActionResponse, ActionError> {
        let info = NodeInfo {
            node_id: self.identity.node_id.clone(),
            kinds: self.registry.kinds().into_iter().map(kind_to_api).collect(),
            software_versions: self.identity.software_versions.clone(),
            capabilities: self
                .registry
                .capabilities()
                .into_iter()
                .map(str::to_owned)
                .collect(),
        };
        ok(&info)
    }

    pub(crate) async fn node_status(&self) -> Result<ActionResponse, ActionError> {
        let snapshot = self.build_status_snapshot().await;
        ok(&snapshot)
    }

    pub(crate) async fn node_configure(&self, data: Value) -> Result<ActionResponse, ActionError> {
        let config: agent_api::NodeConfig = parse(data)?;
        self.configure_node(config).await
    }

    pub(crate) fn node_operation(&self, data: Value) -> Result<ActionResponse, ActionError> {
        let request: OperationRequest = parse(data)?;
        let operation = self
            .operations
            .get(&request.operation_id)
            .map_err(|error| action_error(&error))?;
        ok(&operation)
    }

    pub(crate) fn node_diagnostics(&self) -> Result<ActionResponse, ActionError> {
        let diagnostics = self.system.diagnostics().redacted();
        ok(&NodeDiagnostics {
            log_lines: diagnostics.log_lines,
            endpoints: diagnostics.endpoints,
        })
    }

    pub(crate) fn node_stats(&self) -> Result<ActionResponse, ActionError> {
        let stats = self.node_stats.read();
        ok(&NodeStats {
            cpu_percent: stats.cpu_percent,
            memory_used_mb: stats.memory_used_mb,
            memory_total_mb: stats.memory_total_mb,
            disk_used_gb: stats.disk_used_gb,
            disk_total_gb: stats.disk_total_gb,
            observed_at_unix_ms: self.now_ms(),
            rx_bytes: stats.rx_bytes,
            tx_bytes: stats.tx_bytes,
            storage_pools: stats
                .storage_pools
                .into_iter()
                .map(|pool| StoragePoolUsage {
                    name: pool.name,
                    total_bytes: pool.total_bytes,
                    used_bytes: pool.used_bytes,
                })
                .collect(),
        })
    }

    pub(crate) fn node_system_info(&self) -> Result<ActionResponse, ActionError> {
        let info = self.system.system_info();
        ok(&NodeSystemInfo {
            hostname: info.hostname,
            os: info.os,
            kernel: info.kernel,
            architecture: info.architecture,
            cpu_model: info.cpu_model,
            cpu_cores: info.cpu_cores,
            memory_total_mb: info.memory_total_mb,
            disk_total_gb: info.disk_total_gb,
        })
    }

    pub(crate) fn node_addresses(&self) -> Result<ActionResponse, ActionError> {
        ok(&AddressList {
            ip_addresses: self.system.addresses(),
        })
    }

    pub(crate) fn node_drain_activity(&self) -> Result<ActionResponse, ActionError> {
        let records = self
            .registry
            .drain_activity()
            .into_iter()
            .map(|record| ActivityRecord {
                user: record.user,
                server: record.server,
                event: record.event,
                metadata_json: record.metadata_json,
                ip: record.ip,
                timestamp: record.timestamp,
            })
            .collect();
        ok(&DrainActivityResponse { records })
    }

    pub(crate) fn wings_create_server(
        self: &Arc<Self>,
        data: Value,
    ) -> Result<ActionResponse, ActionError> {
        self.instance_create(data, Some(agent_core::InstanceKind::Game))
    }

    pub(crate) async fn wings_delete_server(
        self: &Arc<Self>,
        data: Value,
    ) -> Result<ActionResponse, ActionError> {
        self.instance_delete(data).await
    }

    pub(crate) async fn wings_power_server(
        self: &Arc<Self>,
        data: Value,
    ) -> Result<ActionResponse, ActionError> {
        self.instance_power(data).await
    }

    pub(crate) async fn wings_server_state(
        self: &Arc<Self>,
        data: Value,
    ) -> Result<ActionResponse, ActionError> {
        self.instance_state(data).await
    }

    pub(crate) async fn wings_recreate_needed(
        &self,
        data: Value,
    ) -> Result<ActionResponse, ActionError> {
        let request: ProviderRequest = parse(data)?;
        let game_ports = self
            .game_ports
            .as_ref()
            .ok_or_else(|| ActionError::new(ErrorCode::Unsupported, "game port ownership"))?;
        let needs_recreate = game_ports
            .needs_recreate(&request.provider_id)
            .await
            .map_err(|error| action_error(&error))?;
        ok(&json!({
            "provider_id": request.provider_id,
            "needs_recreate": needs_recreate,
        }))
    }

    pub(crate) async fn wings_recreate_server(
        &self,
        data: Value,
    ) -> Result<ActionResponse, ActionError> {
        let request: ProviderRequest = parse(data)?;
        let game_ports = self
            .game_ports
            .as_ref()
            .ok_or_else(|| ActionError::new(ErrorCode::Unsupported, "game port ownership"))?;
        game_ports
            .recreate(&request.provider_id)
            .await
            .map_err(|error| action_error(&error))?;
        let needs_recreate = game_ports
            .needs_recreate(&request.provider_id)
            .await
            .map_err(|error| action_error(&error))?;
        ok(&json!({
            "provider_id": request.provider_id,
            "needs_recreate": needs_recreate,
        }))
    }

    pub(crate) fn now_ms(&self) -> i64 {
        self.clock.now().as_millisecond()
    }

    /// Start a long-running action and answer its handle immediately.
    pub(crate) fn start_operation<F, Fut>(
        self: &Arc<Self>,
        action: &str,
        run: F,
    ) -> Result<ActionResponse, ActionError>
    where
        F: FnOnce(Box<dyn ProgressSink>) -> Fut + Send + 'static,
        Fut: Future<Output = Result<Value, ActionError>> + Send + 'static,
    {
        let id = self.operations.start(action);
        let registry = Arc::clone(&self.operations);
        let sink = Box::new(crate::operations::OperationSink::new(
            Arc::clone(&registry),
            id.clone(),
        ));
        let operation_id = id.clone();
        tokio::spawn(async move {
            match run(sink).await {
                Ok(data) => registry.succeed(&operation_id, data),
                Err(error) => registry.fail(&operation_id, error),
            }
        });
        ok(&OperationHandle::new(id))
    }

    /// Start a long-running backup action and answer its handle immediately.
    pub(crate) fn start_backup_operation<F, Fut>(
        self: &Arc<Self>,
        action: &str,
        run: F,
    ) -> Result<ActionResponse, ActionError>
    where
        F: FnOnce(Box<dyn BackupProgressSink>) -> Fut + Send + 'static,
        Fut: Future<Output = Result<Value, ActionError>> + Send + 'static,
    {
        let id = self.operations.start(action);
        let registry = Arc::clone(&self.operations);
        let sink = Box::new(crate::operations::BackupOperationSink::new(
            Arc::clone(&registry),
            id.clone(),
        ));
        let operation_id = id.clone();
        tokio::spawn(async move {
            match run(sink).await {
                Ok(data) => registry.succeed(&operation_id, data),
                Err(error) => registry.fail(&operation_id, error),
            }
        });
        ok(&OperationHandle::new(id))
    }
}

/// The request shape `node.operation` accepts.
#[derive(serde::Deserialize)]
struct OperationRequest {
    operation_id: String,
}

/// A request that names one provider instance.
#[derive(serde::Deserialize)]
pub(crate) struct ProviderRequest {
    pub(crate) provider_id: String,
}

pub(crate) fn parse<T: DeserializeOwned>(data: Value) -> Result<T, ActionError> {
    serde_json::from_value(data)
        .map_err(|error| ActionError::new(ErrorCode::Validation, error.to_string()))
}

pub(crate) fn ok<T: Serialize>(value: &T) -> Result<ActionResponse, ActionError> {
    let value = serde_json::to_value(value)
        .map_err(|error| ActionError::new(ErrorCode::Internal, error.to_string()))?;
    Ok(ActionResponse::success(value))
}

pub(crate) fn empty() -> ActionResponse {
    ActionResponse::empty()
}

pub(crate) fn respond_empty(
    result: Result<(), leaf_kernel::error::DomainError>,
) -> Result<ActionResponse, ActionError> {
    match result {
        Ok(()) => Ok(empty()),
        Err(error) => Err(action_error(&error)),
    }
}
