//! The `InstanceProvider` contract over Incus, with a fake transport.
//!
//! The fake stands in for the daemon, so the contract proves the provider's own
//! behavior: naming, the create/start/stop/delete flow, and the state it reports.
//! The real socket is exercised on the node, not here.

use std::sync::{Arc, Mutex};

use agent_core::kind::InstanceKind;
use agent_core::provider::{ExternalId, InstanceProvider, run_contract};
use agent_core::state::InstanceState;
use async_trait::async_trait;
use provider_incus::{
    IncusApi, IncusCreateRequest, IncusError, IncusInstance, IncusOperation, IncusProvider,
    IncusStatus, IncusTransport, IncusWebSocket,
};
type NetworkRequest = (String, String, Option<serde_json::Value>);

/// A daemon that keeps instances in a map, like Incus does.
#[derive(Clone, Default)]
struct FakeIncus {
    instances: Arc<Mutex<Vec<IncusInstance>>>,
    created: Arc<Mutex<Vec<IncusCreateRequest>>>,
    networks: Arc<Mutex<Vec<NetworkRequest>>>,
}

impl FakeIncus {
    fn find(&self, name: &str) -> Option<IncusInstance> {
        self.instances
            .lock()
            .expect("not poisoned")
            .iter()
            .find(|instance| instance.name == name)
            .cloned()
    }

    fn set(&self, name: &str, status: IncusStatus) {
        let mut instances = self.instances.lock().expect("not poisoned");

        match instances.iter_mut().find(|instance| instance.name == name) {
            Some(instance) => instance.status = status,
            None => instances.push(IncusInstance {
                name: name.to_owned(),
                status,
            }),
        }
    }
}

#[async_trait]
impl IncusTransport for FakeIncus {
    async fn create(&self, request: &IncusCreateRequest) -> Result<IncusOperation, IncusError> {
        self.created
            .lock()
            .expect("not poisoned")
            .push(request.clone());
        self.set(&request.name, IncusStatus::Stopped);

        Ok(IncusOperation {
            id: "op-create".to_owned(),
        })
    }

    async fn wait(&self, _operation: &str) -> Result<(), IncusError> {
        Ok(())
    }

    async fn get(&self, name: &str) -> Result<IncusInstance, IncusError> {
        self.find(name).ok_or(IncusError::Refused {
            status: 404,
            detail: "no such instance".to_owned(),
        })
    }

    async fn set_state(&self, name: &str, action: &str) -> Result<IncusOperation, IncusError> {
        if self.find(name).is_none() {
            return Err(IncusError::Refused {
                status: 404,
                detail: "no such instance".to_owned(),
            });
        }

        let status = if action == "stop" {
            IncusStatus::Stopped
        } else {
            IncusStatus::Running
        };
        self.set(name, status);

        Ok(IncusOperation {
            id: format!("op-{action}"),
        })
    }

