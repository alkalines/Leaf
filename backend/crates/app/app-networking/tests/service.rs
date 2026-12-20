//! Networking use cases: plan features gate VPC attachments and bandwidth
//! overuse renders its template.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use app_networking::{NetworkingService, NewIpPool, NewIpv6Subnet, UpdateIpPool, UpdateIpv6Subnet};
use app_notifications::NotificationService;
use domain_audit::{
    AuditContract, AuditEntry, AuditEvent, AuditOutcome, AuditQuery, AuditScope, SubjectType,
};
use domain_networking::fakes::{
    InMemoryIpPoolRepository, InMemoryIpv6SubnetRepository, InMemoryNetworkOperationsRepository,
    InMemorySecurityGroupRepository, InMemoryVpcRepository,
};
use domain_networking::{
    Ipv6Mode, Ipv6Subnet, NodeGroupId as NetworkingNodeGroupId, ServerGroupId,
};
use domain_nodes::fakes::FakeNodeGateway;
use domain_notifications::fakes::{
    InMemoryNotificationPreferenceRepository, InMemoryNotificationSettings,
};
use domain_platform::ports::{
    InMemoryEmailTemplateRepository, InMemoryNodeGroupRepository, InMemoryVpsPlanRepository,
};
use domain_platform::{
    EmailTemplate, EmailTemplateId, EmailTemplateKind, EmailTemplateRepository as _, NodeGroup,
    NodeGroupId, NodeGroupRepository as _, PlanFeatures, PlanResources, VpsPlan, VpsPlanId,
    VpsPlanRepository as _,
};
use domain_servers::fakes::InMemoryServerRepository;
use domain_servers::spec::ServerSpec;
use domain_servers::{
    Allocation, BandwidthLimitGb, Server, ServerAddressAllocator, ServerKind, ServerOwner,
    ServerRepository as _,
};
use domain_users::fakes::InMemoryUserRepository;
use domain_users::{PasswordHash, User, UserRepository as _};
use leaf_kernel::error::DomainError;
use leaf_kernel::fakes::RecordingMailer;
use leaf_kernel::id::{AllocationId, NodeId, OrganizationId, ServerId, UserId};
use serde_json::json;

fn at(seconds: i64) -> jiff::Timestamp {
    jiff::Timestamp::from_second(seconds).expect("valid timestamp")
}

struct Fixture {
    service: NetworkingService,
    contract: AuditContract,
    servers: Arc<InMemoryServerRepository>,
    node_groups: Arc<InMemoryNodeGroupRepository>,
}

fn fixture() -> Fixture {
    let contract = domain_audit::fakes::in_memory_contract();
    let servers = Arc::new(InMemoryServerRepository::default());
    let node_groups = Arc::new(InMemoryNodeGroupRepository::default());
    let service = NetworkingService::new(
        Arc::new(InMemoryIpPoolRepository::default()),
        Arc::new(InMemoryIpv6SubnetRepository::default()),
        Arc::new(InMemoryVpcRepository::default()),
        Arc::new(InMemorySecurityGroupRepository::default()),
        Arc::new(InMemoryNetworkOperationsRepository::default()),
        servers.clone(),
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        Arc::new(InMemoryVpsPlanRepository::default()),
        node_groups.clone(),
        contract.sink.clone(),
    );
    Fixture {
        service,
        contract,
        servers,
        node_groups,
    }
}

fn server(owner: ServerOwner) -> Server {
    Server::new(
        ServerId::new(),
        owner,
        NodeId::new(),
        "web".to_owned(),
        ServerKind::Container,
        ServerSpec::builder()
            .cores(1)
            .memory_mb(512)
            .disk_gb(5)
            .image("alpine")
            .build()
            .expect("spec"),
    )
    .expect("server")
}

