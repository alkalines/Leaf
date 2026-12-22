mod common;

use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::sync::Arc;

use agent_api::{ActionResponse, ErrorCode};
use agent_core::firewall::{
    DynamicMapping, DynamicMappingRequest, InstanceFirewallProvider, InstanceFirewallState,
    InstanceFirewallTarget,
};
use agent_core::network::FirewallRuleSpec;
use agent_core::provider::RecordingSink;
use agent_core::{
    InstanceKind, InstanceProvider, InstanceSpec, MockInstanceFirewall, ProviderRegistry,
};
use agent_http::ActionServer;
use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use serde_json::{Value, json};

fn server_with(
    registry: Arc<ProviderRegistry>,
    firewall: Option<Arc<dyn InstanceFirewallProvider>>,
) -> Arc<ActionServer> {
    let mut server = ActionServer::new(
        registry,
        common::identity(),
        Arc::new(common::empty_stats),
        Arc::new(common::TestSystem),
    );
    if let Some(firewall) = firewall {
        server = server.with_firewall(firewall);
    }
    Arc::new(server)
}

fn data(response: ActionResponse) -> Value {
    response
        .into_result()
        .unwrap_or_else(|error| panic!("expected success, got {error:?}"))
}

async fn create_game(provider: &agent_core::MockProvider) -> String {
    let spec = InstanceSpec::new(
        InstanceKind::Game,
        1,
        512,
        5,
        "pelican:vanilla",
        BTreeMap::new(),
    )
    .expect("a valid spec");
    let id = provider
        .create(spec, Box::new(RecordingSink::default()))
        .await
        .expect("the mock creates the instance");
    id.as_str().to_owned()
}

#[tokio::test]
async fn the_node_namespace_answers_node_info() {
    let server = common::mock_server();

    let answer = data(common::call_action(&server, "node.info", json!({})).await);

    assert_eq!(answer["node_id"], "localhost");
    assert!(
        answer["kinds"]
            .as_array()
            .is_some_and(|kinds| !kinds.is_empty())
    );
}

#[tokio::test]
async fn the_instance_namespace_answers_vnc_keymaps() {
    let server = common::mock_server();

    let answer = data(common::call_action(&server, "instance.list_vnc_keymaps", json!({})).await);

    let keymaps = answer["keymaps"].as_array().expect("keymaps");
    assert!(keymaps.iter().any(|keymap| keymap == "en-us"), "{answer}");
}

#[tokio::test]
async fn the_wings_namespace_answers_server_state() {
    let (registry, provider) = common::mock_registry_with_provider();
    let server = server_with(registry, None);
    let id = create_game(&provider).await;

    let answer = data(
        common::call_action(&server, "wings.server_state", json!({ "provider_id": id })).await,
    );

    assert_eq!(answer["provider_id"], id);
    assert_eq!(answer["state"], "running");
}

#[tokio::test]
async fn the_incus_namespace_answers_pool_list() {
    let server = common::mock_server();

    let answer = data(common::call_action(&server, "incus.pool_list", json!({})).await);

    assert!(
        answer["pools"]
            .as_array()
            .is_some_and(|pools| !pools.is_empty())
    );
}

#[tokio::test]
async fn the_storage_namespace_answers_list_pools() {
    let server = common::mock_server();

    let answer = data(common::call_action(&server, "storage.list_pools", json!({})).await);

    assert!(
        answer["pools"]
            .as_array()
            .is_some_and(|pools| !pools.is_empty())
    );
}

#[tokio::test]
async fn the_firewall_namespace_applies_and_reads_state() {
    let (registry, _provider) = common::mock_registry_with_provider();
    let server = server_with(registry, Some(Arc::new(MockInstanceFirewall::default())));

    data(
        common::call_action(
            &server,
            "firewall.apply",
            json!({
                "provider_id": "game-1",
                "kind": "game",
                "public_ip": "203.0.113.10",
                "public_ports": [{ "protocol": "tcp", "port": 25565 }],
                "rules": [],
            }),
        )
        .await,
    );

    let answer = data(
        common::call_action(&server, "firewall.get", json!({ "provider_id": "game-1" })).await,
    );

    assert_eq!(answer["public_ip"], "203.0.113.10");
    assert_eq!(answer["public_ports"][0]["port"], 25565);
    assert_eq!(answer["enabled"], true);
}

