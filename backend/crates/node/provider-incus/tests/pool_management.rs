//! Pool management tests: list, configuration read, create, update and delete
//! with driver, source and configuration over a fake Incus transport.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use agent_core::storage::{PoolConfig, PoolSource, StorageProvider};
use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use provider_incus::{
    IncusApi, IncusCreateRequest, IncusError, IncusFileResponse, IncusInstance, IncusOperation,
    IncusProvider, IncusStatus, IncusTransport,
};

type Recorded = (String, String, Option<serde_json::Value>);

#[derive(Default)]
struct FakeTransport {
    requests: Mutex<Vec<Recorded>>,
    pools: Mutex<BTreeMap<String, serde_json::Value>>,
    refuse_post: Mutex<Option<(u16, String)>>,
    refuse_delete: Mutex<Option<(u16, String)>>,
}

impl FakeTransport {
    fn with_pool(self, name: &str, metadata: serde_json::Value) -> Self {
        self.pools
            .lock()
            .expect("not poisoned")
            .insert(name.to_owned(), metadata);
        self
    }

    fn refusing_post(self, status: u16, detail: &str) -> Self {
        *self.refuse_post.lock().expect("not poisoned") = Some((status, detail.to_owned()));
        self
    }

    fn refusing_delete(self, status: u16, detail: &str) -> Self {
        *self.refuse_delete.lock().expect("not poisoned") = Some((status, detail.to_owned()));
        self
    }

    fn requests(&self) -> Vec<Recorded> {
        self.requests.lock().expect("not poisoned").clone()
    }
}

#[async_trait]
impl IncusTransport for FakeTransport {
    async fn create(&self, _request: &IncusCreateRequest) -> Result<IncusOperation, IncusError> {
        Err(IncusError::Transport("not used".to_owned()))
    }

    async fn wait(&self, _operation: &str) -> Result<(), IncusError> {
        Ok(())
    }

    async fn get(&self, name: &str) -> Result<IncusInstance, IncusError> {
        Ok(IncusInstance {
            name: name.to_owned(),
            status: IncusStatus::Running,
            memory_limit_mb: 0,
        })
    }

    async fn set_state(&self, _name: &str, _action: &str) -> Result<IncusOperation, IncusError> {
        Err(IncusError::Transport("not used".to_owned()))
    }

    async fn delete(&self, _name: &str) -> Result<IncusOperation, IncusError> {
        Err(IncusError::Transport("not used".to_owned()))
    }

    async fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, IncusError> {
        self.requests.lock().expect("not poisoned").push((
            method.to_owned(),
            path.to_owned(),
            body,
        ));
        match (method, path) {
            ("GET", "/storage-pools?recursion=1") => {
                let pools: Vec<serde_json::Value> = self
                    .pools
                    .lock()
                    .expect("not poisoned")
                    .values()
                    .cloned()
                    .collect();
                Ok(serde_json::json!({ "metadata": pools }))
            }
            ("POST", "/storage-pools") => {
                if let Some((status, detail)) =
                    self.refuse_post.lock().expect("not poisoned").clone()
                {
                    return Err(IncusError::Refused { status, detail });
                }
                Ok(serde_json::json!({ "metadata": {} }))
            }
            ("DELETE", path) if path.starts_with("/storage-pools/") => {
                if let Some((status, detail)) =
                    self.refuse_delete.lock().expect("not poisoned").clone()
                {
                    return Err(IncusError::Refused { status, detail });
                }
                let name = path.trim_start_matches("/storage-pools/");
                if self
                    .pools
                    .lock()
                    .expect("not poisoned")
                    .remove(name)
                    .is_some()
                {
                    Ok(serde_json::json!({ "metadata": {} }))
                } else {
                    Err(IncusError::Refused {
                        status: 404,
                        detail: "pool not found".to_owned(),
                    })
                }
            }
            ("PUT", path) if path.starts_with("/storage-pools/") => {
                Ok(serde_json::json!({ "metadata": {} }))
            }
            ("GET", path) if path.starts_with("/storage-pools/") => {
                let name = path.trim_start_matches("/storage-pools/");
                self.pools
                    .lock()
                    .expect("not poisoned")
                    .get(name)
                    .cloned()
                    .map(|metadata| serde_json::json!({ "metadata": metadata }))
                    .ok_or_else(|| IncusError::Refused {
                        status: 404,
                        detail: "pool not found".to_owned(),
                    })
            }
            _ => Err(IncusError::Refused {
                status: 404,
                detail: "not found".to_owned(),
            }),
        }
    }

