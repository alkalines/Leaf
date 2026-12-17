//! Networking use cases: plan features gate VPC attachments.

use std::net::Ipv4Addr;
use std::sync::Arc;

use app_networking::NetworkingService;
use domain_networking::ServerGroupId;
use domain_networking::fakes::{
    InMemoryIpPoolRepository, InMemoryIpv6SubnetRepository, InMemoryNetworkOperationsRepository,
    InMemorySecurityGroupRepository, InMemoryVpcRepository,
};
use domain_nodes::fakes::FakeNodeGateway;
use domain_operations::fakes::InMemoryAuditLogRepository;
use domain_platform::ports::InMemoryVpsPlanRepository;
use domain_platform::{PlanFeatures, PlanResources, VpsPlan, VpsPlanId, VpsPlanRepository as _};
use domain_servers::fakes::InMemoryServerRepository;
use domain_servers::spec::ServerSpec;
use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository as _};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};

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