async fn audit_entries(contract: &AuditContract) -> Vec<AuditEntry> {
    contract
        .repository
        .query(
            &AuditQuery::new(),
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("audit query")
        .into_entries()
}

#[tokio::test]
async fn a_plan_without_the_vpc_feature_refuses_the_attach() {
    let plans = Arc::new(InMemoryVpsPlanRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let service = NetworkingService::new(
        Arc::new(InMemoryIpPoolRepository::default()),
        Arc::new(InMemoryIpv6SubnetRepository::default()),
        Arc::new(InMemoryVpcRepository::default()),
        Arc::new(InMemorySecurityGroupRepository::default()),
        Arc::new(InMemoryNetworkOperationsRepository::default()),
        servers.clone(),
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        plans.clone(),
        Arc::new(InMemoryNodeGroupRepository::default()),
        domain_audit::fakes::in_memory_contract().sink,
    );
    let owner = UserId::new();
    let vpc = service
        .create_vpc("prod".to_owned(), owner, ServerGroupId::new())
        .await
        .expect("vpc");
    service
        .add_vpc_subnet(
            vpc.id(),
            "10.9.0.0/24".to_owned(),
            Ipv4Addr::new(10, 9, 0, 1),
        )
        .await
        .expect("subnet");
    let plan = VpsPlan::new(
        VpsPlanId::new(),
        "basic".to_owned(),
        PlanResources::new(2, 1024, 10, 100).expect("resources"),
        PlanFeatures {
            vpc: false,
            ..PlanFeatures::default()
        },
        0,
    )
    .expect("plan");
    plans.create(&plan).await.expect("stored");
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        NodeId::new(),
        "web".to_owned(),
        ServerKind::Container,
        ServerSpec::builder()
            .cores(1)
            .memory_mb(512)
            .disk_gb(5)
            .image("alpine")
            .build()
            .expect("spec"),
    )
    .expect("server");
    server.set_plan_id(Some(plan.id().as_uuid()));
    servers.create(&server).await.expect("stored");

    let refused = service
        .attach_vpc_server(vpc.id(), server.id())
        .await
        .expect_err("the plan withholds vpc");

    assert!(matches!(refused, DomainError::Forbidden), "{refused}");
}

#[tokio::test]
async fn allocating_and_releasing_an_ip_records_actor_subject_and_changes() {
    let fixture = fixture();
    let actor = UserId::new();
    let organization = OrganizationId::new();
    let server = server(ServerOwner::Organization(organization));
    fixture
        .servers
        .create(&server)
        .await
        .expect("server stored");
    let pool = fixture
        .service
        .create_pool(NewIpPool {
            name: "public".to_owned(),
            cidr: "10.0.0.0/24".to_owned(),
            gateway: Ipv4Addr::new(10, 0, 0, 1),
            dns_servers: Vec::new(),
            nodes: Vec::new(),
            node_groups: Vec::new(),
            addresses: Vec::new(),
        })
        .await
        .expect("pool");
    fixture
        .service
        .add_address(pool.id(), Ipv4Addr::new(10, 0, 0, 10))
        .await
        .expect("address");

    let allocated = fixture
        .service
        .allocate(pool.id(), server.id(), Some(actor), at(10))
        .await
        .expect("allocated");
    assert_eq!(allocated.address(), Ipv4Addr::new(10, 0, 0, 10));

    let entries = audit_entries(&fixture.contract).await;
    assert_eq!(entries.len(), 1);
    let created = &entries[0];
    assert_eq!(created.event(), AuditEvent::IpAllocationCreated);
    assert_eq!(created.outcome(), AuditOutcome::Success);
    assert_eq!(created.actor().user_id(), Some(actor));
    assert_eq!(created.organization_id(), Some(organization));
    assert_eq!(created.server_id(), Some(server.id()));
    assert!(created.subjects().iter().any(|subject| {
        subject.kind() == SubjectType::IpAllocation && subject.id() == "10.0.0.10"
    }));
    assert!(created.subjects().iter().any(|subject| {
        subject.kind() == SubjectType::Server && subject.id() == server.id().to_string()
    }));
    assert!(created.subjects().iter().any(|subject| {
        subject.kind() == SubjectType::Organization && subject.id() == organization.to_string()
    }));
    let state = created
        .changes()
        .iter()
        .find(|change| change.field() == "state")
        .expect("state change");
    assert_eq!(state.previous(), Some(&json!("free")));
    assert_eq!(state.current(), Some(&json!("assigned")));
    let holder = created
        .changes()
        .iter()
        .find(|change| change.field() == "server_id")
        .expect("server change");
    assert_eq!(holder.previous(), None);
    assert_eq!(holder.current(), Some(&json!(server.id().to_string())));

    fixture
        .service
        .release_server(server.id(), Some(actor), at(20))
        .await
        .expect("released");
    let entries = audit_entries(&fixture.contract).await;
    assert_eq!(entries.len(), 2);
    let released = entries
        .iter()
        .find(|entry| entry.event() == AuditEvent::IpAllocationReleased)
        .expect("release entry");
    assert_eq!(released.outcome(), AuditOutcome::Success);
    assert_eq!(released.actor().user_id(), Some(actor));
    assert_eq!(released.server_id(), Some(server.id()));
    let state = released
        .changes()
        .iter()
        .find(|change| change.field() == "state")
        .expect("state change");
    assert_eq!(state.previous(), Some(&json!("assigned")));
    assert_eq!(state.current(), Some(&json!("free")));
    let holder = released
        .changes()
        .iter()
        .find(|change| change.field() == "server_id")
        .expect("server change");
    assert_eq!(holder.previous(), Some(&json!(server.id().to_string())));
    assert_eq!(holder.current(), None);
}

#[tokio::test]
async fn updating_ptr_records_previous_and_new_and_unchanged_ptr_records_nothing() {
    let fixture = fixture();
    let actor = UserId::new();
    let pool = fixture
        .service
        .create_pool(NewIpPool {
            name: "public".to_owned(),
            cidr: "10.0.0.0/24".to_owned(),
            gateway: Ipv4Addr::new(10, 0, 0, 1),
            dns_servers: Vec::new(),
            nodes: Vec::new(),
            node_groups: Vec::new(),
            addresses: Vec::new(),
        })
        .await
        .expect("pool");
    let address = Ipv4Addr::new(10, 0, 0, 11);
    fixture
        .service
        .add_address(pool.id(), address)
        .await
        .expect("address");

    fixture
        .service
        .set_ptr(pool.id(), address, "host.example".to_owned(), actor)
        .await
        .expect("ptr");
    let entries = audit_entries(&fixture.contract).await;
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.event(), AuditEvent::IpAllocationUpdated);
    assert_eq!(entry.outcome(), AuditOutcome::Success);
    assert_eq!(entry.actor().user_id(), Some(actor));
    assert!(entry.subjects().iter().any(|subject| {
        subject.kind() == SubjectType::IpAllocation && subject.id() == "10.0.0.11"
    }));
    let change = entry
        .changes()
        .iter()
        .find(|change| change.field() == "ptr")
        .expect("ptr change");
    assert_eq!(change.previous(), None);
    assert_eq!(change.current(), Some(&json!("host.example")));

    fixture
        .service
        .set_ptr(pool.id(), address, "host.example".to_owned(), actor)
        .await
        .expect("same ptr");
    assert_eq!(audit_entries(&fixture.contract).await.len(), 1);
}

