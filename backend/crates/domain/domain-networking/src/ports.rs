//! Networking repository ports and their contract suites.

use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};
use serde::{Deserialize, Serialize};

use crate::dns::{
    DnsRecord, DnsRole, DnsServer, DnsZone, DomainForwarding, ForwardProtocol, RecordType,
};
use crate::ids::{
    DnsRecordId, DnsServerId, DnsZoneId, DomainForwardingId, IpLogId, IpPoolId, Ipv6SubnetId,
    NatGatewayId, PeeringId, SecurityGroupId, ServerGroupId, VpcId, VpcSubnetId,
};
use crate::pool::{IpLogEntry, IpPool, Ipv6Subnet};
use crate::vpc::{NatGateway, Peering, SecurityGroup, Vpc};

/// A monthly bandwidth limit and usage for one server.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BandwidthRecord {
    /// The server the record belongs to.
    pub server_id: ServerId,
    /// The billing month, formatted `YYYY-MM`.
    pub month: String,
    /// Bytes used in the month.
    pub used_bytes: u64,
    /// The limit in bytes, or `None` when unlimited.
    pub limit_bytes: Option<u64>,
}

/// One time-series bandwidth sample.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BandwidthSample {
    /// The server the sample belongs to.
    pub server_id: ServerId,
    /// When the sample was taken.
    pub at: jiff::Timestamp,
    /// Bytes transferred during the interval.
    pub bytes: u64,
}

/// Storage for [`IpPool`] records.
#[async_trait]
pub trait IpPoolRepository: Send + Sync {
    /// Store a new pool.
    async fn create(&self, pool: &IpPool) -> Result<(), DomainError>;

    /// Find a pool by identifier.
    async fn find_by_id(&self, id: IpPoolId) -> Result<Option<IpPool>, DomainError>;

    /// Replace the stored record of an existing pool.
    async fn update(&self, pool: &IpPool) -> Result<(), DomainError>;

    /// Remove a pool.
    async fn delete(&self, id: IpPoolId) -> Result<(), DomainError>;

    /// Every pool.
    async fn list(&self) -> Result<Vec<IpPool>, DomainError>;

    /// Pools associated with a node.
    async fn list_by_node(&self, node: NodeId) -> Result<Vec<IpPool>, DomainError>;
}

/// Storage for [`Ipv6Subnet`] records.
#[async_trait]
pub trait Ipv6SubnetRepository: Send + Sync {
    /// Store a new subnet.
    async fn create(&self, subnet: &Ipv6Subnet) -> Result<(), DomainError>;

    /// Find a subnet by identifier.
    async fn find_by_id(&self, id: Ipv6SubnetId) -> Result<Option<Ipv6Subnet>, DomainError>;

    /// Replace the stored record of an existing subnet.
    async fn update(&self, subnet: &Ipv6Subnet) -> Result<(), DomainError>;

    /// Remove a subnet.
    async fn delete(&self, id: Ipv6SubnetId) -> Result<(), DomainError>;

    /// Every subnet.
    async fn list(&self) -> Result<Vec<Ipv6Subnet>, DomainError>;

    /// Subnets associated with a node.
    async fn list_by_node(&self, node: NodeId) -> Result<Vec<Ipv6Subnet>, DomainError>;
}

/// Storage for [`Vpc`] records.
#[async_trait]
pub trait VpcRepository: Send + Sync {
    /// Store a new VPC.
    async fn create(&self, vpc: &Vpc) -> Result<(), DomainError>;

    /// Find a VPC by identifier.
    async fn find_by_id(&self, id: VpcId) -> Result<Option<Vpc>, DomainError>;

    /// Replace the stored record of an existing VPC.
    async fn update(&self, vpc: &Vpc) -> Result<(), DomainError>;

    /// Remove a VPC.
    async fn delete(&self, id: VpcId) -> Result<(), DomainError>;

    /// Every VPC.
    async fn list(&self) -> Result<Vec<Vpc>, DomainError>;

    /// VPCs in a server group.
    async fn list_by_group(&self, group: ServerGroupId) -> Result<Vec<Vpc>, DomainError>;
}

