//! Networking use cases: plan features gate VPC attachments and bandwidth
//! overuse renders its template.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use app_networking::{NetworkingService, NewIpPool};
use app_notifications::NotificationService;
use domain_audit::{
    AuditContract, AuditEntry, AuditEvent, AuditOutcome, AuditQuery, AuditScope, SubjectType,
};
use domain_networking::ServerGroupId;
use domain_networking::fakes::{
    InMemoryIpPoolRepository, InMemoryIpv6SubnetRepository, InMemoryNetworkOperationsRepository,
    InMemorySecurityGroupRepository, InMemoryVpcRepository,
};
use domain_nodes::fakes::FakeNodeGateway;
use domain_notifications::fakes::{
    InMemoryNotificationPreferenceRepository, InMemoryNotificationSettings,
};
use domain_platform::ports::{InMemoryEmailTemplateRepository, InMemoryVpsPlanRepository};
use domain_platform::{
    EmailTemplate, EmailTemplateId, EmailTemplateKind, EmailTemplateRepository as _, PlanFeatures,
    PlanResources, VpsPlan, VpsPlanId, VpsPlanRepository as _,
};
use domain_servers::fakes::InMemoryServerRepository;
use domain_servers::spec::ServerSpec;
use domain_servers::{
    Allocation, BandwidthLimitGb, Server, ServerKind, ServerOwner, ServerRepository as _,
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
}

fn fixture() -> Fixture {
    let contract = domain_audit::fakes::in_memory_contract();
    let servers = Arc::new(InMemoryServerRepository::default());
    let service = NetworkingService::new(
        Arc::new(InMemoryIpPoolRepository::default()),
        Arc::new(InMemoryIpv6SubnetRepository::default()),
        Arc::new(InMemoryVpcRepository::default()),
        Arc::new(InMemorySecurityGroupRepository::default()),
        Arc::new(InMemoryNetworkOperationsRepository::default()),
        servers.clone(),
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        Arc::new(InMemoryVpsPlanRepository::default()),
        contract.sink.clone(),
    );
    Fixture {
        service,
        contract,
        servers,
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
            server_groups: Vec::new(),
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
            server_groups: Vec::new(),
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
async fn creating_a_pool_stores_dns_servers_nodes_and_server_groups() {
    let fixture = fixture();
    let node = NodeId::new();
    let group = ServerGroupId::new();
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
            server_groups: vec![group],
        })
        .await
        .expect("pool");

    assert_eq!(pool.dns_servers(), dns_servers.as_slice());
    assert!(pool.nodes().contains(&node));
    assert!(pool.server_groups().contains(&group));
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
            server_groups: Vec::new(),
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
            server_groups: Vec::new(),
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
            server_groups: Vec::new(),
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