#[tokio::test]
async fn bandwidth_overuse_suspends_the_network_and_records_system_entries() {
    let fixture = fixture();
    let organization = OrganizationId::new();
    let mut server = server(ServerOwner::Organization(organization));
    server.set_bandwidth_limit(BandwidthLimitGb::from_gb(1).expect("limit"));
    fixture
        .servers
        .create(&server)
        .await
        .expect("server stored");
    let bytes = 1024 * 1024 * 1024;

    let record = fixture
        .service
        .record_bandwidth(server.id(), "2026-12", bytes, at(30))
        .await
        .expect("recorded");
    assert_eq!(record.used_bytes, bytes);
    let stored = fixture
        .servers
        .find_by_id(server.id())
        .await
        .expect("lookup")
        .expect("server");
    assert!(stored.is_bandwidth_suspended());

    let entries = audit_entries(&fixture.contract).await;
    assert_eq!(entries.len(), 2);
    for entry in &entries {
        assert_eq!(entry.actor().kind(), "system");
        assert_eq!(entry.actor().label(), "networking");
        assert_eq!(entry.actor().role(), Some("bandwidth_overuse"));
        assert_eq!(entry.outcome(), AuditOutcome::Success);
        assert_eq!(entry.organization_id(), Some(organization));
        assert_eq!(entry.server_id(), Some(server.id()));
        assert!(entry.subjects().iter().any(|subject| {
            subject.kind() == SubjectType::Organization && subject.id() == organization.to_string()
        }));
        assert_eq!(
            entry.properties().get("reason"),
            Some(&json!("bandwidth_overuse"))
        );
        assert_eq!(entry.properties().get("used_bytes"), Some(&json!(bytes)));
        assert_eq!(entry.properties().get("limit_bytes"), Some(&json!(bytes)));
    }
    assert!(
        entries
            .iter()
            .any(|entry| entry.event() == AuditEvent::ServerSuspended)
    );
    let status = entries
        .iter()
        .find(|entry| entry.event() == AuditEvent::ServerStatusChanged)
        .expect("status entry");
    let change = status
        .changes()
        .iter()
        .find(|change| change.field() == "status")
        .expect("status change");
    assert_eq!(change.previous(), Some(&json!("active")));
    assert_eq!(change.current(), Some(&json!("suspended")));
}

