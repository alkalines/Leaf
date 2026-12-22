mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use agent_api::ErrorCode;
use agent_http::{ActionServer, GamePortOwnership};
use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use serde_json::json;

struct FakeGamePorts {
    bindings: AtomicBool,
    recreates: AtomicUsize,
}

impl FakeGamePorts {
    fn with_bindings() -> Self {
        Self {
            bindings: AtomicBool::new(true),
            recreates: AtomicUsize::new(0),
        }
    }
}

#[async_trait]
impl GamePortOwnership for FakeGamePorts {
    async fn needs_recreate(&self, _provider_id: &str) -> Result<bool, DomainError> {
        Ok(self.bindings.load(Ordering::SeqCst))
    }

    async fn recreate(&self, _provider_id: &str) -> Result<(), DomainError> {
        self.recreates.fetch_add(1, Ordering::SeqCst);
        self.bindings.store(false, Ordering::SeqCst);
        Ok(())
    }
}

fn server(game_ports: Option<Arc<FakeGamePorts>>) -> Arc<ActionServer> {
    let mut server = ActionServer::new(
        common::mock_registry(),
        common::identity(),
        Arc::new(common::empty_stats),
        Arc::new(common::TestSystem),
    );
    if let Some(game_ports) = game_ports {
        server = server.with_game_ports(game_ports);
    }
    Arc::new(server)
}

#[tokio::test]
async fn a_container_not_yet_recreated_is_reported_and_then_recreated() {
    let ports = Arc::new(FakeGamePorts::with_bindings());
    let server = server(Some(Arc::clone(&ports)));

    let before = common::call_action(
        &server,
        "wings.recreate_needed",
        json!({ "provider_id": "game-1" }),
    )
    .await
    .into_result()
    .expect("the report");
    assert_eq!(before["provider_id"], "game-1");
    assert_eq!(before["needs_recreate"], true);

    let recreated = common::call_action(
        &server,
        "wings.recreate_server",
        json!({ "provider_id": "game-1" }),
    )
    .await
    .into_result()
    .expect("the recreate");
    assert_eq!(recreated["needs_recreate"], false);
    assert_eq!(ports.recreates.load(Ordering::SeqCst), 1);

    let after = common::call_action(
        &server,
        "wings.recreate_needed",
        json!({ "provider_id": "game-1" }),
    )
    .await
    .into_result()
    .expect("the report");
    assert_eq!(after["needs_recreate"], false);
}

#[tokio::test]
async fn recreation_is_unsupported_without_a_game_port_adapter() {
    let server = server(None);
    let answer = common::call_action(
        &server,
        "wings.recreate_needed",
        json!({ "provider_id": "game-1" }),
    )
    .await;
    assert_eq!(
        answer.action_error().expect("a failure").code(),
        ErrorCode::Unsupported
    );
}
