//! Service tests for DNS servers, zones, records, reverse zones, plans, and
//! forwarding, over the in-memory repositories and the local backend.

use std::sync::Arc;

use app_dns::{DnsService, LocalDnsBackend, NewDnsServer, NewForwarding, ReverseCipher};
use domain_networking::fakes::{
    InMemoryDnsServerRepository, InMemoryDnsZoneRepository, InMemoryDomainForwardingRepository,
    InMemoryIpPoolRepository,
};
use domain_networking::{
    DnsServerId, ForwardProtocol, IpPool, IpPoolId, IpPoolRepository, Ipv4Cidr, RecordType,
};
use domain_platform::ports::InMemoryDnsPlanRepository;
use domain_servers::fakes::InMemoryServerRepository;
use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository, ServerSpec};
use leaf_kernel::id::{NodeId, UserId};

fn service() -> (
    DnsService,
    Arc<InMemoryServerRepository>,
    Arc<InMemoryIpPoolRepository>,
) {
    let servers = Arc::new(InMemoryServerRepository::default());
    let pools = Arc::new(InMemoryIpPoolRepository::default());
    let service = DnsService::new(
        Arc::new(InMemoryDnsServerRepository::default()),
        Arc::new(InMemoryDnsZoneRepository::default()),
        Arc::new(InMemoryDomainForwardingRepository::default()),
        Arc::new(InMemoryDnsPlanRepository::default()),
        pools.clone(),
        servers.clone(),
        Arc::new(LocalDnsBackend::default()),
        Arc::new(ReverseCipher),
    );
    (service, servers, pools)
}

async fn register(service: &DnsService) -> DnsServerId {
    service
        .register_server(NewDnsServer {
            name: "pdns".to_owned(),
            address: "10.0.0.10".to_owned(),
            port: 3306,
            database: "pdns".to_owned(),
            username: "pdns".to_owned(),
            password: "secret".to_owned(),
        })
        .await
        .expect("registers")
        .id()
}

#[tokio::test]
async fn registering_a_dns_server_encrypts_the_password() {
    let (service, _, _) = service();
    let id = register(&service).await;
    let servers = service.list_servers().await.expect("lists");
    let server = servers
        .iter()
        .find(|server| server.id() == id)
        .expect("found");
    assert!(server.has_credentials());
    assert_ne!(server.password_ciphertext(), "secret");
    assert_eq!(server.address().to_string(), "10.0.0.10");
    assert_eq!(server.role().as_str(), "primary");
}

#[tokio::test]
async fn an_invalid_dns_server_address_is_rejected() {
    let (service, _, _) = service();
    let error = service
        .register_server(NewDnsServer {
            name: "pdns".to_owned(),
            address: "not-an-ip".to_owned(),
            port: 3306,
            database: "pdns".to_owned(),
            username: "pdns".to_owned(),
            password: "secret".to_owned(),
        })
        .await
        .expect_err("invalid address");
    assert!(matches!(
        error,
        leaf_kernel::error::DomainError::Validation { .. }
    ));
}

#[tokio::test]
async fn testing_a_dns_server_reports_reachability_and_authentication() {
    let (service, _, _) = service();
    let id = register(&service).await;
    let result = service.test_server(id).await.expect("probed");
    assert!(result.reachable);
    assert!(result.authenticated);
}

#[tokio::test]
async fn a_zone_starts_with_soa_and_ns_and_accepts_an_a_record() {
    let (service, _, _) = service();
    register(&service).await;
    let owner = UserId::new();
    let zone = service
        .create_zone("example.com".to_owned(), Some(owner), None)
        .await
        .expect("creates zone");
    assert_eq!(zone.domain(), "example.com");
    assert_eq!(zone.records().len(), 2);
    assert_eq!(zone.records()[0].kind(), RecordType::Soa);
    assert_eq!(zone.records()[1].kind(), RecordType::Ns);

    let zone = service
        .add_record(
            zone.id(),
            "www".to_owned(),
            RecordType::A,
            "203.0.113.10".to_owned(),
            Some(300),
            None,
        )
        .await
        .expect("adds record");
    assert!(
        zone.records()
            .iter()
            .any(|record| record.name() == "www" && record.kind() == RecordType::A)
    );
}