#[tokio::test]
async fn bandwidth_overuse_renders_the_edited_template_with_variables() {
    let users = Arc::new(InMemoryUserRepository::default());
    let mut owner = User::new(
        UserId::new(),
        "owner@example.test".parse().expect("a valid email"),
        PasswordHash::from_encoded("$argon2id$v=19$m=19456,t=2,p=1$c2FsdA$ZGlnZXN0")
            .expect("a valid hash"),
        false,
    );
    owner.verify_email();
    users.create(&owner).await.expect("user stored");

    let templates = Arc::new(InMemoryEmailTemplateRepository::default());
    let template = EmailTemplate::new(
        EmailTemplateId::new(),
        EmailTemplateKind::BandwidthOveruse,
        "Overuse on {{hostname}}".to_owned(),
        "{{hostname}} at {{ip}} used {{usage}}".to_owned(),
    )
    .expect("valid template");
    templates.create(&template).await.expect("template stored");
    let mailer = Arc::new(RecordingMailer::default());
    let notifications = Arc::new(NotificationService::new(
        users,
        Arc::new(InMemoryNotificationPreferenceRepository::default()),
        Arc::new(InMemoryNotificationSettings::default()),
        mailer.clone(),
        templates,
    ));

    let servers = Arc::new(InMemoryServerRepository::default());
    let node = NodeId::new();
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(owner.id()),
        node,
        "web".to_owned(),
        ServerKind::Container,
        ServerSpec::builder()
            .cores(1)
            .memory_mb(512)
            .disk_gb(5)
            .image("alpine")
            .build()
            .expect("a valid spec"),
    )
    .expect("a valid server");
    server.set_bandwidth_limit(BandwidthLimitGb::from_gb(1).expect("a valid limit"));
    servers.create(&server).await.expect("server stored");
    let allocation = Allocation::new(
        AllocationId::new(),
        node,
        "10.0.0.7".parse().expect("a valid address"),
        25565,
    );
    servers
        .create_allocation(&allocation)
        .await
        .expect("allocation stored");
    servers
        .bind_allocation(allocation.id(), server.id())
        .await
        .expect("allocation bound");

    let service = NetworkingService::new(
        Arc::new(InMemoryIpPoolRepository::default()),
        Arc::new(InMemoryIpv6SubnetRepository::default()),
        Arc::new(InMemoryVpcRepository::default()),
        Arc::new(InMemorySecurityGroupRepository::default()),
        Arc::new(InMemoryNetworkOperationsRepository::default()),
        servers,
        Arc::new(FakeNodeGateway::answering_for(node)),
        Arc::new(InMemoryVpsPlanRepository::default()),
        Arc::new(InMemoryNodeGroupRepository::default()),
        domain_audit::fakes::in_memory_contract().sink,
    )
    .with_template_mailer(notifications);

    service
        .record_bandwidth(
            server.id(),
            "2026-12",
            1_073_741_824,
            "2026-12-15T10:00:00Z".parse().expect("a valid instant"),
        )
        .await
        .expect("the sample records");

    let messages = mailer.messages();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].to, "owner@example.test");
    assert_eq!(messages[0].subject, "Overuse on web");
    assert_eq!(messages[0].body, "web at 10.0.0.7 used 100%");
}

#[tokio::test]
async fn creating_a_pool_stores_dns_servers_nodes_node_groups_and_addresses() {
    let fixture = fixture();
    let node = NodeId::new();
    let group = NetworkingNodeGroupId::new();
    let dns_servers: Vec<IpAddr> = vec![
        "1.1.1.1".parse().expect("dns"),
        "2606:4700:4700::1111".parse().expect("dns"),
    ];

    let pool = fixture
        .service
        .create_pool(NewIpPool {
            name: "public".to_owned(),
            cidr: "10.0.0.0/24".to_owned(),
            gateway: Ipv4Addr::new(10, 0, 0, 1),
            dns_servers: dns_servers.clone(),
            nodes: vec![node],
            node_groups: vec![group],
            addresses: vec![Ipv4Addr::new(10, 0, 0, 10), Ipv4Addr::new(10, 0, 0, 11)],
        })
        .await
        .expect("pool");

    assert_eq!(pool.dns_servers(), dns_servers.as_slice());
    assert!(pool.nodes().contains(&node));
    assert!(pool.node_groups().contains(&group));
    assert_eq!(pool.addresses().len(), 2);
    assert!(
        pool.addresses()
            .iter()
            .all(domain_networking::PoolIp::is_free)
    );
}

