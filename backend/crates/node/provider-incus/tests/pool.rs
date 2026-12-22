//! Pool selection tests: create, resize, rebuild, config update and orphaned
//! disk listing across every pool.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use agent_core::kind::InstanceKind;
use agent_core::lifecycle::{
    InstanceConfiguration, LifecycleProvider, RebuildRequest, ResizeRequest,
};
use agent_core::provider::{ExternalId, InstanceProvider, RecordingSink};
use agent_core::spec::InstanceSpec;
use agent_core::storage::StorageProvider;
use async_trait::async_trait;
use provider_incus::{
    IncusApi, IncusCreateRequest, IncusError, IncusFileResponse, IncusInstance, IncusOperation,
    IncusProvider, IncusStatus, IncusTransport,
};

type Recorded = (String, String, Option<serde_json::Value>);

#[derive(Default)]
struct FakeTransport {
    created: Mutex<Vec<IncusCreateRequest>>,
    requests: Mutex<Vec<Recorded>>,
    root_pool: Option<String>,
}

impl FakeTransport {
    fn with_root_pool(pool: &str) -> Self {
        Self {
            root_pool: Some(pool.to_owned()),
            ..Self::default()
        }
    }

    fn instance_metadata(&self) -> serde_json::Value {
        let mut devices = serde_json::json!({});
        if let Some(pool) = &self.root_pool {
            devices["root"] = serde_json::json!({
                "type": "disk",
                "path": "/",
                "pool": pool,
            });
        }
        serde_json::json!({
            "metadata": {
                "status": "Running",
                "type": "container",
                "config": {},
                "devices": devices,
            }
        })
    }
}

#[async_trait]
impl IncusTransport for FakeTransport {
    async fn create(&self, request: &IncusCreateRequest) -> Result<IncusOperation, IncusError> {
        self.created
            .lock()
            .expect("not poisoned")
            .push(request.clone());
        Ok(IncusOperation {
            id: "op-create".to_owned(),
        })
    }

    async fn wait(&self, _operation: &str) -> Result<(), IncusError> {
        Ok(())
    }

    async fn get(&self, name: &str) -> Result<IncusInstance, IncusError> {
        Ok(IncusInstance {
            name: name.to_owned(),
            status: IncusStatus::Running,
            memory_limit_mb: 1024,
        })
    }

    async fn set_state(&self, _name: &str, _action: &str) -> Result<IncusOperation, IncusError> {
        Ok(IncusOperation {
            id: "op-state".to_owned(),
        })
    }

