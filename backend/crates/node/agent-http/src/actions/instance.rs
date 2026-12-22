//! `instance.*` and `wings.*` handlers over the provider registry.

use std::sync::Arc;

use agent_api as api;
use agent_core::lifecycle::LifecycleProvider;
use agent_core::passthrough::PassthroughKind;
use agent_core::provider::ExternalId;
use agent_core::transfer::{ExportRequest, ImportRequest};
use base64::Engine as _;
use leaf_kernel::error::DomainError;
use serde_json::{Value, json};

use super::{ProviderRequest, empty, ok, parse, respond_empty};
use crate::convert::{
    instance_config_from_api, power_from_api, spec_from_api, state_to_api, stats_to_api,
};
use crate::error::action_error;
use crate::server::ActionServer;

impl ActionServer {
    pub(crate) fn instance_create(
        self: &Arc<Self>,
        data: Value,
        forced_kind: Option<agent_core::InstanceKind>,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::CreateInstanceRequest = parse(data)?;
        let spec = spec_from_api(&request.spec).map_err(|error| action_error(&error))?;
        if let Some(kind) = forced_kind
            && spec.kind() != kind
        {
            return Err(api::ActionError::new(
                api::ErrorCode::Validation,
                format!("this action creates {kind} instances, not {}", spec.kind()),
            ));
        }
        let provider = self
            .registry
            .for_kind(spec.kind())
            .map_err(|error| action_error(&error))?;
        let placement = spec.extras().get("location").cloned();
        if spec.kind() == agent_core::InstanceKind::Game
            && let Some(location) = placement
        {
            let provider_id = spec
                .extras()
                .get("uuid")
                .cloned()
                .unwrap_or_else(|| request.server_id.clone());
            self.place_game_data(&provider_id, &location)?;
        }
        let action = if forced_kind == Some(agent_core::InstanceKind::Game) {
            "wings.create_server"
        } else {
            "instance.create"
        };
        self.start_operation(action, move |sink| async move {
            let id = provider
                .create(spec, sink)
                .await
                .map_err(|error| action_error(&error))?;
            Ok(json!({ "provider_id": id.as_str() }))
        })
    }

    pub(crate) async fn instance_delete(
        self: &Arc<Self>,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::DeleteInstanceRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = match request.kind {
            Some(kind) => {
                let kind = crate::convert::kind_from_api(kind);
                if self.registry.kinds().contains(&kind) {
                    match self.registry.for_kind(kind) {
                        Ok(provider) => Some(provider),
                        Err(DomainError::NotFound { .. }) => None,
                        Err(error) => return Err(action_error(&error)),
                    }
                } else {
                    None
                }
            }
            None => match self.registry.for_instance(&id).await {
                Ok(provider) => Some(provider),
                Err(DomainError::NotFound { .. }) => None,
                Err(error) => return Err(action_error(&error)),
            },
        };
        if let Some(provider) = provider {
            match provider.delete(&id).await {
                Ok(()) | Err(DomainError::NotFound { .. }) => {}
                Err(error) => return Err(action_error(&error)),
            }
        }
        if let Some(firewall) = &self.firewall {
            let _ = firewall.remove_instance(&request.provider_id).await;
        }
        Ok(empty())
    }

    pub(crate) async fn instance_power(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::PowerInstanceRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        respond_empty(provider.power(&id, power_from_api(request.action)).await)
    }

    pub(crate) async fn instance_state(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::GetInstanceStateRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        let state = provider
            .status(&id)
            .await
            .map_err(|error| action_error(&error))?;
        ok(&api::InstanceStateResponse {
            provider_id: request.provider_id,
            state: state_to_api(state),
            error_reason: None,
        })
    }

    pub(crate) async fn instance_stats(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: ProviderRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        let stats = provider
            .stats(&id)
            .await
            .map_err(|error| action_error(&error))?;
        ok(&stats_to_api(stats))
    }

    pub(crate) fn instance_console_ticket(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::ConsoleTicketRequest = parse(data)?;
        let tickets = self.tickets.as_ref().ok_or_else(|| {
            api::ActionError::new(api::ErrorCode::Unsupported, "data port tickets")
        })?;
        let endpoint = self.data_endpoint()?;
        let action = if request.vnc {
            agent_core::TicketAction::Vnc
        } else {
            agent_core::TicketAction::Console
        };
        let minted = tickets
            .mint(&request.provider_id, action, None)
            .map_err(|error| action_error(&DomainError::from(error)))?;
        let base = endpoint
            .console_url
            .as_deref()
            .unwrap_or(&endpoint.public_base_url);
        let base = websocket_base(base);
        let path = if request.vnc { "vnc" } else { "console" };
        let url = format!(
            "{}/v1/{path}/{}?ticket={}",
            base.trim_end_matches('/'),
            encode(&request.provider_id),
            encode(&minted.ticket)
        );
        ok(&api::DataPortTicket {
            url,
            ticket: minted.ticket,
            expires_at_unix_ms: minted.expires_at_unix_ms,
        })
    }