/// Storage for [`SecurityGroup`] records.
#[async_trait]
pub trait SecurityGroupRepository: Send + Sync {
    /// Store a new group.
    async fn create(&self, group: &SecurityGroup) -> Result<(), DomainError>;

    /// Find a group by identifier.
    async fn find_by_id(&self, id: SecurityGroupId) -> Result<Option<SecurityGroup>, DomainError>;

    /// Replace the stored record of an existing group.
    async fn update(&self, group: &SecurityGroup) -> Result<(), DomainError>;

    /// Remove a group.
    async fn delete(&self, id: SecurityGroupId) -> Result<(), DomainError>;

    /// Every group.
    async fn list(&self) -> Result<Vec<SecurityGroup>, DomainError>;
}

/// Storage for NAT gateways, peerings, IP logs, and bandwidth records.
#[async_trait]
pub trait NetworkOperationsRepository: Send + Sync {
    /// Store a NAT gateway.
    async fn save_nat(&self, gateway: &NatGateway) -> Result<(), DomainError>;

    /// Find a NAT gateway.
    async fn find_nat(&self, id: NatGatewayId) -> Result<Option<NatGateway>, DomainError>;

    /// NAT gateways on a subnet.
    async fn list_nat_by_subnet(
        &self,
        subnet_id: VpcSubnetId,
    ) -> Result<Vec<NatGateway>, DomainError>;

    /// Store a peering.
    async fn save_peering(&self, peering: &Peering) -> Result<(), DomainError>;

    /// Find a peering.
    async fn find_peering(&self, id: PeeringId) -> Result<Option<Peering>, DomainError>;

    /// Every peering.
    async fn list_peerings(&self) -> Result<Vec<Peering>, DomainError>;

    /// Append an IP log entry.
    async fn append_ip_log(&self, entry: &IpLogEntry) -> Result<(), DomainError>;

    /// IP log entries for a server, newest last.
    async fn list_ip_log(&self, server_id: ServerId) -> Result<Vec<IpLogEntry>, DomainError>;

    /// Every IP log entry, newest last.
    async fn list_all_ip_logs(&self) -> Result<Vec<IpLogEntry>, DomainError>;

    /// Store a monthly bandwidth record.
    async fn save_bandwidth(&self, record: &BandwidthRecord) -> Result<(), DomainError>;

    /// Find a server's bandwidth record for a month.
    async fn find_bandwidth(
        &self,
        server_id: ServerId,
        month: &str,
    ) -> Result<Option<BandwidthRecord>, DomainError>;

    /// Every bandwidth record for a server, newest month first.
    async fn list_bandwidth(
        &self,
        server_id: ServerId,
    ) -> Result<Vec<BandwidthRecord>, DomainError>;

    /// Append a bandwidth sample.
    async fn append_bandwidth_sample(&self, sample: &BandwidthSample) -> Result<(), DomainError>;

    /// Bandwidth samples for a server between two instants, oldest first.
    async fn list_bandwidth_samples(
        &self,
        server_id: ServerId,
        from: jiff::Timestamp,
        to: jiff::Timestamp,
    ) -> Result<Vec<BandwidthSample>, DomainError>;
}

/// Run the [`IpPoolRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_ip_pool_contract(build: impl Fn() -> Arc<dyn IpPoolRepository>) {
    let repository = build();
    let mut pool = IpPool::new(
        IpPoolId::new(),
        "public".to_owned(),
        crate::ids::Ipv4Cidr::parse("10.0.0.0/24").expect("valid"),
        "10.0.0.1".parse().expect("valid"),
    )
    .expect("valid pool");
    let node = NodeId::new();
    pool.add_node(node);
    pool.add_node_group(crate::ids::NodeGroupId::new());
    pool.add_address(crate::pool::PoolIp::new(
        crate::ids::IpAddressId::new(),
        "10.0.0.10".parse().expect("valid"),
    ))
    .expect("address in subnet");
    repository.create(&pool).await.expect("create succeeds");
    assert_eq!(
        repository.find_by_id(pool.id()).await.expect("lookup"),
        Some(pool.clone())
    );
    assert_eq!(
        repository.list_by_node(node).await.expect("list"),
        vec![pool.clone()]
    );

    let mut updated = pool.clone();
    updated.set_reverse_dns(true);
    repository.update(&updated).await.expect("update succeeds");
    assert_eq!(repository.list().await.expect("list"), vec![updated]);

    repository.delete(pool.id()).await.expect("delete succeeds");
    assert_eq!(
        repository.find_by_id(pool.id()).await.expect("lookup"),
        None
    );
}