    async fn delete(&self, _name: &str) -> Result<IncusOperation, IncusError> {
        Ok(IncusOperation {
            id: "op-delete".to_owned(),
        })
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
            ("POST", "/networks") => Ok(serde_json::json!({ "metadata": {} })),
            ("GET", "/storage-pools?recursion=1") => Ok(serde_json::json!({
                "metadata": [
                    { "name": "leaf", "driver": "dir", "total": 100, "used": 10 },
                    { "name": "fast", "driver": "zfs", "total": 200, "used": 20 }
                ]
            })),
            ("GET", "/storage-pools/leaf/volumes/custom?recursion=1") => Ok(serde_json::json!({
                "metadata": [{ "name": "orphan-leaf", "config": { "size": "5GiB" } }]
            })),
            ("GET", "/storage-pools/fast/volumes/custom?recursion=1") => Ok(serde_json::json!({
                "metadata": [{ "name": "orphan-fast", "config": { "size": "10GiB" } }]
            })),
            ("GET", "/instances/leaf-vm") => Ok(self.instance_metadata()),
            ("GET", path) if path.starts_with("/instances/") && !path.ends_with("/state") => {
                Ok(self.instance_metadata())
            }
            ("PUT", path) if path.ends_with("/state") => Ok(serde_json::json!({ "metadata": {} })),
            ("POST", path) if path.ends_with("/rebuild") => {
                Ok(serde_json::json!({ "metadata": {} }))
            }
            ("POST", path) if path.ends_with("/exec") => {
                Ok(serde_json::json!({ "metadata": { "class": "task" } }))
            }
            ("GET", path) if path.starts_with("/operations/") => Ok(serde_json::json!({
                "metadata": { "status": "Success" }
            })),
            ("PATCH", path) if path.starts_with("/instances/") => {
                Ok(serde_json::json!({ "metadata": {} }))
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

fn spec(pool: Option<&str>) -> InstanceSpec {
    let spec = InstanceSpec::new(
        InstanceKind::Container,
        1,
        512,
        10,
        "images:alpine/3.22",
        BTreeMap::from([("id".to_owned(), "ct-1".to_owned())]),
    )
    .expect("a valid spec");
    match pool {
        Some(pool) => spec.with_pool(pool),
        None => spec,
    }
}

#[tokio::test]
async fn create_uses_the_chosen_pool() {
    let transport = Arc::new(FakeTransport::default());
    provider(transport.clone())
        .create(spec(Some("fast")), Box::new(RecordingSink::default()))
        .await
        .expect("created");

    let created = transport.created.lock().expect("not poisoned").clone();
    assert_eq!(created.len(), 1);
    assert_eq!(created[0].pool, "fast");
}

#[tokio::test]
async fn create_defaults_to_the_leaf_pool() {
    let transport = Arc::new(FakeTransport::default());
    provider(transport.clone())
        .create(spec(None), Box::new(RecordingSink::default()))
        .await
        .expect("created");

    let created = transport.created.lock().expect("not poisoned").clone();
    assert_eq!(created[0].pool, "leaf");
}

#[tokio::test]
async fn resize_keeps_the_instance_pool() {
    let transport = Arc::new(FakeTransport::with_root_pool("fast"));
    provider(transport.clone())
        .resize(
            &ExternalId::new("vm"),
            ResizeRequest {
                cores: 2,
                memory_mb: 2048,
                disk_gb: 30,
                live: false,
            },
            Box::new(RecordingSink::default()),
        )
        .await
        .expect("resized");

    let recorded = transport.requests.lock().expect("not poisoned").clone();
    let (_, _, body) = recorded
        .iter()
        .find(|(method, path, _)| method == "PATCH" && path == "/instances/leaf-vm")
        .expect("the resize patches the instance");
    let body = body.as_ref().expect("a body");
    assert_eq!(body["devices"]["root"]["pool"], "fast");
}

#[tokio::test]
async fn configuration_update_keeps_the_instance_pool() {
    let transport = Arc::new(FakeTransport::with_root_pool("fast"));
    provider(transport.clone())
        .update_config(
            &ExternalId::new("vm"),
            InstanceConfiguration {
                cores: 2,
                memory_mb: 2048,
                disk_gb: 30,
                image: "images:alpine/3.22".to_owned(),
                environment: BTreeMap::new(),
                startup: String::new(),
                allocations: Vec::new(),
                mounts: Vec::new(),
                process_configuration: String::new(),
                extras: BTreeMap::new(),
            },
        )
        .await
        .expect("configured");

    let recorded = transport.requests.lock().expect("not poisoned").clone();
    let (_, _, body) = recorded
        .iter()
        .find(|(method, path, _)| method == "PATCH" && path == "/instances/leaf-vm")
        .expect("the configuration patches the instance");
    let body = body.as_ref().expect("a body");
    assert_eq!(body["devices"]["root"]["pool"], "fast");
}

#[tokio::test]
async fn orphaned_disks_are_listed_across_every_pool() {
    let transport = Arc::new(FakeTransport::default());
    let disks = provider(transport.clone())
        .list_orphaned_disks()
        .await
        .expect("listed");

    let mut found: Vec<(String, String, u64)> = disks
        .into_iter()
        .map(|disk| (disk.id.as_str().to_owned(), disk.pool, disk.size_gb))
        .collect();
    found.sort();
    assert_eq!(
        found,
        vec![
            ("orphan-fast".to_owned(), "fast".to_owned(), 10),
            ("orphan-leaf".to_owned(), "leaf".to_owned(), 5),
        ]
    );
}

#[tokio::test]
async fn rebuild_keeps_the_instance_pool() {
    let transport = Arc::new(FakeTransport::with_root_pool("fast"));
    provider(transport.clone())
        .rebuild(
            &ExternalId::new("vm"),
            RebuildRequest {
                template: "alpine/3.22".to_owned(),
                root_password: "Long-enough1".to_owned(),
                hostname: None,
            },
            Box::new(RecordingSink::default()),
        )
        .await
        .expect("rebuilt");

    let recorded = transport.requests.lock().expect("not poisoned").clone();
    assert!(
        recorded.iter().all(|(method, path, body)| {
            if method == "POST" && path.ends_with("/rebuild") {
                body.as_ref().and_then(|body| body.get("source")).is_some()
                    && !body
                        .as_ref()
                        .is_some_and(|body| body.to_string().contains("\"leaf\""))
            } else {
                !path.starts_with("/storage-pools/leaf")
            }
        }),
        "the rebuild never falls back to the leaf pool: {recorded:?}"
    );
}
