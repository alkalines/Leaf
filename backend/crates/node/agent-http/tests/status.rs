mod common;

use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::sync::Arc;

use agent_api::{ErrorCode, StatusSnapshot};
use agent_core::firewall::{
    DynamicMapping, DynamicMappingRequest, InstanceFirewallProvider, InstanceFirewallState,
    InstanceFirewallTarget, PrivateNetwork,
};
use agent_core::network::FirewallRuleSpec;
use agent_core::status::{
    InstanceSnapshot, LocationSnapshot, PoolSnapshot, ProviderStatus, ServiceHealth, StatusProvider,
};
use agent_core::{InstanceKind, InstanceState, LocationKind, LocationPurpose};
use agent_http::ActionServer;
use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use serde_json::json;

struct FixedStatus {
    status: ProviderStatus,
}

#[async_trait]
impl StatusProvider for FixedStatus {
    fn supports_status(&self) -> bool {
        true
    }

    async fn snapshot(&self) -> Result<ProviderStatus, DomainError> {
        Ok(self.status.clone())
    }
}

struct StubFirewall {
    states: BTreeMap<String, InstanceFirewallState>,
    error: Option<DomainError>,
}

#[async_trait]
impl InstanceFirewallProvider for StubFirewall {
    async fn apply_rules(
        &self,
        _target: &InstanceFirewallTarget,
        _rules: &[FirewallRuleSpec],
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("apply"))
    }

    async fn bypass(&self, _provider_id: &str) -> Result<(), DomainError> {
        Err(DomainError::unsupported("bypass"))
    }

    async fn state(&self, provider_id: &str) -> Result<InstanceFirewallState, DomainError> {
        if let Some(error) = &self.error {
            return Err(error.clone());
        }
        self.states
            .get(provider_id)
            .cloned()
            .ok_or_else(|| DomainError::not_found("instance firewall"))
    }

    async fn add_mapping(
        &self,
        _provider_id: &str,
        _request: &DynamicMappingRequest,
    ) -> Result<DynamicMapping, DomainError> {
        Err(DomainError::unsupported("mapping"))
    }

    async fn remove_mapping(
        &self,
        _provider_id: &str,
        _protocol: &str,
        _public_port: u16,
    ) -> Result<(), DomainError> {
        Err(DomainError::unsupported("mapping"))
    }

    async fn remove_instance(&self, _provider_id: &str) -> Result<(), DomainError> {
        Ok(())
    }

    async fn find_instance(
        &self,
        _private_ip: Ipv4Addr,
    ) -> Result<Option<InstanceFirewallState>, DomainError> {
        Ok(None)
    }
}

fn server_with(
    status_providers: Vec<Arc<dyn StatusProvider>>,
    firewall: Option<Arc<dyn InstanceFirewallProvider>>,
) -> Arc<ActionServer> {
    let mut server = ActionServer::new(
        common::mock_registry(),
        common::identity(),
        Arc::new(common::empty_stats),
        Arc::new(common::TestSystem),
    );
    for provider in status_providers {
        server = server.with_status_provider(provider);
    }
    if let Some(firewall) = firewall {
        server = server.with_firewall(firewall);
    }
    Arc::new(server)
}

fn running_instance(provider_id: &str) -> InstanceSnapshot {
    InstanceSnapshot {
        provider_id: provider_id.to_owned(),
        kind: InstanceKind::Container,
        state: InstanceState::Running,
        uptime_seconds: 42,
        rx_bytes: 100,
        tx_bytes: 200,
        cpu_percent: Some(5.0),
        memory_used_mb: Some(64),
        memory_limit_mb: Some(512),
        disk_used_bytes: Some(1024),
    }
}

fn healthy_provider() -> ProviderStatus {
    ProviderStatus {
        service: ServiceHealth {
            service: "wings".to_owned(),
            healthy: true,
            version: Some("1.0".to_owned()),
            error: None,
        },
        instances: vec![running_instance("outside-1")],
        pools: vec![PoolSnapshot {
            name: "local".to_owned(),
            driver: "dir".to_owned(),
            source: Some("/data".to_owned()),
            total_bytes: Some(1_000),
            used_bytes: Some(400),
            free_bytes: Some(600),
            configuration: BTreeMap::new(),
        }],
        locations: vec![LocationSnapshot {
            name: "data".to_owned(),
            kind: LocationKind::Directory,
            path: Some("/data".to_owned()),
            source: None,
            purpose: LocationPurpose::GameData,
            pool_driver: None,
            total_bytes: Some(1_000),
            used_bytes: Some(400),
            free_bytes: Some(600),
        }],
    }
}

fn firewall_state(provider_id: &str) -> InstanceFirewallState {
    InstanceFirewallState {
        provider_id: provider_id.to_owned(),
        kind: InstanceKind::Container,
        public_ip: Some(Ipv4Addr::new(203, 0, 113, 10)),
        public_ipv6: None,
        public_ipv6_prefix: None,
        network: PrivateNetwork::for_instance(InstanceKind::Container, provider_id)
            .expect("a private network"),
        enabled: true,
        rules: vec![FirewallRuleSpec {
            action: "allow".to_owned(),
            protocol: "tcp".to_owned(),
            source: "0.0.0.0/0".to_owned(),
            destination: "0.0.0.0/0".to_owned(),
            ports: "22".to_owned(),
        }],
        mappings: vec![DynamicMapping {
            protocol: "tcp".to_owned(),
            public_port: 25565,
            private_port: 25565,
            description: "game".to_owned(),
            expires_at_unix_ms: 9_999_999_999_999,
        }],
        public_ports: vec![agent_core::PublicPort {
            protocol: "tcp".to_owned(),
            port: 25565,
        }],
    }
}

