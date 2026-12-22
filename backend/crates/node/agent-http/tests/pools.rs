mod common;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use agent_api::{ErrorCode, PoolConfig, PoolSource};
use agent_core::backups::BackupProvider;
use agent_core::console::ConsoleProvider;
use agent_core::exec::ExecProvider;
use agent_core::files::FileProvider;
use agent_core::lifecycle::LifecycleProvider;
use agent_core::media::MediaProvider;
use agent_core::network::NetworkProvider;
use agent_core::passthrough::PassthroughProvider;
use agent_core::provider::{
    ConsoleSession, ExternalId, InstanceProvider, PowerAction, ProgressSink,
};
use agent_core::storage::{PoolInfo, StorageProvider};
use agent_core::transfer::TransferProvider;
use agent_core::{InstanceKind, InstanceSpec, InstanceState, InstanceStats, ProviderRegistry};
use agent_http::ActionServer;
use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use serde_json::{Value, json};

struct PoolProvider {
    pools: Mutex<BTreeMap<String, agent_core::storage::PoolConfig>>,
}

impl PoolProvider {
    fn new() -> Self {
        let mut pools = BTreeMap::new();
        for (name, path) in [("leaf", "/data/leaf"), ("busy", "/data/busy")] {
            pools.insert(
                name.to_owned(),
                agent_core::storage::PoolConfig {
                    name: name.to_owned(),
                    driver: "dir".to_owned(),
                    source: Some(agent_core::storage::PoolSource::Directory {
                        path: path.to_owned(),
                    }),
                    configuration: BTreeMap::new(),
                    total_bytes: Some(1_000),
                    used_bytes: Some(400),
                },
            );
        }
        Self {
            pools: Mutex::new(pools),
        }
    }
}

#[async_trait]
impl InstanceProvider for PoolProvider {
    fn kinds(&self) -> &[InstanceKind] {
        &[InstanceKind::Vm]
    }

    async fn create(
        &self,
        _spec: InstanceSpec,
        _progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError> {
        Err(DomainError::unsupported("create"))
    }

    async fn delete(&self, _id: &ExternalId) -> Result<(), DomainError> {
        Err(DomainError::not_found("instance"))
    }

    async fn power(&self, _id: &ExternalId, _action: PowerAction) -> Result<(), DomainError> {
        Err(DomainError::not_found("instance"))
    }

    async fn status(&self, _id: &ExternalId) -> Result<InstanceState, DomainError> {
        Err(DomainError::not_found("instance"))
    }

    async fn stats(&self, _id: &ExternalId) -> Result<InstanceStats, DomainError> {
        Err(DomainError::not_found("instance"))
    }

    async fn console(&self, _id: &ExternalId) -> Result<ConsoleSession, DomainError> {
        Err(DomainError::not_found("instance"))
    }
}

#[async_trait]
impl StorageProvider for PoolProvider {
    fn supports_storage(&self) -> bool {
        true
    }

    async fn list_pools(&self) -> Result<Vec<PoolInfo>, DomainError> {
        Ok(self
            .pools
            .lock()
            .expect("not poisoned")
            .values()
            .map(|pool| PoolInfo {
                name: pool.name.clone(),
                kind: pool.driver.clone(),
                source: pool
                    .source
                    .as_ref()
                    .map(|source| source.source_text().to_owned()),
                total_bytes: pool.total_bytes,
                used_bytes: pool.used_bytes,
                configuration: pool.configuration.clone(),
            })
            .collect())
    }

    async fn pool_config(
        &self,
        name: &str,
    ) -> Result<agent_core::storage::PoolConfig, DomainError> {
        self.pools
            .lock()
            .expect("not poisoned")
            .get(name)
            .cloned()
            .ok_or_else(|| DomainError::not_found("storage pool"))
    }

    async fn create_pool(
        &self,
        pool: &agent_core::storage::PoolConfig,
    ) -> Result<agent_core::storage::PoolConfig, DomainError> {
        if pool.name == "refused" {
            return Err(DomainError::unavailable(
                "incus refused pool create: driver not available",
            ));
        }
        let mut pools = self.pools.lock().expect("not poisoned");
        if pools.contains_key(&pool.name) {
            return Err(DomainError::conflict(format!(
                "storage pool `{}` already exists",
                pool.name
            )));
        }
        pools.insert(pool.name.clone(), pool.clone());
        Ok(pool.clone())
    }

    async fn update_pool(
        &self,
        pool: &agent_core::storage::PoolConfig,
    ) -> Result<agent_core::storage::PoolConfig, DomainError> {
        let mut pools = self.pools.lock().expect("not poisoned");
        if !pools.contains_key(&pool.name) {
            return Err(DomainError::not_found("storage pool"));
        }
        pools.insert(pool.name.clone(), pool.clone());
        Ok(pool.clone())
    }