    async fn file_request(
        &self,
        _method: &str,
        _path: &str,
        _headers: &[(String, String)],
        _body: Option<Vec<u8>>,
    ) -> Result<IncusFileResponse, IncusError> {
        Err(IncusError::Transport("not used".to_owned()))
    }
}

fn provider(transport: Arc<FakeTransport>) -> IncusProvider {
    IncusProvider::new(Arc::new(IncusApi::new(transport)))
}

fn pool(name: &str, driver: &str, source: PoolSource) -> PoolConfig {
    PoolConfig {
        name: name.to_owned(),
        driver: driver.to_owned(),
        source: Some(source),
        configuration: BTreeMap::from([("size".to_owned(), "100GiB".to_owned())]),
        total_bytes: None,
        used_bytes: None,
    }
}

#[tokio::test]
async fn list_pools_reports_driver_source_and_configuration() {
    let transport = Arc::new(
        FakeTransport::default()
            .with_pool(
                "leaf",
                serde_json::json!({
                    "name": "leaf",
                    "driver": "dir",
                    "total": 1000,
                    "used": 100,
                    "config": { "source": "/data/leaf", "size": "100GiB" },
                }),
            )
            .with_pool(
                "fast",
                serde_json::json!({
                    "name": "fast",
                    "driver": "zfs",
                    "total": 2000,
                    "used": 200,
                    "config": { "zfs.pool_name": "tank/leaf" },
                }),
            ),
    );

    let pools = provider(transport).list_pools().await.expect("listed");
    let leaf = pools.iter().find(|pool| pool.name == "leaf").expect("leaf");
    assert_eq!(leaf.kind, "dir");
    assert_eq!(leaf.source.as_deref(), Some("/data/leaf"));
    assert_eq!(
        leaf.configuration.get("size").map(String::as_str),
        Some("100GiB")
    );
    let fast = pools.iter().find(|pool| pool.name == "fast").expect("fast");
    assert_eq!(fast.kind, "zfs");
    assert_eq!(fast.source.as_deref(), Some("tank/leaf"));
}

#[tokio::test]
async fn pool_config_reads_driver_source_and_configuration() {
    let transport = Arc::new(FakeTransport::default().with_pool(
        "leaf",
        serde_json::json!({
            "name": "leaf",
            "driver": "lvm",
            "total": 1000,
            "used": 100,
            "config": { "source": "vg0", "lvm.thinpool_name": "leaf" },
        }),
    ));
    let provider = provider(transport);

    let config = provider.pool_config("leaf").await.expect("the pool config");
    assert_eq!(config.driver, "lvm");
    assert_eq!(
        config.source,
        Some(PoolSource::LvmVolumeGroup {
            volume_group: "vg0".to_owned()
        })
    );
    assert_eq!(
        config
            .configuration
            .get("lvm.thinpool_name")
            .map(String::as_str),
        Some("leaf")
    );

    let error = provider
        .pool_config("missing")
        .await
        .expect_err("an unknown pool");
    assert!(matches!(error, DomainError::NotFound { .. }), "{error:?}");
}