#[tokio::test]
async fn creating_a_pool_rejects_more_than_two_dns_servers() {
    let fixture = fixture();
    let error = fixture
        .service
        .create_pool(NewIpPool {
            name: "public".to_owned(),
            cidr: "10.0.0.0/24".to_owned(),
            gateway: Ipv4Addr::new(10, 0, 0, 1),
            dns_servers: vec![
                "1.1.1.1".parse().expect("dns"),
                "8.8.8.8".parse().expect("dns"),
                "9.9.9.9".parse().expect("dns"),
            ],
            nodes: Vec::new(),
            node_groups: Vec::new(),
            addresses: Vec::new(),
        })
        .await
        .expect_err("three dns servers");

    assert!(matches!(error, DomainError::Validation { field, .. } if field == "dns_servers"));
    assert_eq!(fixture.service.list_pools().await.expect("list").len(), 0);
}

#[tokio::test]
async fn adding_an_address_range_fills_missing_addresses_and_enforces_the_cap() {
    let fixture = fixture();
    let pool = fixture
        .service
        .create_pool(NewIpPool {
            name: "public".to_owned(),
            cidr: "10.0.0.0/24".to_owned(),
            gateway: Ipv4Addr::new(10, 0, 0, 1),
            dns_servers: Vec::new(),
            nodes: Vec::new(),
            node_groups: Vec::new(),
            addresses: Vec::new(),
        })
        .await
        .expect("pool");
    fixture
        .service
        .add_address(pool.id(), Ipv4Addr::new(10, 0, 0, 12))
        .await
        .expect("address");

    let updated = fixture
        .service
        .add_address_range(
            pool.id(),
            Ipv4Addr::new(10, 0, 0, 10),
            Ipv4Addr::new(10, 0, 0, 13),
        )
        .await
        .expect("range");
    assert_eq!(updated.addresses().len(), 4);

    let repeated = fixture
        .service
        .add_address_range(
            pool.id(),
            Ipv4Addr::new(10, 0, 0, 10),
            Ipv4Addr::new(10, 0, 0, 13),
        )
        .await
        .expect("idempotent range");
    assert_eq!(repeated.addresses().len(), 4);

    let big = fixture
        .service
        .create_pool(NewIpPool {
            name: "big".to_owned(),
            cidr: "10.10.0.0/16".to_owned(),
            gateway: Ipv4Addr::new(10, 10, 0, 1),
            dns_servers: Vec::new(),
            nodes: Vec::new(),
            node_groups: Vec::new(),
            addresses: Vec::new(),
        })
        .await
        .expect("big pool");
    let over = fixture
        .service
        .add_address_range(
            big.id(),
            Ipv4Addr::new(10, 10, 0, 0),
            Ipv4Addr::new(10, 10, 20, 0),
        )
        .await
        .expect_err("over the cap");
    assert!(matches!(over, DomainError::Validation { field, .. } if field == "range"));
}

#[tokio::test]
async fn updating_a_pool_changes_settings_but_keeps_network_and_addresses() {
    let fixture = fixture();
    let pool = fixture
        .service
        .create_pool(NewIpPool {
            name: "public".to_owned(),
            cidr: "10.0.0.0/24".to_owned(),
            gateway: Ipv4Addr::new(10, 0, 0, 1),
            dns_servers: Vec::new(),
            nodes: Vec::new(),
            node_groups: Vec::new(),
            addresses: vec![Ipv4Addr::new(10, 0, 0, 10)],
        })
        .await
        .expect("pool");
    let node = NodeId::new();
    let group = NetworkingNodeGroupId::new();

    let updated = fixture
        .service
        .update_pool(
            pool.id(),
            UpdateIpPool {
                name: "renamed".to_owned(),
                dns_servers: vec!["1.1.1.1".parse().expect("dns")],
                nodes: vec![node],
                node_groups: vec![group],
            },
        )
        .await
        .expect("updated");

    assert_eq!(updated.name(), "renamed");
    assert_eq!(updated.cidr(), pool.cidr());
    assert_eq!(updated.gateway(), pool.gateway());
    assert_eq!(
        updated.dns_servers(),
        ["1.1.1.1".parse::<IpAddr>().expect("dns")]
    );
    assert!(updated.nodes().contains(&node));
    assert!(updated.node_groups().contains(&group));
    assert_eq!(updated.addresses().len(), 1);

    let error = fixture
        .service
        .update_pool(
            pool.id(),
            UpdateIpPool {
                name: "renamed".to_owned(),
                dns_servers: vec![
                    "1.1.1.1".parse().expect("dns"),
                    "8.8.8.8".parse().expect("dns"),
                    "9.9.9.9".parse().expect("dns"),
                ],
                nodes: Vec::new(),
                node_groups: Vec::new(),
            },
        )
        .await
        .expect_err("three dns servers");
    assert!(matches!(error, DomainError::Validation { field, .. } if field == "dns_servers"));
}