    pub(crate) fn instance_file_ticket(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::FileTicketRequest = parse(data)?;
        let tickets = self.tickets.as_ref().ok_or_else(|| {
            api::ActionError::new(api::ErrorCode::Unsupported, "data port tickets")
        })?;
        let endpoint = self.data_endpoint()?;
        let (action, direction) = match request.action {
            api::FileTicketAction::Download => (agent_core::TicketAction::Download, "download"),
            api::FileTicketAction::Upload => (agent_core::TicketAction::Upload, "upload"),
        };
        let minted = tickets
            .mint(&request.provider_id, action, Some(&request.path))
            .map_err(|error| action_error(&DomainError::from(error)))?;
        let base = endpoint
            .files_url
            .as_deref()
            .unwrap_or(&endpoint.public_base_url);
        let url = format!(
            "{}/v1/files/{}/{direction}?path={}&ticket={}",
            base.trim_end_matches('/'),
            encode(&request.provider_id),
            encode(&request.path),
            encode(&minted.ticket)
        );
        ok(&api::DataPortTicket {
            url,
            ticket: minted.ticket,
            expires_at_unix_ms: minted.expires_at_unix_ms,
        })
    }

    fn data_endpoint(&self) -> Result<api::DataEndpoint, api::ActionError> {
        self.node_config
            .read()
            .ok()
            .and_then(|config| config.as_ref().map(|config| config.data_endpoint.clone()))
            .ok_or_else(|| {
                api::ActionError::new(api::ErrorCode::Unavailable, "no data endpoint configured")
            })
    }

    pub(crate) async fn instance_rebuild(
        self: &Arc<Self>,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::RebuildRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .lifecycle_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        let rebuild = agent_core::lifecycle::RebuildRequest {
            template: request.template,
            root_password: request.root_password,
            hostname: request.hostname.filter(|hostname| !hostname.is_empty()),
        };
        self.start_operation("instance.rebuild", move |sink| async move {
            provider
                .rebuild(&id, rebuild, sink)
                .await
                .map_err(|error| action_error(&error))?;
            Ok(json!({}))
        })
    }

    pub(crate) async fn instance_clone(
        self: &Arc<Self>,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::CloneRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .lifecycle_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        let clone = agent_core::lifecycle::CloneRequest {
            name: request.name,
            snapshot: request.snapshot,
            include_disks: request.include_disks,
            target_node: request.target_node.filter(|node| !node.is_empty()),
        };
        self.start_operation("instance.clone", move |sink| async move {
            let new_id = LifecycleProvider::clone(provider.as_ref(), &id, clone, sink)
                .await
                .map_err(|error| action_error(&error))?;
            Ok(json!({ "provider_id": new_id.as_str() }))
        })
    }

    pub(crate) async fn instance_rescue(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::RescueRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .lifecycle_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        respond_empty(provider.rescue(&id, &request.password).await)
    }

    pub(crate) async fn instance_disable_rescue(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::DisableRescueRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .lifecycle_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        respond_empty(provider.disable_rescue(&id).await)
    }

    pub(crate) async fn instance_resize(
        self: &Arc<Self>,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::ResizeRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .lifecycle_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        let resize = agent_core::lifecycle::ResizeRequest {
            cores: request.cores,
            memory_mb: request.memory_mb,
            disk_gb: request.disk_gb,
            live: request.live,
        };
        self.start_operation("instance.resize", move |sink| async move {
            provider
                .resize(&id, resize, sink)
                .await
                .map_err(|error| action_error(&error))?;
            Ok(json!({}))
        })
    }

    pub(crate) async fn instance_migrate(
        self: &Arc<Self>,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::MigrateRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .lifecycle_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        let migrate = agent_core::lifecycle::MigrateRequest {
            target_node: request.target_node,
            live: request.live,
            disk_only: request.disk_only,
            pool: request.pool.filter(|pool| !pool.is_empty()),
            format: request.format.filter(|format| !format.is_empty()),
        };
        self.start_operation("instance.migrate", move |sink| async move {
            provider
                .migrate(&id, migrate, sink)
                .await
                .map_err(|error| action_error(&error))?;
            Ok(json!({}))
        })
    }