#[tokio::test]
async fn an_invalid_record_value_is_rejected() {
    let (service, _, _) = service();
    register(&service).await;
    let zone = service
        .create_zone("example.com".to_owned(), None, None)
        .await
        .expect("creates zone");
    let error = service
        .add_record(
            zone.id(),
            "www".to_owned(),
            RecordType::A,
            "not-an-ip".to_owned(),
            None,
            None,
        )
        .await
        .expect_err("invalid value");
    assert!(matches!(
        error,
        leaf_kernel::error::DomainError::Validation { .. }
    ));
}

#[tokio::test]
async fn a_dns_plan_caps_zones_and_requires_a_registered_server() {
    let (service, _, _) = service();
    let error = service
        .create_plan("small".to_owned(), 1, 10, 300)
        .await
        .expect_err("no server");
    assert!(matches!(
        error,
        leaf_kernel::error::DomainError::Conflict(_)
    ));

    register(&service).await;
    let plan = service
        .create_plan("small".to_owned(), 1, 10, 300)
        .await
        .expect("creates plan");
    assert_eq!(plan.max_zones(), 1);
    assert_eq!(plan.default_ttl(), 300);

    let owner = UserId::new();
    service
        .create_zone("one.example".to_owned(), Some(owner), Some(plan.id()))
        .await
        .expect("first zone");
    let error = service
        .create_zone("two.example".to_owned(), Some(owner), Some(plan.id()))
        .await
        .expect_err("cap reached");
    assert!(matches!(
        error,
        leaf_kernel::error::DomainError::Conflict(_)
    ));
}

#[tokio::test]
async fn enabling_reverse_dns_creates_a_reverse_zone_and_syncs_ptr() {
    let (service, _, pools) = service();
    register(&service).await;
    let mut pool = IpPool::new(
        IpPoolId::new(),
        "public".to_owned(),
        Ipv4Cidr::parse("203.0.113.0/24").expect("valid"),
        "203.0.113.1".parse().expect("valid"),
    )
    .expect("valid pool");
    pool.add_address(domain_networking::PoolIp::new(
        domain_networking::IpAddressId::new(),
        "203.0.113.10".parse().expect("valid"),
    ))
    .expect("address added");
    pools.create(&pool).await.expect("stored");

    let zone = service
        .enable_reverse_dns(pool.id(), 300)
        .await
        .expect("reverse zone");
    assert!(zone.is_reverse());
    assert_eq!(zone.domain(), "113.0.203.in-addr.arpa");

    let updated = service
        .set_ptr(
            pool.id(),
            "203.0.113.10".parse().expect("valid"),
            "host.example.com.".to_owned(),
        )
        .await
        .expect("sets ptr");
    let address = updated
        .find_address_by_value("203.0.113.10".parse().expect("valid"))
        .expect("address");
    assert_eq!(address.ptr(), Some("host.example.com."));

    let zones = service
        .list_zones(UserId::new(), true)
        .await
        .expect("zones");
    let reverse = zones
        .iter()
        .find(|zone| zone.is_reverse())
        .expect("reverse zone");
    assert!(
        reverse
            .records()
            .iter()
            .any(|record| record.kind() == RecordType::Ptr && record.value() == "host.example.com.")
    );
}

