use std::net::SocketAddr;
use std::time::Duration;

use agent_api::{
    ActionRequest, ActionResponse, ErrorCode, Operation, OperationHandle, OperationOutcome,
};
use leaf_agent::start_agent;
use leaf_config::AgentConfig;
use leaf_telemetry::LogBuffer;
use pki::CertificateAuthority;
use serde_json::{Value, json};
use tempfile::TempDir;

struct TestAgent {
    _dir: TempDir,
    ca_pem: String,
    panel_identity: String,
    addr: SocketAddr,
    running: leaf_agent::RunningAgent,
}

impl TestAgent {
    async fn start() -> Self {
        let dir = tempfile::tempdir().expect("a temporary pki directory");
        let ca = CertificateAuthority::init(dir.path()).expect("the test CA");
        ca.issue_panel_client_cert("panel").expect("the panel cert");
        ca.issue_node_cert("localhost").expect("the node cert");
        std::fs::rename(
            dir.path().join("localhost.pem"),
            dir.path().join("node.pem"),
        )
        .expect("the node certificate is named for the agent");
        std::fs::rename(
            dir.path().join("localhost-key.pem"),
            dir.path().join("node-key.pem"),
        )
        .expect("the node key is named for the agent");
        let ca_pem = ca.ca_pem().to_owned();
        let panel_identity = format!(
            "{}{}",
            std::fs::read_to_string(dir.path().join("panel.pem")).expect("the panel cert"),
            std::fs::read_to_string(dir.path().join("panel-key.pem")).expect("the panel key")
        );
        let config = AgentConfig {
            bind: "127.0.0.1:0".to_owned(),
            provider: "mock".to_owned(),
            pki_dir: dir.path().to_string_lossy().into_owned(),
            node_id: "localhost".to_owned(),
            ..AgentConfig::default()
        };
        let running = start_agent(config, LogBuffer::new(100))
            .await
            .expect("the mock agent starts");
        let addr = running.addr;
        Self {
            _dir: dir,
            ca_pem,
            panel_identity,
            addr,
            running,
        }
    }

    fn client(&self) -> reqwest::Client {
        reqwest::Client::builder()
            .add_root_certificate(
                reqwest::Certificate::from_pem(self.ca_pem.as_bytes()).expect("CA"),
            )
            .identity(
                reqwest::Identity::from_pem(self.panel_identity.as_bytes()).expect("identity"),
            )
            .resolve("localhost", self.addr)
            .build()
            .expect("the client")
    }

    async fn action(&self, action: &str, data: Value) -> ActionResponse {
        let response = self
            .client()
            .post(format!("https://localhost:{}/v1/actions", self.addr.port()))
            .json(&ActionRequest::new(action, data))
            .send()
            .await
            .expect("the request completes");
        assert_eq!(response.status(), 200);
        ActionResponse::from_json(&response.bytes().await.expect("body"))
            .expect("an action envelope")
    }
}

#[tokio::test]
async fn the_mock_agent_answers_the_readiness_probe() {
    let agent = TestAgent::start().await;

    let response = agent
        .client()
        .get(format!("https://localhost:{}/readyz", agent.addr.port()))
        .send()
        .await
        .expect("the request completes");

    assert_eq!(response.status(), 200);
    let body: Value = response.json().await.expect("json");
    assert_eq!(body["ready"], true);
    agent.running.shutdown().await.expect("clean shutdown");
}

#[tokio::test]
async fn the_mock_agent_runs_a_create_operation() {
    let agent = TestAgent::start().await;

    let answer = agent
        .action(
            "instance.create",
            json!({
                "server_id": "srv-1",
                "spec": {
                    "kind": "game",
                    "cores": 1,
                    "memory_mb": 512,
                    "disk_gb": 5,
                    "image": "pelican:vanilla",
                },
            }),
        )
        .await;
    let data = answer.into_result().expect("an operation handle");
    let id = serde_json::from_value::<OperationHandle>(data)
        .expect("an operation handle")
        .operation_id;

    let operation = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let answer = agent
                .action("node.operation", json!({ "operation_id": id }))
                .await;
            if let Ok(data) = answer.into_result() {
                let operation: Operation = serde_json::from_value(data).expect("an operation");
                if operation.outcome.is_some() {
                    return operation;
                }
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the create operation finishes");

    match operation.outcome.expect("an outcome") {
        OperationOutcome::Succeeded { data } => {
            let provider_id = data["provider_id"].as_str().expect("a provider id");
            assert!(provider_id.starts_with("mock-"), "{provider_id}");
        }
        OperationOutcome::Failed { error } => panic!("expected success, got {error:?}"),
    }
    agent.running.shutdown().await.expect("clean shutdown");
}

#[tokio::test]
async fn the_mock_agent_refuses_an_unknown_action() {
    let agent = TestAgent::start().await;

    let answer = agent.action("incus.nope", json!({})).await;
    let error = answer.action_error().expect("a failure");
    assert_eq!(error.code(), ErrorCode::UnknownAction);
    assert!(error.message().contains("incus.nope"), "{error:?}");
    agent.running.shutdown().await.expect("clean shutdown");
}