#[tokio::test]
async fn removing_a_free_address_works_and_an_assigned_address_is_refused() {
    let fixture = fixture();
    let pool = fixture
        .service
        .create_pool(NewIpPool {
            name: "public".to_owned(),
            cidr: "10.0.0.0/24".to_owned(),
            gateway: Ipv4Addr::new(10, 0, 0, 1),
            dns_servers: Vec::new(),
            nodes: Vec::new(),
            node_groups: Vec::new(),
            addresses: vec![Ipv4Addr::new(10, 0, 0, 10), Ipv4Addr::new(10, 0, 0, 11)],
        })
        .await
        .expect("pool");
    let assigned = pool.addresses()[0].id();
    let free = pool.addresses()[1].id();
    let server = server(ServerOwner::User(UserId::new()));
    fixture.servers.create(&server).await.expect("server");
    fixture
        .service
        .allocate(pool.id(), server.id(), None::<UserId>, at(10))
        .await
        .expect("allocated");

    let updated = fixture
        .service
        .remove_address(pool.id(), free)
        .await
        .expect("free address removed");
    assert_eq!(updated.addresses().len(), 1);
    assert_eq!(updated.addresses()[0].id(), assigned);

    let error = fixture
        .service
        .remove_address(pool.id(), assigned)
        .await
        .expect_err("assigned address refused");
    assert!(matches!(error, DomainError::Conflict(_)));
}

#[tokio::test]
async fn node_group_associations_serve_their_member_nodes() {
    let fixture = fixture();
    let node = NodeId::new();
    let mut group = NodeGroup::new(NodeGroupId::new(), "eu-west".to_owned()).expect("group");
    group.add_node(node);
    fixture
        .node_groups
        .create(&group)
        .await
        .expect("group stored");
    let networking_group = NetworkingNodeGroupId::from_uuid(group.id().as_uuid());

    let pool = fixture
        .service
        .create_pool(NewIpPool {
            name: "public".to_owned(),
            cidr: "10.0.0.0/24".to_owned(),
            gateway: Ipv4Addr::new(10, 0, 0, 1),
            dns_servers: Vec::new(),
            nodes: Vec::new(),
            node_groups: vec![networking_group],
            addresses: vec![Ipv4Addr::new(10, 0, 0, 10)],
        })
        .await
        .expect("pool");
    let subnet = fixture
        .service
        .create_ipv6(NewIpv6Subnet {
            name: "public-v6".to_owned(),
            cidr: "2001:db8:1::/64".to_owned(),
            gateway: "2001:db8:1::1".parse().expect("gateway"),
            dns_servers: Vec::new(),
            nodes: Vec::new(),
            node_groups: vec![networking_group],
            mode: Ipv6Mode::Address,
        })
        .await
        .expect("subnet");

    let pools = fixture
        .service
        .pools_on(node)
        .await
        .expect("pools for node");
    assert_eq!(pools.len(), 1);
    assert_eq!(pools[0].id(), pool.id());
    let subnets = fixture
        .service
        .subnets_on(node)
        .await
        .expect("subnets for node");
    assert_eq!(subnets.len(), 1);
    assert_eq!(subnets[0].id(), subnet.id());
}