#[tokio::test]
async fn create_pool_sends_driver_source_and_configuration_for_each_source_kind() {
    let cases = [
        (
            pool(
                "dir-pool",
                "dir",
                PoolSource::Directory {
                    path: "/data/pools/dir-pool".to_owned(),
                },
            ),
            "dir",
            "/data/pools/dir-pool",
        ),
        (
            pool(
                "zfs-pool",
                "zfs",
                PoolSource::ZfsDataset {
                    dataset: "tank/leaf".to_owned(),
                },
            ),
            "zfs",
            "tank/leaf",
        ),
        (
            pool(
                "lvm-pool",
                "lvm",
                PoolSource::LvmVolumeGroup {
                    volume_group: "vg0".to_owned(),
                },
            ),
            "lvm",
            "vg0",
        ),
        (
            pool(
                "ceph-pool",
                "ceph",
                PoolSource::CephPool {
                    pool: "leaf".to_owned(),
                },
            ),
            "ceph",
            "leaf",
        ),
    ];
    for (pool, driver, source) in cases {
        let transport = Arc::new(FakeTransport::default());
        let created = provider(transport.clone())
            .create_pool(&pool)
            .await
            .expect("created");
        assert_eq!(created.name, pool.name);

        let requests = transport.requests();
        let (method, path, body) = requests
            .iter()
            .find(|(method, path, _)| method == "POST" && path == "/storage-pools")
            .expect("a create request");
        assert_eq!(method, "POST");
        assert_eq!(path, "/storage-pools");
        let body = body.as_ref().expect("a body");
        assert_eq!(body["name"], pool.name);
        assert_eq!(body["driver"], driver);
        assert_eq!(body["config"]["source"], source);
        assert_eq!(body["config"]["size"], "100GiB");
    }
}

#[tokio::test]
async fn creating_an_existing_pool_reports_the_incus_refusal() {
    let transport =
        Arc::new(FakeTransport::default().refusing_post(409, "pool `leaf` already exists"));
    let error = provider(transport)
        .create_pool(&pool(
            "leaf",
            "dir",
            PoolSource::Directory {
                path: "/data/leaf".to_owned(),
            },
        ))
        .await
        .expect_err("an existing pool");

    assert!(matches!(error, DomainError::Conflict(_)), "{error:?}");
    assert!(error.to_string().contains("already exists"), "{error}");
}

#[tokio::test]
async fn update_pool_puts_the_configuration() {
    let transport = Arc::new(FakeTransport::default());
    let updated = pool(
        "leaf",
        "dir",
        PoolSource::Directory {
            path: "/data/leaf".to_owned(),
        },
    );
    provider(transport.clone())
        .update_pool(&updated)
        .await
        .expect("updated");

    let requests = transport.requests();
    let (_, path, body) = requests
        .iter()
        .find(|(method, path, _)| method == "PUT" && path == "/storage-pools/leaf")
        .expect("an update request");
    assert_eq!(path, "/storage-pools/leaf");
    let body = body.as_ref().expect("a body");
    assert_eq!(body["config"]["source"], "/data/leaf");
    assert_eq!(body["config"]["size"], "100GiB");
}

#[tokio::test]
async fn delete_pool_deletes_and_reports_the_incus_refusal() {
    let transport = Arc::new(FakeTransport::default().with_pool(
        "leaf",
        serde_json::json!({ "name": "leaf", "driver": "dir", "config": {} }),
    ));
    provider(transport.clone())
        .delete_pool("leaf")
        .await
        .expect("deleted");
    assert!(
        transport
            .requests()
            .iter()
            .any(|(method, path, _)| method == "DELETE" && path == "/storage-pools/leaf")
    );

    let refused = Arc::new(
        FakeTransport::default()
            .with_pool(
                "busy",
                serde_json::json!({ "name": "busy", "driver": "dir", "config": {} }),
            )
            .refusing_delete(409, "pool has volumes"),
    );
    let error = provider(refused)
        .delete_pool("busy")
        .await
        .expect_err("a pool holding volumes");
    assert!(matches!(error, DomainError::Conflict(_)), "{error:?}");
    assert!(error.to_string().contains("pool has volumes"), "{error}");

    let missing = provider(Arc::new(FakeTransport::default()));
    let error = missing
        .delete_pool("missing")
        .await
        .expect_err("an unknown pool");
    assert!(matches!(error, DomainError::NotFound { .. }), "{error:?}");
}