#[tokio::test]
async fn forwarding_a_domain_refuses_a_duplicate_and_can_be_removed() {
    let (service, servers, _) = service();
    let node = NodeId::new();
    let owner = UserId::new();
    let mut server = Server::new(
        leaf_kernel::id::ServerId::new(),
        ServerOwner::User(owner),
        node,
        "web".to_owned(),
        ServerKind::Vm,
        ServerSpec::builder()
            .cores(2)
            .memory_mb(1024)
            .disk_gb(10)
            .image("images:alpine/3.22")
            .build()
            .expect("valid spec"),
    )
    .expect("valid server");
    server.mark_running().expect("runs");
    servers.create(&server).await.expect("stored");

    let now: jiff::Timestamp = "2026-12-16T10:00:00Z".parse().expect("valid");
    let entry = service
        .add_forwarding(
            owner,
            false,
            NewForwarding {
                server_id: server.id(),
                domain: "app.example.com".to_owned(),
                protocol: ForwardProtocol::Https,
                port: 8443,
                target: "203.0.113.10".parse().expect("valid"),
            },
            now,
        )
        .await
        .expect("forwards");
    assert_eq!(entry.target_url(), "https://203.0.113.10:8443");

    let error = service
        .add_forwarding(
            owner,
            false,
            NewForwarding {
                server_id: server.id(),
                domain: "app.example.com".to_owned(),
                protocol: ForwardProtocol::Http,
                port: 8443,
                target: "203.0.113.10".parse().expect("valid"),
            },
            now,
        )
        .await
        .expect_err("duplicate");
    assert!(matches!(
        error,
        leaf_kernel::error::DomainError::Conflict(_)
    ));

    service
        .remove_forwarding(owner, false, entry.id())
        .await
        .expect("removes");
    assert_eq!(
        service
            .list_forwardings(owner, false)
            .await
            .expect("lists")
            .len(),
        0
    );
}

#[tokio::test]
async fn deleting_a_zone_removes_it() {
    let (service, _, _) = service();
    register(&service).await;
    let zone = service
        .create_zone("example.com".to_owned(), None, None)
        .await
        .expect("creates zone");
    service.delete_zone(zone.id()).await.expect("deletes");
    assert_eq!(
        service
            .list_zones(UserId::new(), true)
            .await
            .expect("lists")
            .len(),
        0
    );
}

#[tokio::test]
async fn removing_a_record_keeps_the_zone() {
    let (service, _, _) = service();
    register(&service).await;
    let zone = service
        .create_zone("example.com".to_owned(), None, None)
        .await
        .expect("creates zone");
    let zone = service
        .add_record(
            zone.id(),
            "www".to_owned(),
            RecordType::A,
            "203.0.113.10".to_owned(),
            None,
            None,
        )
        .await
        .expect("adds record");
    let record = zone
        .records()
        .iter()
        .find(|record| record.name() == "www")
        .expect("record")
        .id();
    let zone = service
        .remove_record(zone.id(), record)
        .await
        .expect("removes record");
    assert!(!zone.records().iter().any(|record| record.name() == "www"));
}

#[tokio::test]
async fn a_zone_cannot_be_created_without_a_dns_server() {
    let (service, _, _) = service();
    let error = service
        .create_zone("example.com".to_owned(), None, None)
        .await
        .expect_err("no server");
    assert!(matches!(
        error,
        leaf_kernel::error::DomainError::Conflict(_)
    ));
}

#[tokio::test]
async fn the_default_dns_backend_is_powerdns_and_local_is_opt_in() {
    use app_dns::select_backend;
    use domain_networking::DnsServer;

    let server = DnsServer::new(
        DnsServerId::new(),
        "pdns".to_owned(),
        "127.0.0.1",
        1,
        "pdns".to_owned(),
        "admin".to_owned(),
        "secret".to_owned(),
    )
    .expect("a valid server");

    let local = select_backend(Some("local"))
        .probe(&server, "secret")
        .await
        .expect("the local probe answers");
    assert!(local.detail.contains("local zone store"), "{local:?}");

    let production = select_backend(None)
        .probe(&server, "secret")
        .await
        .expect("the powerdns probe answers");
    assert!(
        !production.reachable,
        "production talks to PowerDNS, not memory: {production:?}"
    );
}