#[tokio::test]
async fn the_media_namespace_lists_templates() {
    let server = common::mock_server();

    let answer =
        data(common::call_action(&server, "media.list", json!({ "kind": "template" })).await);

    let entries = answer["entries"].as_array().expect("entries");
    assert!(
        entries.iter().any(|entry| entry["id"] == "mock-template"),
        "{answer}"
    );
}

#[tokio::test]
async fn errors_map_to_their_machine_readable_codes() {
    let (registry, provider) = common::mock_registry_with_provider();
    let server = server_with(registry, None);

    let not_found = common::call_action(
        &server,
        "instance.state",
        json!({ "provider_id": "missing" }),
    )
    .await
    .action_error()
    .expect("a failure")
    .code();
    assert_eq!(not_found, ErrorCode::NotFound);

    let validation = common::call_action(
        &server,
        "instance.create",
        json!({
            "server_id": "srv-1",
            "spec": {
                "kind": "game",
                "cores": 0,
                "memory_mb": 512,
                "disk_gb": 5,
                "image": "pelican:vanilla",
            },
        }),
    )
    .await
    .action_error()
    .expect("a failure")
    .code();
    assert_eq!(validation, ErrorCode::Validation);

    let id = create_game(&provider).await;
    data(
        common::call_action(
            &server,
            "instance.power",
            json!({ "provider_id": id, "action": "stop" }),
        )
        .await,
    );
    let conflict = common::call_action(
        &server,
        "instance.power",
        json!({ "provider_id": id, "action": "stop" }),
    )
    .await
    .action_error()
    .expect("a failure")
    .code();
    assert_eq!(conflict, ErrorCode::Conflict);

    let unsupported = common::call_action(
        &server,
        "incus.pool_create",
        json!({
            "name": "fast",
            "driver": "dir",
            "source": { "kind": "directory", "path": "/data/fast" },
        }),
    )
    .await
    .action_error()
    .expect("a failure")
    .code();
    assert_eq!(unsupported, ErrorCode::Unsupported);

    let failing = server_with(common::mock_registry(), Some(Arc::new(FailingFirewall)));
    let answer =
        common::call_action(&failing, "firewall.get", json!({ "provider_id": "game-1" })).await;
    let unavailable = answer.action_error().expect("a failure");
    assert_eq!(unavailable.code(), ErrorCode::Unavailable);
    assert!(
        unavailable.message().contains("nft is missing"),
        "{unavailable:?}"
    );
}

struct FailingFirewall;

#[async_trait]
impl InstanceFirewallProvider for FailingFirewall {
    async fn apply_rules(
        &self,
        _target: &InstanceFirewallTarget,
        _rules: &[FirewallRuleSpec],
    ) -> Result<(), DomainError> {
        Err(DomainError::unavailable("nft is missing"))
    }

    async fn bypass(&self, _provider_id: &str) -> Result<(), DomainError> {
        Err(DomainError::unavailable("nft is missing"))
    }

    async fn state(&self, _provider_id: &str) -> Result<InstanceFirewallState, DomainError> {
        Err(DomainError::unavailable("nft is missing"))
    }

    async fn add_mapping(
        &self,
        _provider_id: &str,
        _request: &DynamicMappingRequest,
    ) -> Result<DynamicMapping, DomainError> {
        Err(DomainError::unavailable("nft is missing"))
    }

    async fn remove_mapping(
        &self,
        _provider_id: &str,
        _protocol: &str,
        _public_port: u16,
    ) -> Result<(), DomainError> {
        Err(DomainError::unavailable("nft is missing"))
    }

    async fn remove_instance(&self, _provider_id: &str) -> Result<(), DomainError> {
        Err(DomainError::unavailable("nft is missing"))
    }

    async fn find_instance(
        &self,
        _private_ip: Ipv4Addr,
    ) -> Result<Option<InstanceFirewallState>, DomainError> {
        Err(DomainError::unavailable("nft is missing"))
    }
}