    pub(crate) async fn instance_migrate_disk(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::MigrateDiskRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .lifecycle_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        respond_empty(
            provider
                .migrate_disk(
                    &id,
                    agent_core::lifecycle::MigrateDiskRequest {
                        from_pool: request.from_pool,
                        to_pool: request.to_pool,
                        format: request.format.filter(|format| !format.is_empty()),
                    },
                )
                .await,
        )
    }

    pub(crate) async fn instance_cancel_transfer(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::CancelTransferRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .lifecycle_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        respond_empty(provider.cancel_transfer(&id).await)
    }

    pub(crate) async fn instance_update_config(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::UpdateInstanceConfigRequest = parse(data)?;
        let config =
            instance_config_from_api(&request.config).map_err(|error| action_error(&error))?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .lifecycle_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        respond_empty(provider.update_config(&id, config).await)
    }

    pub(crate) async fn instance_run_install_script(
        self: &Arc<Self>,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::RunInstallScriptRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .lifecycle_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        self.start_operation("instance.run_install_script", move |sink| async move {
            provider
                .run_install_script(&id, sink)
                .await
                .map_err(|error| action_error(&error))?;
            Ok(json!({}))
        })
    }

    pub(crate) async fn instance_set_suspended(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::SetInstanceSuspendedRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .lifecycle_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        respond_empty(provider.set_suspended(&id, request.suspended).await)
    }

    pub(crate) async fn instance_install_logs(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::GetInstallLogsRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .lifecycle_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        let logs = provider
            .install_logs(&id)
            .await
            .map_err(|error| action_error(&error))?;
        ok(&api::GetInstallLogsResponse { logs })
    }

    pub(crate) async fn instance_exec(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::ExecInstanceRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .exec_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        let output = provider
            .exec(&id, &request.command)
            .await
            .map_err(|error| action_error(&error))?;
        ok(&api::ExecInstanceResponse {
            exit_code: output.exit_code,
            stdout: output.stdout,
            stderr: output.stderr,
        })
    }

    pub(crate) async fn instance_restore_backup(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::RestoreBackupRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        if !request.url.as_deref().unwrap_or_default().trim().is_empty() {
            if request.store.is_some()
                || !request.archive.trim().is_empty()
                || !request.backup_id.trim().is_empty()
            {
                return Err(api::ActionError::new(
                    api::ErrorCode::Validation,
                    "a restore names one source",
                ));
            }
            let url = request.url.unwrap_or_default();
            let provider = self
                .registry
                .backups_for_instance(&id)
                .await
                .map_err(|error| action_error(&error))?;
            respond_empty(
                provider
                    .restore_backup_from_url(&id, &url, request.truncate)
                    .await,
            )
        } else if let Some(store) = &request.store {
            let store = crate::convert::backup_store_from_api(store)
                .map_err(|error| action_error(&error))?;
            store
                .require_location()
                .map_err(|error| action_error(&error))?;
            let provider = self
                .registry
                .backups_for_instance(&id)
                .await
                .map_err(|error| action_error(&error))?;
            respond_empty(
                provider
                    .restore_backup(
                        &id,
                        agent_core::backups::RestoreBackupRequest {
                            backup_id: request.backup_id,
                            store,
                            truncate: request.truncate,
                        },
                    )
                    .await,
            )
        } else {
            if request.archive.trim().is_empty() {
                return Err(api::ActionError::new(
                    api::ErrorCode::Validation,
                    "a restore needs an archive, a backup store, or a URL",
                ));
            }
            let provider = self
                .registry
                .lifecycle_for_instance(&id)
                .await
                .map_err(|error| action_error(&error))?;
            respond_empty(provider.restore_backup(&id, &request.archive).await)
        }
    }

    pub(crate) async fn instance_export(
        self: &Arc<Self>,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::ExportInstanceRequest = parse(data)?;
        let verifier = self.transfers.as_ref().ok_or_else(|| {
            api::ActionError::new(
                api::ErrorCode::Forbidden,
                "the agent has no transfer signing key",
            )
        })?;
        verifier
            .verify_instance_transfer(
                &request.provider_id,
                &request.source_node,
                &request.target_node,
                &request.allocations,
                &request.credential,
            )
            .map_err(|error| crate::error::file_error(&error))?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .transfer_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        let export = ExportRequest {
            target_node: request.target_node,
            allocations: request.allocations,
        };
        self.start_operation("instance.export", move |sink| async move {
            let archive = provider
                .export_instance(&id, export, sink)
                .await
                .map_err(|error| action_error(&error))?;
            Ok(json!({
                "archive": base64::engine::general_purpose::STANDARD.encode(archive),
            }))
        })
    }