    async fn delete_pool(&self, name: &str) -> Result<(), DomainError> {
        if name == "busy" {
            return Err(DomainError::conflict(
                "storage pool `busy` still holds volumes",
            ));
        }
        self.pools
            .lock()
            .expect("not poisoned")
            .remove(name)
            .map(|_| ())
            .ok_or_else(|| DomainError::not_found("storage pool"))
    }
}

impl MediaProvider for PoolProvider {}
impl LifecycleProvider for PoolProvider {}
impl NetworkProvider for PoolProvider {}
impl ConsoleProvider for PoolProvider {}
impl PassthroughProvider for PoolProvider {}
impl ExecProvider for PoolProvider {}
impl FileProvider for PoolProvider {}
impl BackupProvider for PoolProvider {}
impl TransferProvider for PoolProvider {}

fn server() -> Arc<ActionServer> {
    let mut registry = ProviderRegistry::new();
    registry
        .register_with_capabilities(Arc::new(PoolProvider::new()))
        .expect("the provider registers");
    Arc::new(ActionServer::new(
        Arc::new(registry),
        common::identity(),
        Arc::new(common::empty_stats),
        Arc::new(common::TestSystem),
    ))
}

async fn call(server: &Arc<ActionServer>, action: &str, data: Value) -> agent_api::ActionResponse {
    common::call_action(server, action, data).await
}

#[tokio::test]
async fn incus_pool_list_lists_the_pools() {
    let server = server();
    let answer = call(&server, "incus.pool_list", json!({}))
        .await
        .into_result()
        .expect("the pool list");
    let pools = answer["pools"].as_array().expect("pools");
    assert!(pools.iter().any(|pool| pool["name"] == "leaf"), "{answer}");
}

#[tokio::test]
async fn incus_pool_create_creates_a_pool_and_reads_it_back() {
    let server = server();
    let created = call(
        &server,
        "incus.pool_create",
        json!({
            "name": "fast",
            "driver": "zfs",
            "source": { "kind": "zfs_dataset", "dataset": "tank/leaf" },
            "configuration": { "size": "10GiB" },
        }),
    )
    .await
    .into_result()
    .expect("the created pool");
    let created: PoolConfig = serde_json::from_value(created).expect("a pool config");
    assert_eq!(created.name, "fast");
    assert_eq!(created.driver, "zfs");
    assert_eq!(
        created.source,
        PoolSource::ZfsDataset {
            dataset: "tank/leaf".to_owned()
        }
    );
    assert_eq!(created.configuration["size"], "10GiB");

    let read = call(&server, "incus.pool_config", json!({ "name": "fast" }))
        .await
        .into_result()
        .expect("the pool config");
    let read: PoolConfig = serde_json::from_value(read).expect("a pool config");
    assert_eq!(read.name, "fast");
    assert_eq!(read.driver, "zfs");
}

#[tokio::test]
async fn incus_pool_update_changes_the_source_and_configuration() {
    let server = server();
    let updated = call(
        &server,
        "incus.pool_update",
        json!({
            "name": "leaf",
            "source": { "kind": "directory", "path": "/data/moved" },
            "configuration": { "source": "/data/moved", "size": "20GiB" },
        }),
    )
    .await
    .into_result()
    .expect("the updated pool");
    let updated: PoolConfig = serde_json::from_value(updated).expect("a pool config");
    assert_eq!(updated.driver, "dir");
    assert_eq!(
        updated.source,
        PoolSource::Directory {
            path: "/data/moved".to_owned()
        }
    );
    assert_eq!(updated.configuration["size"], "20GiB");
}

#[tokio::test]
async fn incus_pool_delete_removes_the_pool() {
    let server = server();
    call(&server, "incus.pool_delete", json!({ "name": "leaf" }))
        .await
        .into_result()
        .expect("the pool delete");
    let answer = call(&server, "incus.pool_config", json!({ "name": "leaf" })).await;
    assert_eq!(
        answer.action_error().expect("a failure").code(),
        ErrorCode::NotFound
    );
}

#[tokio::test]
async fn incus_pool_operations_report_incus_refusals() {
    let server = server();
    let answer = call(
        &server,
        "incus.pool_create",
        json!({
            "name": "refused",
            "driver": "zfs",
            "source": { "kind": "zfs_dataset", "dataset": "tank/refused" },
        }),
    )
    .await;
    let error = answer.action_error().expect("a refusal");
    assert_eq!(error.code(), ErrorCode::Unavailable);
    assert!(
        error.message().contains("incus refused pool create"),
        "{error:?}"
    );

    let answer = call(&server, "incus.pool_delete", json!({ "name": "busy" })).await;
    let error = answer.action_error().expect("a refusal");
    assert_eq!(error.code(), ErrorCode::Conflict);
    assert!(error.message().contains("still holds volumes"), "{error:?}");
}
