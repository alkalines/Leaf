//! Reconciliation tests: desired pools, networks and profiles against a fake
//! Incus daemon.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use agent_core::reconcile::{
    ConfigReconciler, DesiredIncusConfig, NetworkDefinition, PoolDefinition, ProfileDefinition,
};
use async_trait::async_trait;
use provider_incus::{
    IncusApi, IncusCreateRequest, IncusError, IncusInstance, IncusOperation, IncusProvider,
    IncusTransport,
};

type Recorded = (String, String, Option<serde_json::Value>);

#[derive(Default)]
struct FakeTransport {
    existing: Mutex<BTreeMap<String, serde_json::Value>>,
    requests: Mutex<Vec<Recorded>>,
    refuse_post: Mutex<Option<(String, String)>>,
}

impl FakeTransport {
    fn with_existing(self, path: &str, metadata: serde_json::Value) -> Self {
        self.existing
            .lock()
            .expect("not poisoned")
            .insert(path.to_owned(), metadata);
        self
    }

    fn refusing_post(self, path: &str, detail: &str) -> Self {
        *self.refuse_post.lock().expect("not poisoned") =
            Some((path.to_owned(), detail.to_owned()));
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
        body: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, IncusError> {
        self.requests.lock().expect("not poisoned").push((
            method.to_owned(),
            path.to_owned(),
            body.clone(),
        ));
        if method == "POST"
            && let Some((refused_path, detail)) =
                self.refuse_post.lock().expect("not poisoned").clone()
            && path == refused_path
        {
            return Err(IncusError::Refused {
                status: 400,
                detail,
            });
        }
        match method {
            "GET" => self
                .existing
                .lock()
                .expect("not poisoned")
                .get(path)
                .cloned()
                .map(|metadata| serde_json::json!({ "metadata": metadata }))
                .ok_or_else(|| IncusError::Refused {
                    status: 404,
                    detail: "not found".to_owned(),
                }),
            "POST" | "PUT" | "PATCH" => Ok(serde_json::json!({ "metadata": {} })),
            _ => Err(IncusError::Refused {
                status: 405,
                detail: "method not allowed".to_owned(),
            }),
        }
    }
}

fn provider(transport: Arc<FakeTransport>) -> IncusProvider {
    IncusProvider::new(Arc::new(IncusApi::new(transport)))
}

fn desired() -> DesiredIncusConfig {
    DesiredIncusConfig {
        pools: vec![
            PoolDefinition {
                name: "leaf".to_owned(),
                driver: "dir".to_owned(),
                source: Some("/data/leaf".to_owned()),
                configuration: BTreeMap::new(),
            },
            PoolDefinition {
                name: "fast".to_owned(),
                driver: "zfs".to_owned(),
                source: Some("tank/leaf".to_owned()),
                configuration: BTreeMap::from([(
                    "zfs.pool_name".to_owned(),
                    "tank/leaf".to_owned(),
                )]),
            },
        ],
        networks: vec![
            NetworkDefinition {
                name: "leaf-net".to_owned(),
                configuration: BTreeMap::from([("ipv4.nat".to_owned(), "false".to_owned())]),
            },
            NetworkDefinition {
                name: "new-net".to_owned(),
                configuration: BTreeMap::from([(
                    "ipv4.address".to_owned(),
                    "10.20.0.1/24".to_owned(),
                )]),
            },
        ],
        profiles: vec![
            ProfileDefinition {
                name: "leaf".to_owned(),
                config: BTreeMap::new(),
                devices: BTreeMap::from([(
                    "eth0".to_owned(),
                    BTreeMap::from([("type".to_owned(), "nic".to_owned())]),
                )]),
            },
            ProfileDefinition {
                name: "new-profile".to_owned(),
                config: BTreeMap::new(),
                devices: BTreeMap::new(),
            },
        ],
    }
}

#[tokio::test]
async fn reconcile_creates_missing_resources_and_leaves_matching_ones() {
    let transport = Arc::new(
        FakeTransport::default()
            .with_existing(
                "/storage-pools/leaf",
                serde_json::json!({
                    "name": "leaf",
                    "driver": "dir",
                    "config": { "source": "/data/leaf" },
                }),
            )
            .with_existing(
                "/networks/leaf-net",
                serde_json::json!({
                    "name": "leaf-net",
                    "type": "bridge",
                    "config": { "ipv4.nat": "false" },
                }),
            )
            .with_existing(
                "/profiles/leaf",
                serde_json::json!({
                    "name": "leaf",
                    "config": {},
                    "devices": { "eth0": { "type": "nic" } },
                }),
            ),
    );

    let report = provider(transport.clone())
        .reconcile(&desired())
        .await
        .expect("reconciled");

    let requests = transport.requests();
    let created: Vec<(String, Option<serde_json::Value>)> = requests
        .iter()
        .filter(|(method, _, _)| method == "POST")
        .map(|(_, path, body)| (path.clone(), body.clone()))
        .collect();
    assert!(
        created.iter().any(|(path, body)| path == "/storage-pools"
            && body
                .as_ref()
                .is_some_and(|body| body["name"] == "fast" && body["driver"] == "zfs")),
        "{created:?}"
    );
    assert!(
        created.iter().any(|(path, body)| path == "/networks"
            && body.as_ref().is_some_and(|body| body["name"] == "new-net")),
        "{created:?}"
    );
    assert!(
        created.iter().any(|(path, body)| path == "/profiles"
            && body
                .as_ref()
                .is_some_and(|body| body["name"] == "new-profile")),
        "{created:?}"
    );
    assert!(
        !requests
            .iter()
            .any(|(method, path, _)| (method == "POST" || method == "PUT")
                && (path == "/networks/leaf-net"
                    || path == "/profiles/leaf"
                    || path == "/storage-pools/leaf")),
        "matching resources are left untouched: {requests:?}"
    );
    assert!(report.created.iter().any(|entry| entry == "pool/fast"));
    assert!(
        report
            .created
            .iter()
            .any(|entry| entry == "network/new-net")
    );
    assert!(
        report
            .created
            .iter()
            .any(|entry| entry == "profile/new-profile")
    );
    assert!(report.unchanged.iter().any(|entry| entry == "pool/leaf"));
    assert!(
        report
            .unchanged
            .iter()
            .any(|entry| entry == "network/leaf-net")
    );
    assert!(report.unchanged.iter().any(|entry| entry == "profile/leaf"));
}

#[tokio::test]
async fn reconcile_updates_a_mismatched_resource() {
    let transport = Arc::new(FakeTransport::default().with_existing(
        "/storage-pools/leaf",
        serde_json::json!({
            "name": "leaf",
            "driver": "dir",
            "config": { "source": "/old/leaf" },
        }),
    ));
    let desired = DesiredIncusConfig {
        pools: vec![PoolDefinition {
            name: "leaf".to_owned(),
            driver: "dir".to_owned(),
            source: Some("/new/leaf".to_owned()),
            configuration: BTreeMap::new(),
        }],
        networks: Vec::new(),
        profiles: Vec::new(),
    };

    let report = provider(transport.clone())
        .reconcile(&desired)
        .await
        .expect("reconciled");

    let update = transport
        .requests()
        .into_iter()
        .find(|(method, path, _)| method == "PUT" && path == "/storage-pools/leaf")
        .expect("the mismatched pool is updated");
    assert_eq!(update.2.expect("a body")["config"]["source"], "/new/leaf");
    assert!(report.updated.iter().any(|entry| entry == "pool/leaf"));
}

#[tokio::test]
async fn a_refusal_reports_the_incus_reason() {
    let transport = Arc::new(
        FakeTransport::default().refusing_post("/storage-pools", "pool driver not supported"),
    );
    let desired = DesiredIncusConfig {
        pools: vec![PoolDefinition {
            name: "bad".to_owned(),
            driver: "nope".to_owned(),
            source: None,
            configuration: BTreeMap::new(),
        }],
        networks: Vec::new(),
        profiles: Vec::new(),
    };

    let error = provider(transport)
        .reconcile(&desired)
        .await
        .expect_err("refused");
    assert!(
        error.to_string().contains("pool driver not supported"),
        "{error}"
    );
}

#[test]
fn the_incus_provider_declares_reconcile_support() {
    let transport = Arc::new(FakeTransport::default());
    assert!(provider(transport).supports_reconcile());
}
