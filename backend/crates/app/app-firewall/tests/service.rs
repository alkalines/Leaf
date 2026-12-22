//! Firewall service tests: public-address propagation, bypass, and failure
//! handling.

use std::sync::Arc;

use app_firewall::FirewallService;
use domain_firewall::fakes::{InMemoryFirewallPlanRepository, InMemoryServerFirewallRepository};
use domain_firewall::{FirewallRule, PortRange, Protocol, RuleAction};
use domain_nodes::NodeRepository as _;
use domain_nodes::fakes::{FakeNodeGateway, InMemoryNodeRepository};
use domain_servers::addresses::FakeAddressAllocator;
use domain_servers::fakes::InMemoryServerRepository;
use domain_servers::{
    Server, ServerAddressAllocator, ServerKind, ServerOwner, ServerRepository, ServerSpec,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{AllocationId, NodeId, ServerId, UserId};

fn spec() -> ServerSpec {
    ServerSpec::builder()
        .cores(2)
        .memory_mb(1024)
        .disk_gb(10)
        .image("images:ubuntu/26.04")
        .build()
        .expect("a valid spec")
}

async fn fixture() -> (
    FirewallService,
    Arc<InMemoryServerRepository>,
    Arc<FakeNodeGateway>,
    Arc<FakeAddressAllocator>,
    ServerId,
    Arc<InMemoryNodeRepository>,
) {
    let node = NodeId::new();
    let owner = UserId::new();
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        node,
        "vm-1".to_owned(),
        ServerKind::Vm,
        spec(),
    )
    .expect("a valid server");
    server.set_provider_id(Some("vm-provider-1".to_owned()));
    server.mark_running().expect("running");
    let server_id = server.id();
    let servers = Arc::new(InMemoryServerRepository::default());
    servers.create(&server).await.expect("stored");
    let allocation = domain_servers::Allocation::new(
        AllocationId::new(),
        node,
        "198.51.100.10".parse().expect("a valid address"),
        25565,
    );
    servers
        .create_allocation(&allocation)
        .await
        .expect("allocation stored");
    servers
        .bind_allocation(allocation.id(), server_id)
        .await
        .expect("allocation bound");
    let gateway = Arc::new(FakeNodeGateway::answering_for(node));
    let addresses = Arc::new(FakeAddressAllocator::new());
    addresses
        .allocate(node, server_id, owner, false)
        .await
        .expect("an address");
    let nodes = Arc::new(InMemoryNodeRepository::default());
    nodes
        .create(
            &domain_nodes::Node::new(
                node,
                "node-a".to_owned(),
                "10.0.0.5".to_owned(),
                7171,
                "rack-a".to_owned(),
                domain_nodes::NodeStatus::Online,
            )
            .expect("a valid node"),
        )
        .await
        .expect("node stored");
    let service = FirewallService::new(
        Arc::new(InMemoryFirewallPlanRepository::default()),
        Arc::new(InMemoryServerFirewallRepository::default()),
        servers.clone(),
        nodes.clone(),
        gateway.clone(),
    )
    .with_addresses(addresses.clone());
    (service, servers, gateway, addresses, server_id, nodes)
}

fn allow_rdp() -> FirewallRule {
    FirewallRule::new(
        RuleAction::Allow,
        Protocol::Tcp,
        "0.0.0.0/0".to_owned(),
        "0.0.0.0/0".to_owned(),
        PortRange::single(3389).expect("a port"),
    )
    .expect("a valid rule")
}

#[tokio::test]
async fn replacing_rules_sends_kind_and_public_address() {
    let (service, _servers, gateway, _addresses, server_id, _nodes) = fixture().await;
    let firewall = service
        .set_server_rules(server_id, vec![allow_rdp()])
        .await
        .expect("rules applied");

    assert_eq!(firewall.rules().len(), 1);
    let calls = gateway.firewall_calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "vm-provider-1");
    assert_eq!(calls[0].1.kind, "vm");
    assert_eq!(calls[0].1.public_ip.as_deref(), Some("198.51.100.10"));
    assert_eq!(calls[0].2.len(), 1);
    assert_eq!(calls[0].2[0].ports, "3389");
}

#[tokio::test]
async fn disabling_clears_rules_and_enters_bypass() {
    let (service, _servers, gateway, _addresses, server_id, _nodes) = fixture().await;
    service
        .set_server_rules(server_id, vec![allow_rdp()])
        .await
        .expect("rules applied");

    service
        .remove_from_server(server_id)
        .await
        .expect("firewall disabled");
    let firewall = service.server_firewall(server_id).await.expect("state");
    assert_eq!(firewall.rules(), []);
    assert_eq!(
        gateway.firewall_removals(),
        vec!["vm-provider-1".to_owned()]
    );
}

#[tokio::test]
async fn node_failure_does_not_save_rules_as_applied() {
    let (service, _servers, gateway, _addresses, server_id, _nodes) = fixture().await;
    gateway.refuse("node down");
    let error = service
        .set_server_rules(server_id, vec![allow_rdp()])
        .await
        .expect_err("node unavailable");
    assert!(matches!(error, DomainError::Unavailable(_)), "{error}");
    let firewall = service.server_firewall(server_id).await.expect("state");
    assert_eq!(firewall.rules(), []);
}

