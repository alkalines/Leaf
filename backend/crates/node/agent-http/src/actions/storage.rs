//! `storage.*` and `incus.*` handlers over the provider storage port.

use agent_api as api;
use agent_core::provider::ExternalId;
use leaf_kernel::error::DomainError;
use serde_json::{Value, json};

use super::{ok, parse, respond_empty};
use crate::convert::{pool_config_to_api, pool_info_to_api, pool_source_from_api, volume_to_api};
use crate::error::action_error;
use crate::server::ActionServer;

impl ActionServer {
    fn storage_provider(
        &self,
    ) -> Result<std::sync::Arc<dyn agent_core::StorageProvider>, api::ActionError> {
        self.registry
            .storage_providers()
            .into_iter()
            .next()
            .ok_or_else(|| action_error(&DomainError::unsupported("storage")))
    }

    pub(crate) async fn storage_list_pools(&self) -> Result<api::ActionResponse, api::ActionError> {
        let mut pools = Vec::new();
        for provider in self.registry.storage_providers() {
            let listed = provider
                .list_pools()
                .await
                .map_err(|error| action_error(&error))?;
            pools.extend(listed.into_iter().map(pool_info_to_api));
        }
        ok(&api::ListPoolsResponse { pools })
    }

    pub(crate) async fn storage_create_volume(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::CreateVolumeRequest = parse(data)?;
        let provider = self.storage_provider()?;
        let volume = provider
            .create_volume(&request.pool, &request.name, request.size_gb)
            .await
            .map_err(|error| action_error(&error))?;
        ok(&api::VolumeResponse {
            volume: volume_to_api(volume),
        })
    }

    pub(crate) async fn storage_delete_volume(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::DeleteVolumeRequest = parse(data)?;
        let provider = self.storage_provider()?;
        respond_empty(provider.delete_volume(&request.pool, &request.name).await)
    }

    pub(crate) async fn storage_resize_volume(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::storage::ResizeVolumeRequest = parse(data)?;
        let provider = self.storage_provider()?;
        let volume = provider
            .resize_volume(&request.pool, &request.name, request.size_gb)
            .await
            .map_err(|error| action_error(&error))?;
        ok(&api::VolumeResponse {
            volume: volume_to_api(volume),
        })
    }

    pub(crate) async fn storage_resize_disk(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: ResizeDiskRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .storage_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        let result = provider
            .resize_disk(
                &id,
                &request.disk,
                request.size_gb,
                request.resize_filesystem,
            )
            .await
            .map_err(|error| action_error(&error))?;
        ok(&api::DiskResizeResult {
            volume_size_gb: result.volume_size_gb,
            filesystem_error: result.filesystem_error,
        })
    }

    pub(crate) async fn storage_list_orphaned_disks(
        &self,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let mut disks = Vec::new();
        for provider in self.registry.storage_providers() {
            let listed = provider
                .list_orphaned_disks()
                .await
                .map_err(|error| action_error(&error))?;
            disks.extend(listed.into_iter().map(|disk| api::OrphanedDiskInfo {
                id: disk.id.as_str().to_owned(),
                pool: disk.pool,
                size_gb: disk.size_gb,
            }));
        }
        ok(&json!({ "disks": disks }))
    }

    pub(crate) async fn storage_remove_orphaned_disk(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::RemoveOrphanedDiskRequest = parse(data)?;
        let provider = self.storage_provider()?;
        respond_empty(
            provider
                .remove_orphaned_disk(&ExternalId::new(request.id))
                .await,
        )
    }

    pub(crate) async fn storage_list_smart(&self) -> Result<api::ActionResponse, api::ActionError> {
        let mut disks = Vec::new();
        for provider in self.registry.storage_providers() {
            let listed = provider
                .list_smart()
                .await
                .map_err(|error| action_error(&error))?;
            disks.extend(listed.into_iter().map(|disk| api::SmartDiskInfo {
                device: disk.device,
                health: disk.health,
            }));
        }
        ok(&json!({ "disks": disks }))
    }

    pub(crate) async fn storage_list_raid(&self) -> Result<api::ActionResponse, api::ActionError> {
        let mut arrays = Vec::new();
        for provider in self.registry.storage_providers() {
            let listed = provider
                .list_raid()
                .await
                .map_err(|error| action_error(&error))?;
            arrays.extend(listed.into_iter().map(|array| api::RaidArrayInfo {
                device: array.device,
                state: array.state,
            }));
        }
        ok(&json!({ "arrays": arrays }))
    }

    pub(crate) fn incus_create_instance(
        self: &std::sync::Arc<Self>,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::CreateInstanceRequest = parse(data.clone())?;
        if request.spec.kind == api::InstanceKind::Game {
            return Err(api::ActionError::new(
                api::ErrorCode::Validation,
                "incus does not host game servers",
            ));
        }
        self.instance_create(data, None)
    }

    pub(crate) async fn incus_delete_instance(
        self: &std::sync::Arc<Self>,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        self.instance_delete(data).await
    }

    pub(crate) async fn incus_power_instance(
        self: &std::sync::Arc<Self>,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        self.instance_power(data).await
    }

    pub(crate) async fn incus_instance_state(
        self: &std::sync::Arc<Self>,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        self.instance_state(data).await
    }

    pub(crate) async fn incus_pool_list(&self) -> Result<api::ActionResponse, api::ActionError> {
        self.storage_list_pools().await
    }

    pub(crate) async fn incus_pool_create(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::CreatePoolRequest = parse(data)?;
        let provider = self.storage_provider()?;
        let pool = agent_core::storage::PoolConfig {
            name: request.name,
            driver: request.driver,
            source: Some(pool_source_from_api(&request.source)),
            configuration: request.configuration,
            total_bytes: None,
            used_bytes: None,
        };
        let created = provider
            .create_pool(&pool)
            .await
            .map_err(|error| action_error(&error))?;
        ok(&pool_config_to_api(created))
    }

    pub(crate) async fn incus_pool_update(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::UpdatePoolRequest = parse(data)?;
        let provider = self.storage_provider()?;
        let existing = provider
            .pool_config(&request.name)
            .await
            .map_err(|error| action_error(&error))?;
        let pool = agent_core::storage::PoolConfig {
            name: request.name,
            driver: existing.driver,
            source: request
                .source
                .as_ref()
                .map(pool_source_from_api)
                .or(existing.source),
            configuration: request.configuration,
            total_bytes: existing.total_bytes,
            used_bytes: existing.used_bytes,
        };
        let updated = provider
            .update_pool(&pool)
            .await
            .map_err(|error| action_error(&error))?;
        ok(&pool_config_to_api(updated))
    }

    pub(crate) async fn incus_pool_delete(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::DeletePoolRequest = parse(data)?;
        let provider = self.storage_provider()?;
        respond_empty(provider.delete_pool(&request.name).await)
    }

    pub(crate) async fn incus_pool_config(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::GetPoolConfigRequest = parse(data)?;
        let provider = self.storage_provider()?;
        let pool = provider
            .pool_config(&request.name)
            .await
            .map_err(|error| action_error(&error))?;
        ok(&pool_config_to_api(pool))
    }
}

#[derive(serde::Deserialize)]
struct ResizeDiskRequest {
    provider_id: String,
    disk: String,
    size_gb: u64,
    #[serde(default)]
    resize_filesystem: bool,
}