    pub(crate) async fn instance_import(
        self: &Arc<Self>,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::ImportInstanceRequest = parse(data)?;
        let verifier = self.transfers.as_ref().ok_or_else(|| {
            api::ActionError::new(
                api::ErrorCode::Forbidden,
                "the agent has no transfer signing key",
            )
        })?;
        verifier
            .verify_instance_transfer(
                &request.provider_id,
                &request.source_node,
                &request.target_node,
                &request.allocations,
                &request.credential,
            )
            .map_err(|error| crate::error::file_error(&error))?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .transfer_for_import(&id)
            .await
            .map_err(|error| action_error(&error))?;
        let import = ImportRequest {
            source_node: request.source_node,
            target_node: request.target_node,
            allocations: request.allocations,
        };
        let archive = request.archive;
        self.start_operation("instance.import", move |sink| async move {
            provider
                .import_instance(&id, import, &archive, sink)
                .await
                .map_err(|error| action_error(&error))?;
            Ok(json!({}))
        })
    }

    pub(crate) async fn instance_open_vnc(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::OpenVncRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .console_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        let session = provider
            .open_vnc(&id, &request.keymap)
            .await
            .map_err(|error| action_error(&error))?;
        ok(&api::VncSessionResponse {
            provider_id: session.provider_id.as_str().to_owned(),
            host: session.host,
            port: session.port,
            password: session.password,
            keymap: session.keymap,
            websocket_path: session.websocket_path,
        })
    }

    pub(crate) async fn instance_set_vnc_password(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::SetVncPasswordRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .console_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        respond_empty(provider.set_vnc_password(&id, &request.password).await)
    }

    pub(crate) fn instance_list_vnc_keymaps(
        &self,
    ) -> Result<api::ActionResponse, api::ActionError> {
        ok(&api::ListVncKeymapsResponse {
            keymaps: self.registry.vnc_keymaps(),
        })
    }

    pub(crate) async fn instance_list_passthrough_devices(
        &self,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let mut devices = Vec::new();
        for provider in self.registry.passthrough_providers() {
            let listed = provider
                .list_passthrough_devices()
                .await
                .map_err(|error| action_error(&error))?;
            devices.extend(listed.into_iter().map(|device| api::PassthroughDeviceInfo {
                id: device.id.as_str().to_owned(),
                name: device.name,
                kind: device.kind.as_str().to_owned(),
                vendor: device.vendor,
                product: device.product,
                assigned_to: device.assigned_to.map(|id| id.as_str().to_owned()),
            }));
        }
        ok(&json!({ "devices": devices }))
    }

    pub(crate) async fn instance_attach_passthrough(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::AttachPassthroughDeviceRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .passthrough_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        let kind = match request.kind.as_str() {
            "pci" => PassthroughKind::Pci,
            "usb" => PassthroughKind::Usb,
            other => {
                return Err(api::ActionError::new(
                    api::ErrorCode::Validation,
                    format!("unsupported passthrough kind `{other}`"),
                ));
            }
        };
        respond_empty(
            provider
                .attach_passthrough_device(&id, &ExternalId::new(request.device_id), kind)
                .await,
        )
    }

    pub(crate) async fn instance_detach_passthrough(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::DetachPassthroughDeviceRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .passthrough_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        respond_empty(
            provider
                .detach_passthrough_device(&id, &ExternalId::new(request.device_id))
                .await,
        )
    }

    pub(crate) async fn instance_set_hostname(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::SetHostnameRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .lifecycle_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        respond_empty(provider.set_hostname(&id, &request.hostname).await)
    }

    pub(crate) async fn instance_set_root_password(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::SetRootPasswordRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .lifecycle_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        respond_empty(provider.set_root_password(&id, &request.password).await)
    }

    pub(crate) fn instance_place_data(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: PlacementRequest = parse(data)?;
        self.place_game_data(&request.provider_id, &request.location)?;
        ok(&api::Placement {
            pool: None,
            location: Some(request.location),
        })
    }
}

#[derive(serde::Deserialize)]
struct PlacementRequest {
    provider_id: String,
    location: String,
}

fn encode(text: &str) -> String {
    url::form_urlencoded::byte_serialize(text.as_bytes()).collect()
}

fn websocket_base(base: &str) -> String {
    if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        base.to_owned()
    }
}