    async fn delete(&self, name: &str) -> Result<IncusOperation, IncusError> {
        if self.find(name).is_none() {
            return Err(IncusError::Refused {
                status: 404,
                detail: "no such instance".to_owned(),
            });
        }
        self.instances
            .lock()
            .expect("not poisoned")
            .retain(|instance| instance.name != name);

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
        if method == "PUT" && path.ends_with("/state") {
            let name = path
                .trim_start_matches("/instances/")
                .trim_end_matches("/state");
            let action = body
                .as_ref()
                .and_then(|body| body.get("action"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("start");
            self.set_state(name, action).await?;
            return Ok(serde_json::json!({}));
        }
        if method == "GET" && path.starts_with("/instances/") && path.ends_with("/state") {
            return Ok(serde_json::json!({
                "metadata": {
                    "status": "Running",
                    "cpu": { "usage": 1_000_000_000u64 },
                    "memory": { "usage": 268_435_456u64, "total": 1_073_741_824u64 },
                    "disk": { "root": { "usage": 1_073_741_824u64 } },
                    "network": {
                        "eth0": {
                            "addresses": [{ "family": "inet", "address": "10.210.0.10", "scope": "global" }],
                            "counters": { "bytes_received": 100, "bytes_sent": 200 }
                        }
                    }
                }
            }));
        }
        if method == "GET" && path.starts_with("/instances/") {
            return Ok(serde_json::json!({
                "metadata": {
                    "status": "Running",
                    "config": { "limits.memory": "1024MiB" },
                }
            }));
        }
        if method == "POST" && path == "/networks" {
            self.networks.lock().expect("not poisoned").push((
                method.to_owned(),
                path.to_owned(),
                body,
            ));
            return Ok(serde_json::json!({ "metadata": {} }));
        }
        if method == "DELETE" && path.starts_with("/networks/") {
            self.networks.lock().expect("not poisoned").push((
                method.to_owned(),
                path.to_owned(),
                body,
            ));
            return Ok(serde_json::json!({ "metadata": {} }));
        }
        if method == "POST" && path.ends_with("/console") {
            return Ok(serde_json::json!({
                "operation": "/1.0/operations/op-console",
                "metadata": {
                    "class": "websocket",
                    "metadata": {
                        "fds": { "0": "data-secret", "control": "control-secret" }
                    }
                }
            }));
        }

        Err(IncusError::Refused {
            status: 501,
            detail: "the fake does not serve this operation".to_owned(),
        })
    }

    async fn websocket(&self, _path: &str) -> Result<IncusWebSocket, IncusError> {
        let (input, mut input_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(8);
        let (output, output_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(8);
        tokio::spawn(async move {
            while let Some(bytes) = input_rx.recv().await {
                let text = String::from_utf8_lossy(&bytes).replace('\n', "\r\n");
                if output.send(text.into_bytes()).await.is_err() {
                    break;
                }
            }
        });
        Ok(IncusWebSocket {
            input,
            output: Box::pin(futures::stream::unfold(
                output_rx,
                |mut receiver| async move { receiver.recv().await.map(|bytes| (bytes, receiver)) },
            )),
        })
    }
}

#[tokio::test]
async fn the_contract_holds_for_a_container() {
    let fake = FakeIncus::default();
    let provider = IncusProvider::new(Arc::new(IncusApi::new(
        Arc::new(fake) as Arc<dyn IncusTransport>
    )));

    run_contract(
        move || Arc::new(provider.clone()) as Arc<dyn InstanceProvider>,
        InstanceKind::Container,
    )
    .await;
}

#[tokio::test]
async fn the_contract_holds_for_a_virtual_machine() {
    let fake = FakeIncus::default();
    let provider = IncusProvider::new(Arc::new(IncusApi::new(
        Arc::new(fake) as Arc<dyn IncusTransport>
    )));

    run_contract(
        move || Arc::new(provider.clone()) as Arc<dyn InstanceProvider>,
        InstanceKind::Vm,
    )
    .await;
}

#[tokio::test]
async fn a_container_is_created_under_the_panels_prefix() {
    let fake = FakeIncus::default();
    let provider = IncusProvider::new(Arc::new(IncusApi::new(
        Arc::new(fake.clone()) as Arc<dyn IncusTransport>
    )));

    let id = provider
        .create(
            agent_core::provider::spec(InstanceKind::Container),
            Box::new(agent_core::provider::RecordingSink::default()),
        )
        .await
        .expect("created");

    let created = fake.created.lock().expect("not poisoned").clone();
    assert_eq!(created[0].name, format!("leaf-{}", id.as_str()));
    assert_eq!(created[0].kind, "container");
    assert_eq!(
        provider.status(&id).await.expect("created"),
        InstanceState::Running
    );
}

#[tokio::test]
async fn an_instance_gets_its_own_network_and_removes_it() {
    let fake = FakeIncus::default();
    let provider = IncusProvider::new(Arc::new(IncusApi::new(
        Arc::new(fake.clone()) as Arc<dyn IncusTransport>
    )));

    let id = provider
        .create(
            agent_core::provider::spec(InstanceKind::Vm),
            Box::new(agent_core::provider::RecordingSink::default()),
        )
        .await
        .expect("created");

    let created = fake.created.lock().expect("not poisoned").clone();
    let network = created[0]
        .network
        .clone()
        .expect("the instance attaches to a network");
    assert!(network.starts_with("leaf-"));
    let networks = fake.networks.lock().expect("not poisoned").clone();
    let (_, _, body) = networks
        .iter()
        .find(|(method, _, _)| method == "POST")
        .expect("the network was created");
    let body = body.as_ref().expect("a body");
    assert_eq!(body["type"], "bridge");
    assert_eq!(body["config"]["ipv4.nat"], "false");
    assert!(
        body["config"]["ipv4.address"]
            .as_str()
            .is_some_and(|address| address.starts_with("10.100."))
    );
    assert!(
        body["config"]["ipv4.dhcp.ranges"]
            .as_str()
            .is_some_and(|range| range.ends_with("-10.100.") || range.contains(".2-10.100."))
    );
    assert_eq!(body["config"]["ipv6.nat"], "false");
    assert_eq!(body["config"]["ipv6.dhcp"], "true");
    assert_eq!(body["config"]["ipv6.dhcp.stateful"], "true");
    assert!(
        body["config"]["ipv6.address"]
            .as_str()
            .is_some_and(|address| address.starts_with("fd64:") && address.ends_with("/64"))
    );
    assert!(
        body["config"]["ipv6.dhcp.ranges"]
            .as_str()
            .is_some_and(|range| range.starts_with("fd64:") && range.contains("-fd64:"))
    );

    provider.delete(&id).await.expect("deleted");
    let networks = fake.networks.lock().expect("not poisoned").clone();
    assert!(networks.iter().any(|(method, path, _)| {
        method == "DELETE" && path == &format!("/networks/{network}")
    }));
}

#[tokio::test]
async fn a_game_server_is_refused() {
    let fake = FakeIncus::default();
    let provider = IncusProvider::new(Arc::new(IncusApi::new(
        Arc::new(fake) as Arc<dyn IncusTransport>
    )));

    let error = provider
        .create(
            agent_core::provider::spec(InstanceKind::Game),
            Box::new(agent_core::provider::RecordingSink::default()),
        )
        .await
        .expect_err("incus hosts no game servers");

    assert!(matches!(
        error,
        leaf_kernel::error::DomainError::Validation { .. }
    ));
}

#[tokio::test]
async fn an_unknown_instance_is_a_not_found() {
    let fake = FakeIncus::default();
    let provider = IncusProvider::new(Arc::new(IncusApi::new(
        Arc::new(fake) as Arc<dyn IncusTransport>
    )));

    let error = provider
        .status(&ExternalId::new("nothing"))
        .await
        .expect_err("never created");

    assert!(matches!(
        error,
        leaf_kernel::error::DomainError::NotFound { .. }
    ));
}