#[tokio::test]
async fn firewall_uses_the_primary_ipv4_address() {
    let (service, _servers, gateway, addresses, server_id, _nodes) = fixture().await;
    addresses
        .allocate(NodeId::new(), server_id, UserId::new(), true)
        .await
        .expect("an IPv6 address");
    service
        .set_server_rules(server_id, vec![allow_rdp()])
        .await
        .expect("rules applied");
    let calls = gateway.firewall_calls();
    assert_eq!(calls[0].1.public_ip.as_deref(), Some("198.51.100.10"));
    assert_eq!(calls[0].1.public_ipv6.as_deref(), Some("2001:db8::10"));
    assert_eq!(calls[0].1.public_ipv6_prefix, None);
}

#[tokio::test]
async fn firewall_carries_the_delegated_ipv6_router_prefix() {
    let (service, _servers, gateway, addresses, server_id, _nodes) = fixture().await;
    addresses.set_router_prefix(server_id, "2001:db8:1:2::/64");
    service
        .set_server_rules(server_id, vec![allow_rdp()])
        .await
        .expect("rules applied");
    let calls = gateway.firewall_calls();
    assert_eq!(calls[0].1.public_ip.as_deref(), Some("198.51.100.10"));
    assert_eq!(calls[0].1.public_ipv6, None);
    assert_eq!(
        calls[0].1.public_ipv6_prefix.as_deref(),
        Some("2001:db8:1:2::/64")
    );
}

#[tokio::test]
async fn node_refusal_is_recorded_without_saving_rules() {
    let (service, _servers, gateway, _addresses, server_id, _nodes) = fixture().await;
    gateway.refuse("node rejected the rule set");
    let error = service
        .set_server_rules(server_id, vec![allow_rdp()])
        .await
        .expect_err("the node refused");
    assert!(matches!(error, DomainError::Unavailable(_)), "{error}");
    let firewall = service.server_firewall(server_id).await.expect("state");
    assert_eq!(firewall.rules(), []);
    assert!(
        firewall
            .refusal()
            .is_some_and(|reason| reason.contains("node rejected the rule set")),
        "{:?}",
        firewall.refusal()
    );
}

#[tokio::test]
async fn reported_firewall_state_comes_from_the_node_snapshot() {
    let (service, _servers, _gateway, _addresses, server_id, nodes) = fixture().await;
    let mut node = nodes.list().await.expect("lists")[0].clone();
    node.record_snapshot(domain_nodes::StatusSnapshot {
        firewall: domain_nodes::FirewallStatus {
            available: true,
            error: None,
            instances: vec![domain_nodes::InstanceFirewallState {
                provider_id: "vm-provider-1".to_owned(),
                kind: "vm".to_owned(),
                public_ip: Some("198.51.100.10".to_owned()),
                public_ipv6: None,
                public_ipv6_prefix: None,
                private_cidr: "10.100.0.0/24".to_owned(),
                private_ip: "10.100.0.2".to_owned(),
                private_cidr_v6: None,
                private_ip_v6: None,
                enabled: true,
                public_ports: vec![domain_nodes::PublicPort {
                    protocol: "tcp".to_owned(),
                    port: 25565,
                }],
                rules: vec![domain_nodes::gateway::FirewallRuleSpec {
                    action: "allow".to_owned(),
                    protocol: "tcp".to_owned(),
                    source: "0.0.0.0/0".to_owned(),
                    destination: "0.0.0.0/0".to_owned(),
                    ports: "25565".to_owned(),
                }],
                mappings: Vec::new(),
            }],
        },
        ..domain_nodes::StatusSnapshot::default()
    });
    nodes.update(&node).await.expect("node updated");

    let state = service
        .server_firewall_state(server_id)
        .await
        .expect("state");
    let reported = state.reported.expect("the node reported the instance");
    assert!(reported.enabled);
    assert_eq!(reported.public_ports[0].port, 25565);
    assert_eq!(reported.rules[0].ports, "25565");
}

#[tokio::test]
async fn firewall_sends_the_allocations_as_public_ports_and_reapplies_after_changes() {
    let (service, servers, gateway, _addresses, server_id, _nodes) = fixture().await;
    service
        .set_server_rules(server_id, vec![allow_rdp()])
        .await
        .expect("rules applied");
    let calls = gateway.firewall_calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(public_port_numbers(&calls[0].1.public_ports), vec![25565]);

    let server = servers
        .find_by_id(server_id)
        .await
        .expect("lookup")
        .expect("present");
    let added = domain_servers::Allocation::new(
        AllocationId::new(),
        server.node_id(),
        "198.51.100.10".parse().expect("a valid address"),
        25566,
    );
    servers
        .create_allocation(&added)
        .await
        .expect("allocation stored");
    servers
        .bind_allocation(added.id(), server_id)
        .await
        .expect("allocation bound");
    service.reapply(server_id).await.expect("reapplied");
    let calls = gateway.firewall_calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        public_port_numbers(&calls[1].1.public_ports),
        vec![25565, 25566]
    );

    servers
        .release_allocation(added.id())
        .await
        .expect("allocation released");
    service.reapply(server_id).await.expect("reapplied");
    let calls = gateway.firewall_calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(public_port_numbers(&calls[2].1.public_ports), vec![25565]);
}

fn public_port_numbers(ports: &[domain_nodes::PublicPort]) -> Vec<u16> {
    ports.iter().map(|port| port.port).collect()
}