/// Run the [`Ipv6SubnetRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_ipv6_subnet_contract(build: impl Fn() -> Arc<dyn Ipv6SubnetRepository>) {
    let repository = build();
    let mut subnet = Ipv6Subnet::new(
        Ipv6SubnetId::new(),
        "public-v6".to_owned(),
        crate::ids::Ipv6Cidr::parse("2001:db8:1::/64").expect("valid"),
        "2001:db8:1::1".parse().expect("valid"),
    )
    .expect("valid subnet");
    let node = NodeId::new();
    subnet.add_node(node);
    subnet.add_node_group(crate::ids::NodeGroupId::new());
    repository.create(&subnet).await.expect("create succeeds");
    assert_eq!(
        repository.find_by_id(subnet.id()).await.expect("lookup"),
        Some(subnet.clone())
    );
    assert_eq!(
        repository.list_by_node(node).await.expect("list"),
        vec![subnet.clone()]
    );

    let mut updated = subnet.clone();
    updated.set_pool_id(Some(IpPoolId::new()));
    repository.update(&updated).await.expect("update succeeds");
    assert_eq!(repository.list().await.expect("list"), vec![updated]);

    repository
        .delete(subnet.id())
        .await
        .expect("delete succeeds");
    assert_eq!(
        repository.find_by_id(subnet.id()).await.expect("lookup"),
        None
    );
}

/// Run the [`VpcRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_vpc_contract(build: impl Fn() -> Arc<dyn VpcRepository>) {
    let repository = build();
    let group = ServerGroupId::new();
    let vpc = Vpc::new(
        VpcId::new(),
        "prod".to_owned(),
        leaf_kernel::id::UserId::new(),
        group,
    )
    .expect("valid vpc");
    repository.create(&vpc).await.expect("create succeeds");
    assert_eq!(
        repository.find_by_id(vpc.id()).await.expect("lookup"),
        Some(vpc.clone())
    );
    assert_eq!(
        repository.list_by_group(group).await.expect("list"),
        vec![vpc.clone()]
    );

    let mut updated = vpc.clone();
    updated.enable_nat(NatGatewayId::new());
    repository.update(&updated).await.expect("update succeeds");
    assert_eq!(repository.list().await.expect("list"), vec![updated]);

    repository.delete(vpc.id()).await.expect("delete succeeds");
    assert_eq!(repository.find_by_id(vpc.id()).await.expect("lookup"), None);
}

/// Run the [`SecurityGroupRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_security_group_contract(build: impl Fn() -> Arc<dyn SecurityGroupRepository>) {
    let repository = build();
    let group = SecurityGroup::new(SecurityGroupId::new(), "web".to_owned(), None).expect("valid");
    repository.create(&group).await.expect("create succeeds");
    assert_eq!(
        repository.find_by_id(group.id()).await.expect("lookup"),
        Some(group.clone())
    );

    let mut updated = group.clone();
    updated.assign_to(ServerId::new());
    repository.update(&updated).await.expect("update succeeds");
    assert_eq!(repository.list().await.expect("list"), vec![updated]);

    repository
        .delete(group.id())
        .await
        .expect("delete succeeds");
    assert_eq!(
        repository.find_by_id(group.id()).await.expect("lookup"),
        None
    );
}

