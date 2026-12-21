//! Firewall service tests: public-address propagation, bypass, and failure
//! handling.

use std::sync::Arc;

use app_firewall::FirewallService;
use domain_firewall::fakes::{InMemoryFirewallPlanRepository, InMemoryServerFirewallRepository};
use domain_firewall::{FirewallRule, PortRange, Protocol, RuleAction};
use domain_nodes::fakes::FakeNodeGateway;
use domain_servers::addresses::FakeAddressAllocator;
use domain_servers::fakes::InMemoryServerRepository;
use domain_servers::{
    Server, ServerAddressAllocator, ServerKind, ServerOwner, ServerRepository, ServerSpec,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};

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
    let gateway = Arc::new(FakeNodeGateway::answering_for(node));
    let addresses = Arc::new(FakeAddressAllocator::new());
    addresses
        .allocate(node, server_id, owner, false)
        .await
        .expect("an address");
    let service = FirewallService::new(
        Arc::new(InMemoryFirewallPlanRepository::default()),
        Arc::new(InMemoryServerFirewallRepository::default()),
        servers.clone(),
        gateway.clone(),
    )
    .with_addresses(addresses.clone());
    (service, servers, gateway, addresses, server_id)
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
    let (service, _servers, gateway, _addresses, server_id) = fixture().await;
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
    let (service, _servers, gateway, _addresses, server_id) = fixture().await;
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
    let (service, _servers, gateway, _addresses, server_id) = fixture().await;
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
    let (service, _servers, gateway, addresses, server_id) = fixture().await;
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
    let (service, _servers, gateway, addresses, server_id) = fixture().await;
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