#[tokio::test]
async fn ipv6_subnets_store_and_update_nameservers_and_scope() {
    let fixture = fixture();
    let node = NodeId::new();
    let group = NetworkingNodeGroupId::new();
    let dns: Vec<IpAddr> = vec!["2606:4700:4700::1111".parse().expect("dns")];

    let subnet = fixture
        .service
        .create_ipv6(NewIpv6Subnet {
            name: "public-v6".to_owned(),
            cidr: "2001:db8:1::/64".to_owned(),
            gateway: "2001:db8:1::1".parse().expect("gateway"),
            dns_servers: dns.clone(),
            nodes: vec![node],
            node_groups: vec![group],
            mode: Ipv6Mode::Address,
        })
        .await
        .expect("subnet");
    assert_eq!(subnet.name(), "public-v6");
    assert_eq!(subnet.dns_servers(), dns.as_slice());
    assert!(subnet.nodes().contains(&node));
    assert!(subnet.node_groups().contains(&group));

    let replacement = NetworkingNodeGroupId::new();
    let updated = fixture
        .service
        .update_ipv6(
            subnet.id(),
            UpdateIpv6Subnet {
                name: "renamed-v6".to_owned(),
                dns_servers: Vec::new(),
                nodes: Vec::new(),
                node_groups: vec![replacement],
                mode: None,
            },
        )
        .await
        .expect("updated");
    assert_eq!(updated.name(), "renamed-v6");
    assert_eq!(updated.dns_servers().len(), 0);
    assert_eq!(updated.nodes().len(), 0);
    assert!(updated.node_groups().contains(&replacement));
    assert_eq!(updated.cidr(), subnet.cidr());

    let too_many = fixture
        .service
        .create_ipv6(NewIpv6Subnet {
            name: "broken".to_owned(),
            cidr: "2001:db8:2::/64".to_owned(),
            gateway: "2001:db8:2::1".parse().expect("gateway"),
            dns_servers: vec![
                "1.1.1.1".parse().expect("dns"),
                "8.8.8.8".parse().expect("dns"),
                "9.9.9.9".parse().expect("dns"),
            ],
            nodes: Vec::new(),
            node_groups: Vec::new(),
            mode: Ipv6Mode::Address,
        })
        .await
        .expect_err("three dns servers");
    assert!(matches!(too_many, DomainError::Validation { field, .. } if field == "dns_servers"));
}

fn server_on(node: NodeId, owner: ServerOwner) -> Server {
    Server::new(
        ServerId::new(),
        owner,
        node,
        "web".to_owned(),
        ServerKind::Container,
        ServerSpec::builder()
            .cores(1)
            .memory_mb(512)
            .disk_gb(5)
            .image("alpine")
            .build()
            .expect("spec"),
    )
    .expect("server")
}

async fn create_v6_subnet(
    fixture: &Fixture,
    node: NodeId,
    cidr: &str,
    gateway: &str,
    mode: Ipv6Mode,
) -> Ipv6Subnet {
    fixture
        .service
        .create_ipv6(NewIpv6Subnet {
            name: "public-v6".to_owned(),
            cidr: cidr.to_owned(),
            gateway: gateway.parse().expect("gateway"),
            dns_servers: Vec::new(),
            nodes: vec![node],
            node_groups: Vec::new(),
            mode,
        })
        .await
        .expect("subnet")
}

#[tokio::test]
async fn ipv6_address_mode_allocates_lists_and_releases_server_address() {
    let fixture = fixture();
    let node = NodeId::new();
    let actor = UserId::new();
    let server = server_on(node, ServerOwner::User(actor));
    fixture.servers.create(&server).await.expect("server");
    let subnet = create_v6_subnet(
        &fixture,
        node,
        "2001:db8:1::/64",
        "2001:db8:1::1",
        Ipv6Mode::Address,
    )
    .await;

    let allocated =
        ServerAddressAllocator::allocate(&fixture.service, node, server.id(), actor, true)
            .await
            .expect("allocated");
    assert_eq!(allocated.len(), 1);
    assert_eq!(allocated[0].address, "2001:db8:1::2");
    assert!(allocated[0].ipv6);
    assert!(!allocated[0].router);

    let listed = ServerAddressAllocator::list(&fixture.service, server.id())
        .await
        .expect("list");
    assert_eq!(listed, allocated);

    ServerAddressAllocator::release(&fixture.service, server.id(), actor)
        .await
        .expect("release");
    let after_release = ServerAddressAllocator::list(&fixture.service, server.id())
        .await
        .expect("list");
    assert_eq!(after_release, Vec::new());
    let stored = fixture.service.list_ipv6().await.expect("subnets");
    assert_eq!(stored[0].id(), subnet.id());
    assert_eq!(stored[0].allocated().len(), 0);

    let again = ServerAddressAllocator::allocate(&fixture.service, node, server.id(), actor, true)
        .await
        .expect("again");
    assert_eq!(again[0].address, "2001:db8:1::2");
}