/// Run the [`NetworkOperationsRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_network_operations_contract(
    build: impl Fn() -> Arc<dyn NetworkOperationsRepository>,
) {
    let repository = build();
    let subnet = VpcSubnetId::new();
    let mut gateway = NatGateway::new(NatGatewayId::new(), subnet);
    gateway.enable();
    repository.save_nat(&gateway).await.expect("save nat");
    assert_eq!(
        repository.find_nat(gateway.id()).await.expect("lookup"),
        Some(gateway.clone())
    );
    assert_eq!(
        repository.list_nat_by_subnet(subnet).await.expect("list"),
        vec![gateway]
    );

    let mut peering =
        Peering::request(PeeringId::new(), VpcId::new(), VpcId::new()).expect("valid peering");
    repository.save_peering(&peering).await.expect("save");
    peering.accept().expect("accept");
    repository.save_peering(&peering).await.expect("update");
    assert_eq!(
        repository.find_peering(peering.id()).await.expect("lookup"),
        Some(peering.clone())
    );
    assert_eq!(repository.list_peerings().await.expect("list").len(), 1);

    let server = ServerId::new();
    let at: jiff::Timestamp = "2026-12-15T10:00:00Z".parse().expect("valid");
    let entry = IpLogEntry::new(
        IpLogId::new(),
        Some(server),
        "10.0.0.10".parse().expect("valid"),
        None,
        crate::pool::IpLogAction::Allocate,
        at,
    );
    repository.append_ip_log(&entry).await.expect("append");
    assert_eq!(
        repository.list_ip_log(server).await.expect("list"),
        vec![entry.clone()]
    );
    assert_eq!(repository.list_all_ip_logs().await.expect("list").len(), 1);

    let record = BandwidthRecord {
        server_id: server,
        month: "2026-12".to_owned(),
        used_bytes: 1024,
        limit_bytes: Some(2048),
    };
    repository.save_bandwidth(&record).await.expect("save");
    assert_eq!(
        repository
            .find_bandwidth(server, "2026-12")
            .await
            .expect("lookup"),
        Some(record.clone())
    );
    assert_eq!(
        repository.list_bandwidth(server).await.expect("list"),
        vec![record]
    );

    let sample = BandwidthSample {
        server_id: server,
        at,
        bytes: 512,
    };
    repository
        .append_bandwidth_sample(&sample)
        .await
        .expect("append");
    let samples = repository
        .list_bandwidth_samples(
            server,
            "2026-12-01T00:00:00Z".parse().expect("valid"),
            "2026-12-31T23:59:59Z".parse().expect("valid"),
        )
        .await
        .expect("list");
    assert_eq!(samples, vec![sample]);
}

/// Storage for [`DnsServer`] records.
#[async_trait]
pub trait DnsServerRepository: Send + Sync {
    /// Store a new server.
    async fn create(&self, server: &DnsServer) -> Result<(), DomainError>;

    /// Find a server by identifier.
    async fn find_by_id(&self, id: DnsServerId) -> Result<Option<DnsServer>, DomainError>;

    /// Replace the stored record of an existing server.
    async fn update(&self, server: &DnsServer) -> Result<(), DomainError>;

    /// Remove a server.
    async fn delete(&self, id: DnsServerId) -> Result<(), DomainError>;

    /// Every server.
    async fn list(&self) -> Result<Vec<DnsServer>, DomainError>;
}

/// Storage for [`DnsZone`] records.
#[async_trait]
pub trait DnsZoneRepository: Send + Sync {
    /// Store a new zone.
    async fn create(&self, zone: &DnsZone) -> Result<(), DomainError>;

    /// Find a zone by identifier.
    async fn find_by_id(&self, id: DnsZoneId) -> Result<Option<DnsZone>, DomainError>;

    /// Replace the stored record of an existing zone.
    async fn update(&self, zone: &DnsZone) -> Result<(), DomainError>;

    /// Remove a zone.
    async fn delete(&self, id: DnsZoneId) -> Result<(), DomainError>;

    /// Every zone.
    async fn list(&self) -> Result<Vec<DnsZone>, DomainError>;

    /// Zones hosted on one server.
    async fn list_by_server(&self, server_id: DnsServerId) -> Result<Vec<DnsZone>, DomainError>;
}

/// Storage for [`DomainForwarding`] records.
#[async_trait]
pub trait DomainForwardingRepository: Send + Sync {
    /// Store a new entry.
    async fn create(&self, entry: &DomainForwarding) -> Result<(), DomainError>;

    /// Find an entry by identifier.
    async fn find_by_id(
        &self,
        id: DomainForwardingId,
    ) -> Result<Option<DomainForwarding>, DomainError>;

