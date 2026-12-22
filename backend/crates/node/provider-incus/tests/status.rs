//! Status snapshot tests for the Incus provider, over a fake transport.

use std::sync::{Arc, Mutex};

use agent_core::kind::InstanceKind;
use agent_core::location::{LocationKind, LocationPurpose};
use agent_core::state::InstanceState;
use agent_core::status::StatusProvider;
use async_trait::async_trait;
use provider_incus::{
    IncusApi, IncusCreateRequest, IncusError, IncusInstance, IncusOperation, IncusProvider,
    IncusTransport,
};

#[derive(Default)]
struct FakeTransport {
    requests: Mutex<Vec<String>>,
    unreachable: bool,
}

impl FakeTransport {
    fn requests(&self) -> Vec<String> {
        self.requests.lock().expect("not poisoned").clone()
    }
}

#[async_trait]
impl IncusTransport for FakeTransport {
    async fn create(&self, _request: &IncusCreateRequest) -> Result<IncusOperation, IncusError> {
        Err(IncusError::Transport("not used".to_owned()))
    }

    async fn wait(&self, _operation: &str) -> Result<(), IncusError> {
        Err(IncusError::Transport("not used".to_owned()))
    }

    async fn get(&self, _name: &str) -> Result<IncusInstance, IncusError> {
        Err(IncusError::Transport("not used".to_owned()))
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
        _body: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, IncusError> {
        self.requests
            .lock()
            .expect("not poisoned")
            .push(format!("{method} {path}"));
        if self.unreachable {
            return Err(IncusError::Transport("unix socket missing".to_owned()));
        }
        match (method, path) {
            ("GET", "/instances?recursion=1") => Ok(serde_json::json!({
                "metadata": [
                    {
                        "name": "leaf-vm1",
                        "type": "virtual-machine",
                        "status": "Running",
                        "config": { "limits.memory": "2048MiB" },
                        "state": {
                            "status": "Running",
                            "started_at": "2020-01-01T00:00:00Z",
                            "cpu": { "usage": 1_000_000 },
                            "memory": { "usage": 536_870_912 },
                            "disk": { "root": { "usage": 1_073_741_824 } },
                            "network": {
                                "lo": {
                                    "counters": { "bytes_received": 99, "bytes_sent": 99 }
                                },
                                "eth0": {
                                    "counters": { "bytes_received": 1000, "bytes_sent": 2000 }
                                }
                            }
                        }
                    },
                    {
                        "name": "leaf-ct1",
                        "type": "container",
                        "status": "Starting",
                        "state": { "status": "Starting" }
                    },
                    {
                        "name": "manual",
                        "type": "container",
                        "status": "Stopping",
                        "state": { "status": "Stopping" }
                    }
                ]
            })),
            ("GET", "/storage-pools?recursion=1") => Ok(serde_json::json!({
                "metadata": [
                    {
                        "name": "leaf",
                        "driver": "dir",
                        "used": 100,
                        "total": 1000,
                        "config": { "source": "/var/lib/incus/disks/leaf" }
                    },
                    {
                        "name": "fast",
                        "driver": "zfs",
                        "used": 50,
                        "total": 500,
                        "config": { "source": "tank/leaf" }
                    }
                ]
            })),
            ("GET", "") => Ok(serde_json::json!({
                "metadata": { "environment": { "server_version": "6.0.3" } }
            })),
            _ => Err(IncusError::Refused {
                status: 404,
                detail: "not found".to_owned(),
            }),
        }
    }
}

fn provider(transport: Arc<FakeTransport>) -> IncusProvider {
    IncusProvider::new(Arc::new(IncusApi::new(transport)))
}

#[tokio::test]
async fn snapshot_lists_instances_from_the_recursive_listing() {
    let transport = Arc::new(FakeTransport::default());
    let status = provider(transport.clone())
        .snapshot()
        .await
        .expect("a snapshot");

    assert_eq!(status.service.service, "incus");
    assert!(status.service.healthy);
    assert_eq!(status.service.version.as_deref(), Some("6.0.3"));
    assert_eq!(status.instances.len(), 3);

    let vm = status
        .instances
        .iter()
        .find(|instance| instance.provider_id == "vm1")
        .expect("the vm");
    assert_eq!(vm.kind, InstanceKind::Vm);
    assert_eq!(vm.state, InstanceState::Running);
    assert!(vm.uptime_seconds > 0, "uptime is derived from started_at");
    assert_eq!(vm.rx_bytes, 1000);
    assert_eq!(vm.tx_bytes, 2000);
    assert_eq!(vm.memory_used_mb, Some(512));
    assert_eq!(vm.memory_limit_mb, Some(2048));
    assert_eq!(vm.disk_used_bytes, Some(1_073_741_824));

    let starting = status
        .instances
        .iter()
        .find(|instance| instance.provider_id == "ct1")
        .expect("the starting container");
    assert_eq!(starting.kind, InstanceKind::Container);
    assert_eq!(starting.state, InstanceState::Starting);
    assert_eq!(starting.uptime_seconds, 0);

    let stopping = status
        .instances
        .iter()
        .find(|instance| instance.provider_id == "manual")
        .expect("the unmanaged container");
    assert_eq!(stopping.state, InstanceState::Stopping);

    let requests = transport.requests();
    assert!(
        requests
            .iter()
            .any(|request| request == "GET /instances?recursion=1")
    );
    assert!(
        !requests.iter().any(|request| request.ends_with("/state")),
        "no per-instance state call is made: {requests:?}"
    );
}

#[tokio::test]
async fn snapshot_reads_pools_slowly_and_reports_locations() {
    let transport = Arc::new(FakeTransport::default());
    let provider = provider(transport.clone());

    let first = provider.snapshot().await.expect("a snapshot");
    let second = provider.snapshot().await.expect("a second snapshot");

    let pool_reads = transport
        .requests()
        .iter()
        .filter(|request| {
            request.as_str() == "GET /storage-pools?recursion=1"
                || request.as_str() == "GET /storage-pools?recursion=1"
        })
        .count();
    assert_eq!(pool_reads, 1, "the pool read is cached on the slow cadence");
    assert_eq!(first.pools, second.pools);

    let leaf = first
        .pools
        .iter()
        .find(|pool| pool.name == "leaf")
        .expect("the dir pool");
    assert_eq!(leaf.driver, "dir");
    assert_eq!(leaf.total_bytes, Some(1000));
    assert_eq!(leaf.used_bytes, Some(100));
    assert_eq!(leaf.free_bytes, Some(900));
    assert_eq!(leaf.source.as_deref(), Some("/var/lib/incus/disks/leaf"));

    let fast = first
        .pools
        .iter()
        .find(|pool| pool.name == "fast")
        .expect("the zfs pool");
    assert_eq!(fast.driver, "zfs");

    let leaf_location = first
        .locations
        .iter()
        .find(|location| location.name == "leaf")
        .expect("the dir location");
    assert_eq!(leaf_location.kind, LocationKind::Directory);
    assert_eq!(leaf_location.purpose, LocationPurpose::InstanceDisks);
    assert_eq!(
        leaf_location.path.as_deref(),
        Some("/var/lib/incus/disks/leaf")
    );
    assert_eq!(leaf_location.pool_driver.as_deref(), Some("dir"));
    assert_eq!(leaf_location.total_bytes, Some(1000));
    assert_eq!(leaf_location.used_bytes, Some(100));

    let fast_location = first
        .locations
        .iter()
        .find(|location| location.name == "fast")
        .expect("the block location");
    assert_eq!(fast_location.kind, LocationKind::Block);
    assert_eq!(fast_location.source.as_deref(), Some("tank/leaf"));
    assert_eq!(fast_location.path, None);
}

#[tokio::test]
async fn an_unreachable_incus_reports_unhealthy_with_the_reason() {
    let transport = Arc::new(FakeTransport {
        unreachable: true,
        ..FakeTransport::default()
    });
    let status = provider(transport)
        .snapshot()
        .await
        .expect("a snapshot with an unhealthy service");

    assert!(!status.service.healthy);
    assert!(
        status
            .service
            .error
            .as_deref()
            .is_some_and(|error| error.contains("unix socket missing")),
        "{:?}",
        status.service.error
    );
    assert_eq!(status.instances, Vec::new());
}

#[test]
fn the_incus_provider_declares_status_support() {
    let transport = Arc::new(FakeTransport::default());
    assert!(provider(transport).supports_status());
}