#[tokio::test]
async fn ipv6_router_mode_allocates_a_delegated_prefix() {
    let fixture = fixture();
    let node = NodeId::new();
    let actor = UserId::new();
    let server = server_on(node, ServerOwner::User(actor));
    fixture.servers.create(&server).await.expect("server");
    create_v6_subnet(
        &fixture,
        node,
        "2001:db8:1::/56",
        "2001:db8:1::1",
        Ipv6Mode::Router,
    )
    .await;

    let allocated =
        ServerAddressAllocator::allocate(&fixture.service, node, server.id(), actor, true)
            .await
            .expect("allocated");
    assert_eq!(allocated.len(), 1);
    assert_eq!(allocated[0].address, "2001:db8:1:1::/64");
    assert!(allocated[0].ipv6);
    assert!(allocated[0].router);

    let listed = ServerAddressAllocator::list(&fixture.service, server.id())
        .await
        .expect("list");
    assert_eq!(listed, allocated);

    ServerAddressAllocator::release(&fixture.service, server.id(), actor)
        .await
        .expect("release");
    let stored = fixture.service.list_ipv6().await.expect("subnets");
    assert!(stored[0].router_prefixes().is_empty());
}

#[tokio::test]
async fn ipv6_mixed_mode_defaults_to_address_and_grants_router_prefix() {
    let fixture = fixture();
    let node = NodeId::new();
    let actor = UserId::new();
    let server = server_on(node, ServerOwner::User(actor));
    fixture.servers.create(&server).await.expect("server");
    let subnet = create_v6_subnet(
        &fixture,
        node,
        "2001:db8:1::/56",
        "2001:db8:1::1",
        Ipv6Mode::Mixed,
    )
    .await;

    let allocated =
        ServerAddressAllocator::allocate(&fixture.service, node, server.id(), actor, true)
            .await
            .expect("allocated");
    assert_eq!(allocated[0].address, "2001:db8:1::2");
    assert!(!allocated[0].router);

    let prefix = fixture
        .service
        .allocate_router_prefix(subnet.id(), server.id(), actor)
        .await
        .expect("prefix");
    assert_eq!(
        format!("{}/{}", prefix.network(), prefix.prefix()),
        "2001:db8:1:1::/64"
    );
    let listed = ServerAddressAllocator::list(&fixture.service, server.id())
        .await
        .expect("list");
    assert_eq!(listed.len(), 2);
    assert!(
        listed.iter().any(|address| address.router
            && address.address == "2001:db8:1:1::/64"
            && address.ipv6)
    );

    let duplicate = fixture
        .service
        .allocate_router_prefix(subnet.id(), server.id(), actor)
        .await
        .expect_err("already has a prefix");
    assert!(matches!(duplicate, DomainError::Conflict(_)));
}

#[tokio::test]
async fn ipv6_router_prefix_refused_for_address_mode_or_foreign_server() {
    let fixture = fixture();
    let node = NodeId::new();
    let actor = UserId::new();
    let server = server_on(node, ServerOwner::User(actor));
    fixture.servers.create(&server).await.expect("server");
    let address_subnet = create_v6_subnet(
        &fixture,
        node,
        "2001:db8:1::/64",
        "2001:db8:1::1",
        Ipv6Mode::Address,
    )
    .await;

    let refused = fixture
        .service
        .allocate_router_prefix(address_subnet.id(), server.id(), actor)
        .await
        .expect_err("address mode");
    assert!(matches!(refused, DomainError::Validation { field, .. } if field == "mode"));

    let router_subnet = create_v6_subnet(
        &fixture,
        node,
        "2001:db8:2::/56",
        "2001:db8:2::1",
        Ipv6Mode::Router,
    )
    .await;
    let foreign = server_on(NodeId::new(), ServerOwner::User(actor));
    fixture.servers.create(&foreign).await.expect("foreign");
    let outside = fixture
        .service
        .allocate_router_prefix(router_subnet.id(), foreign.id(), actor)
        .await
        .expect_err("foreign node");
    assert!(matches!(outside, DomainError::Validation { field, .. } if field == "server"));

    let small = fixture
        .service
        .create_ipv6(NewIpv6Subnet {
            name: "too-small".to_owned(),
            cidr: "2001:db8:3::/64".to_owned(),
            gateway: "2001:db8:3::1".parse().expect("gateway"),
            dns_servers: Vec::new(),
            nodes: vec![node],
            node_groups: Vec::new(),
            mode: Ipv6Mode::Router,
        })
        .await
        .expect_err("too small");
    assert!(matches!(small, DomainError::Validation { field, .. } if field == "mode"));
}
