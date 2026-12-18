//! Networking use cases: plan features gate VPC attachments and bandwidth
//! overuse renders its template.

use std::net::Ipv4Addr;
use std::sync::Arc;

use app_networking::NetworkingService;
use app_notifications::NotificationService;
use domain_networking::ServerGroupId;
use domain_networking::fakes::{
    InMemoryIpPoolRepository, InMemoryIpv6SubnetRepository, InMemoryNetworkOperationsRepository,
    InMemorySecurityGroupRepository, InMemoryVpcRepository,
};
use domain_nodes::fakes::FakeNodeGateway;
use domain_notifications::fakes::{
    InMemoryNotificationPreferenceRepository, InMemoryNotificationSettings,
};
use domain_operations::fakes::InMemoryAuditLogRepository;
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
use leaf_kernel::id::{AllocationId, NodeId, ServerId, UserId};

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
        Arc::new(InMemoryAuditLogRepository::default()),
        plans.clone(),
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
        Arc::new(InMemoryAuditLogRepository::default()),
        Arc::new(InMemoryVpsPlanRepository::default()),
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