async fn snapshot(server: &Arc<ActionServer>) -> StatusSnapshot {
    let answer = common::call_action(server, "node.status", json!({})).await;
    let data = answer
        .into_result()
        .unwrap_or_else(|error| panic!("expected a snapshot, got {error:?}"));
    serde_json::from_value(data).expect("a status snapshot")
}

#[tokio::test]
async fn a_healthy_node_reports_its_instances_pools_locations_and_firewall() {
    let firewall = StubFirewall {
        states: BTreeMap::from([("outside-1".to_owned(), firewall_state("outside-1"))]),
        error: None,
    };
    let server = server_with(
        vec![Arc::new(FixedStatus {
            status: healthy_provider(),
        })],
        Some(Arc::new(firewall)),
    );

    let snapshot = snapshot(&server).await;

    assert_eq!(snapshot.node_id, "localhost");
    assert_ne!(snapshot.kinds.len(), 0);
    assert_eq!(snapshot.instances.len(), 1);
    let instance = &snapshot.instances[0];
    assert_eq!(instance.provider_id, "outside-1");
    assert_eq!(instance.state, agent_api::InstanceState::Running);
    assert_eq!(instance.uptime_seconds, 42);
    assert_eq!(instance.rx_bytes, 100);
    assert_eq!(instance.public_ports[0].port, 25565);
    assert_eq!(snapshot.pools[0].name, "local");
    assert_eq!(snapshot.locations[0].name, "data");
    assert_eq!(snapshot.services[0].service, "wings");
    assert!(snapshot.services[0].healthy);
    assert_eq!(snapshot.services[0].version.as_deref(), Some("1.0"));
    assert!(snapshot.firewall.available);
    assert!(snapshot.firewall.error.is_none());
    assert_eq!(snapshot.firewall.instances.len(), 1);
    let state = &snapshot.firewall.instances[0];
    assert_eq!(state.provider_id, "outside-1");
    assert_eq!(state.public_ip.as_deref(), Some("203.0.113.10"));
    assert_eq!(state.public_ports[0].port, 25565);
    assert_eq!(state.rules[0].ports, "22");
    assert_eq!(state.mappings[0].public_port, 25565);
    assert_eq!(state.mappings[0].expires_at_unix_ms, 9_999_999_999_999);
}

#[tokio::test]
async fn an_unreachable_service_is_reported_while_the_rest_of_the_node_answers() {
    let unhealthy = ProviderStatus {
        service: ServiceHealth {
            service: "incus".to_owned(),
            healthy: false,
            version: None,
            error: Some("incus socket unavailable".to_owned()),
        },
        ..ProviderStatus::default()
    };
    let server = server_with(
        vec![
            Arc::new(FixedStatus { status: unhealthy }),
            Arc::new(FixedStatus {
                status: healthy_provider(),
            }),
        ],
        None,
    );

    let snapshot = snapshot(&server).await;

    let incus = snapshot
        .services
        .iter()
        .find(|service| service.service == "incus")
        .expect("the incus health entry");
    assert!(!incus.healthy);
    assert!(
        incus
            .error
            .as_deref()
            .is_some_and(|error| error.contains("incus socket unavailable")),
        "{incus:?}"
    );
    assert_eq!(snapshot.instances.len(), 1);
    assert_eq!(snapshot.instances[0].provider_id, "outside-1");
}

#[tokio::test]
async fn an_instance_created_outside_the_panel_appears_in_the_snapshot() {
    let provider = ProviderStatus {
        service: ServiceHealth {
            service: "incus".to_owned(),
            healthy: true,
            version: None,
            error: None,
        },
        instances: vec![running_instance("hand-made-instance")],
        ..ProviderStatus::default()
    };
    let server = server_with(vec![Arc::new(FixedStatus { status: provider })], None);

    let snapshot = snapshot(&server).await;

    let instance = snapshot
        .instances
        .iter()
        .find(|instance| instance.provider_id == "hand-made-instance")
        .expect("the unmanaged instance");
    assert_eq!(instance.state, agent_api::InstanceState::Running);
    assert_eq!(instance.uptime_seconds, 42);
    assert_eq!(instance.tx_bytes, 200);
}

#[tokio::test]
async fn an_unavailable_firewall_is_reported_with_its_reason() {
    let firewall = StubFirewall {
        states: BTreeMap::new(),
        error: Some(DomainError::unavailable("nft is missing")),
    };
    let server = server_with(
        vec![Arc::new(FixedStatus {
            status: healthy_provider(),
        })],
        Some(Arc::new(firewall)),
    );

    let snapshot = snapshot(&server).await;

    assert!(!snapshot.firewall.available);
    let error = snapshot.firewall.error.expect("the firewall reason");
    assert_eq!(error.code(), ErrorCode::Unavailable);
    assert!(error.message().contains("nft is missing"), "{error:?}");
    assert_eq!(snapshot.instances.len(), 1);
}