    /// Remove an entry.
    async fn delete(&self, id: DomainForwardingId) -> Result<(), DomainError>;

    /// Every entry.
    async fn list(&self) -> Result<Vec<DomainForwarding>, DomainError>;

    /// Entries served by one node.
    async fn list_by_node(&self, node: NodeId) -> Result<Vec<DomainForwarding>, DomainError>;
}

/// Run the [`DnsServerRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_dns_server_contract(build: impl Fn() -> Arc<dyn DnsServerRepository>) {
    let repository = build();
    let mut server = DnsServer::new(
        DnsServerId::new(),
        "pdns".to_owned(),
        "10.0.0.10",
        3306,
        "pdns".to_owned(),
        "pdns".to_owned(),
        "cipher".to_owned(),
    )
    .expect("valid server");
    repository.create(&server).await.expect("create");
    assert_eq!(
        repository.find_by_id(server.id()).await.expect("lookup"),
        Some(server.clone())
    );
    assert!(
        matches!(
            repository.create(&server).await,
            Err(DomainError::Conflict(_))
        ),
        "duplicate create is refused"
    );
    server.set_role(DnsRole::Secondary);
    repository.update(&server).await.expect("update");
    assert_eq!(
        repository.find_by_id(server.id()).await.expect("lookup"),
        Some(server.clone())
    );
    assert_eq!(repository.list().await.expect("list"), vec![server.clone()]);
    repository.delete(server.id()).await.expect("delete");
    assert_eq!(
        repository.find_by_id(server.id()).await.expect("lookup"),
        None
    );
}

/// Run the [`DnsZoneRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_dns_zone_contract(build: impl Fn() -> Arc<dyn DnsZoneRepository>) {
    let repository = build();
    let server_id = DnsServerId::new();
    let mut zone =
        DnsZone::new(DnsZoneId::new(), server_id, "example.com", None, 3600).expect("valid zone");
    repository.create(&zone).await.expect("create");
    assert_eq!(
        repository.find_by_id(zone.id()).await.expect("lookup"),
        Some(zone.clone())
    );
    assert!(
        matches!(
            repository.create(&zone).await,
            Err(DomainError::Conflict(_))
        ),
        "duplicate create is refused"
    );
    zone.add_record(
        DnsRecord::new(
            DnsRecordId::new(),
            "www".to_owned(),
            RecordType::A,
            "203.0.113.10".to_owned(),
            300,
        )
        .expect("valid record"),
    )
    .expect("added");
    repository.update(&zone).await.expect("update");
    assert_eq!(
        repository.find_by_id(zone.id()).await.expect("lookup"),
        Some(zone.clone())
    );
    assert_eq!(
        repository
            .list_by_server(server_id)
            .await
            .expect("list by server"),
        vec![zone.clone()]
    );
    repository.delete(zone.id()).await.expect("delete");
    assert_eq!(
        repository.find_by_id(zone.id()).await.expect("lookup"),
        None
    );
}

/// Run the [`DomainForwardingRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_domain_forwarding_contract(
    build: impl Fn() -> Arc<dyn DomainForwardingRepository>,
) {
    let repository = build();
    let node = NodeId::new();
    let at: jiff::Timestamp = "2026-12-16T10:00:00Z".parse().expect("valid");
    let entry = DomainForwarding::new(
        DomainForwardingId::new(),
        node,
        ServerId::new(),
        "app.example.com",
        ForwardProtocol::Https,
        8443,
        "203.0.113.10".parse().expect("valid"),
        at,
    )
    .expect("valid forwarding");
    repository.create(&entry).await.expect("create");
    assert_eq!(
        repository.find_by_id(entry.id()).await.expect("lookup"),
        Some(entry.clone())
    );
    assert!(
        matches!(
            repository.create(&entry).await,
            Err(DomainError::Conflict(_))
        ),
        "duplicate create is refused"
    );
    assert_eq!(
        repository.list_by_node(node).await.expect("list by node"),
        vec![entry.clone()]
    );
    repository.delete(entry.id()).await.expect("delete");
    assert_eq!(
        repository.find_by_id(entry.id()).await.expect("lookup"),
        None
    );
}
