//! `NetworkingService`: IP pools, IPv6 subnets, VPCs, security groups, NAT
//! gateways, peering, and bandwidth metering with overuse suspension.
//!
//! Bandwidth accounting is the place where the domain and the server record
//! meet: a month's usage over the limit suspends the server's network, and
//! unsuspending clears the flag.

use std::collections::BTreeMap;

use domain_audit::{
    AuditContext, AuditDraft, AuditEvent, AuditOutcome, AuditSink, AuditSubject, FieldChange,
    SubjectType,
};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;

use domain_networking::{
    BandwidthRecord, BandwidthSample, IpAddressId, IpLogAction, IpLogEntry, IpPool, IpPoolId,
    IpPoolRepository, Ipv4Cidr, Ipv6Allocation, Ipv6Cidr, Ipv6Mode, Ipv6Subnet, Ipv6SubnetId,
    Ipv6SubnetRepository, NatGateway, NatGatewayId, NetworkOperationsRepository, NodeGroupId,
    Peering, PeeringId, PoolIp, SecurityGroup, SecurityGroupId, SecurityGroupRepository,
    SecurityRule, ServerGroupId, Vpc, VpcId, VpcRepository, VpcSubnet, VpcSubnetId, router_address,
};
use domain_nodes::gateway::{InstanceRef, NodeGateway, NodeResourceGateway};
use domain_platform::TemplateMailer;
use domain_servers::{
    BandwidthLimitGb, Server, ServerOwner, ServerRepository, SpeedCapMbps, SpeedCaps,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use serde_json::json;

/// What a caller supplies to create an IP pool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewIpPool {
    /// The pool name.
    pub name: String,
    /// The subnet in CIDR notation.
    pub cidr: String,
    /// The gateway address inside the subnet.
    pub gateway: Ipv4Addr,
    /// DNS servers handed to servers in the pool.
    pub dns_servers: Vec<IpAddr>,
    /// Nodes the pool serves.
    pub nodes: Vec<NodeId>,
    /// Node groups whose member nodes the pool serves.
    pub node_groups: Vec<NodeGroupId>,
    /// Initial addresses added to the pool as free.
    pub addresses: Vec<Ipv4Addr>,
}

/// What a caller supplies to update an IP pool's editable settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateIpPool {
    /// The pool name.
    pub name: String,
    /// DNS servers handed to servers in the pool.
    pub dns_servers: Vec<IpAddr>,
    /// Nodes the pool serves.
    pub nodes: Vec<NodeId>,
    /// Node groups whose member nodes the pool serves.
    pub node_groups: Vec<NodeGroupId>,
}

/// What a caller supplies to create an IPv6 subnet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewIpv6Subnet {
    /// The subnet name.
    pub name: String,
    /// The subnet in CIDR notation.
    pub cidr: String,
    /// The gateway address inside the subnet.
    pub gateway: Ipv6Addr,
    /// DNS servers handed to servers in the subnet.
    pub dns_servers: Vec<IpAddr>,
    /// Nodes the subnet serves.
    pub nodes: Vec<NodeId>,
    /// Node groups whose member nodes the subnet serves.
    pub node_groups: Vec<NodeGroupId>,
    /// How the subnet hands public addresses to servers.
    pub mode: Ipv6Mode,
}

/// What a caller supplies to update an IPv6 subnet's editable settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateIpv6Subnet {
    /// The subnet name.
    pub name: String,
    /// DNS servers handed to servers in the subnet.
    pub dns_servers: Vec<IpAddr>,
    /// Nodes the subnet serves.
    pub nodes: Vec<NodeId>,
    /// Node groups whose member nodes the subnet serves.
    pub node_groups: Vec<NodeGroupId>,
    /// How the subnet hands public addresses to servers; absent keeps the
    /// current mode.
    pub mode: Option<Ipv6Mode>,
}

/// The most addresses one range request may add.
const MAX_POOL_ADDRESS_RANGE: usize = 5000;

fn ensure_dns_limit(servers: &[IpAddr]) -> Result<(), DomainError> {
    if servers.len() > 2 {
        return Err(DomainError::validation(
            "dns_servers",
            "at most two dns servers",
        ));
    }
    Ok(())
}

/// IP pool, VPC, security group, peering, and bandwidth use cases.
pub struct NetworkingService {
    pools: Arc<dyn IpPoolRepository>,
    ipv6: Arc<dyn Ipv6SubnetRepository>,
    vpcs: Arc<dyn VpcRepository>,
    groups: Arc<dyn SecurityGroupRepository>,
    operations: Arc<dyn NetworkOperationsRepository>,
    servers: Arc<dyn ServerRepository>,
    gateway: Arc<dyn NodeResourceGateway>,
    plans: Arc<dyn domain_platform::VpsPlanRepository>,
    node_groups: Arc<dyn domain_platform::NodeGroupRepository>,
    template_mailer: Option<Arc<dyn TemplateMailer>>,
    audit: Arc<dyn AuditSink>,
}

impl NetworkingService {
    /// Build the service over its ports.
    #[expect(
        clippy::too_many_arguments,
        reason = "the networking service composes every network port in one place"
    )]
    #[must_use]
    pub fn new(
        pools: Arc<dyn IpPoolRepository>,
        ipv6: Arc<dyn Ipv6SubnetRepository>,
        vpcs: Arc<dyn VpcRepository>,
        groups: Arc<dyn SecurityGroupRepository>,
        operations: Arc<dyn NetworkOperationsRepository>,
        servers: Arc<dyn ServerRepository>,
        gateway: Arc<dyn NodeGateway>,
        plans: Arc<dyn domain_platform::VpsPlanRepository>,
        node_groups: Arc<dyn domain_platform::NodeGroupRepository>,
        audit: Arc<dyn AuditSink>,
    ) -> Self {
        let gateway: Arc<dyn NodeResourceGateway> = gateway;
        Self {
            pools,
            ipv6,
            vpcs,
            groups,
            operations,
            servers,
            gateway,
            plans,
            node_groups,
            template_mailer: None,
            audit,
        }
    }

    /// Attach the mailer that renders and sends bandwidth overuse notices.
    #[must_use]
    pub fn with_template_mailer(mut self, mailer: Arc<dyn TemplateMailer>) -> Self {
        self.template_mailer = Some(mailer);
        self
    }

    async fn send_bandwidth_overuse(&self, server: &Server) {
        let Some(mailer) = &self.template_mailer else {
            return;
        };
        let ServerOwner::User(owner) = server.owner() else {
            return;
        };
        let ip = match self.servers.list_allocations(server.node_id()).await {
            Ok(allocations) => allocations
                .into_iter()
                .filter(|allocation| allocation.server_id() == Some(server.id()))
                .min_by_key(|allocation| (u8::from(!allocation.is_primary()), allocation.port()))
                .map_or_else(String::new, |allocation| allocation.ip().to_string()),
            Err(error) => {
                tracing::warn!(
                    server = %server.id(),
                    error = %error,
                    "could not read the server allocation for a template email"
                );
                String::new()
            }
        };
        let usage = server
            .bandwidth_usage()
            .percent_of(server.bandwidth_limit())
            .map_or_else(
                || format!("{} bytes", server.bandwidth_usage().used_bytes()),
                |percent| format!("{percent:.0}%"),
            );
        let mut variables = BTreeMap::new();
        variables.insert(
            "hostname".to_owned(),
            server
                .hostname()
                .unwrap_or_else(|| server.name())
                .to_owned(),
        );
        variables.insert("ip".to_owned(), ip);
        variables.insert("usage".to_owned(), usage);
        mailer
            .send_template(
                owner,
                domain_platform::EmailTemplateKind::BandwidthOveruse,
                variables,
            )
            .await;
    }
    /// Create an IPv4 pool.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank name, malformed CIDR,
    /// gateway outside the subnet, more than two DNS servers, more than 5000
    /// initial addresses, or an address outside the subnet, and
    /// [`DomainError::Conflict`] for a duplicate initial address.
    pub async fn create_pool(&self, new: NewIpPool) -> Result<IpPool, DomainError> {
        ensure_dns_limit(&new.dns_servers)?;
        if new.addresses.len() > MAX_POOL_ADDRESS_RANGE {
            return Err(DomainError::validation(
                "addresses",
                format!("at most {MAX_POOL_ADDRESS_RANGE} addresses"),
            ));
        }
        let cidr = Ipv4Cidr::parse(&new.cidr)?;
        let mut pool = IpPool::new(IpPoolId::new(), new.name, cidr, new.gateway)?;
        pool.set_dns_servers(new.dns_servers);
        pool.set_nodes(new.nodes);
        pool.set_node_groups(new.node_groups);
        for address in new.addresses {
            pool.add_address(PoolIp::new(IpAddressId::new(), address))?;
        }
        self.pools.create(&pool).await?;
        Ok(pool)
    }

    /// Update an IP pool's name, DNS servers, nodes, and node groups.
    ///
    /// The network, gateway, and addresses stay unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown pool and
    /// [`DomainError::Validation`] for a blank name or more than two DNS
    /// servers.
    pub async fn update_pool(
        &self,
        id: IpPoolId,
        update: UpdateIpPool,
    ) -> Result<IpPool, DomainError> {
        ensure_dns_limit(&update.dns_servers)?;
        let mut pool = self
            .pools
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("ip pool"))?;
        pool.rename(update.name)?;
        pool.set_dns_servers(update.dns_servers);
        pool.set_nodes(update.nodes);
        pool.set_node_groups(update.node_groups);
        self.pools.update(&pool).await?;
        Ok(pool)
    }

    /// Remove an address that is not assigned to a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown pool or address and
    /// [`DomainError::Conflict`] when the address is assigned to a server.
    pub async fn remove_address(
        &self,
        id: IpPoolId,
        address: IpAddressId,
    ) -> Result<IpPool, DomainError> {
        let mut pool = self
            .pools
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("ip pool"))?;
        pool.remove_address(address)?;
        self.pools.update(&pool).await?;
        Ok(pool)
    }

    /// Every IPv4 pool.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_pools(&self) -> Result<Vec<IpPool>, DomainError> {
        self.pools.list().await
    }

    /// Pools serving a node directly or through one of its node groups.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn pools_on(&self, node: NodeId) -> Result<Vec<IpPool>, DomainError> {
        let groups = self.node_group_ids_of(node).await?;
        let pools = self.pools.list().await?;
        Ok(pools
            .into_iter()
            .filter(|pool| {
                pool.nodes().contains(&node)
                    || pool
                        .node_groups()
                        .iter()
                        .any(|group| groups.contains(group))
            })
            .collect())
    }

    /// IPv6 subnets serving a node directly or through one of its node groups.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn subnets_on(&self, node: NodeId) -> Result<Vec<Ipv6Subnet>, DomainError> {
        let groups = self.node_group_ids_of(node).await?;
        let subnets = self.ipv6.list().await?;
        Ok(subnets
            .into_iter()
            .filter(|subnet| {
                subnet.nodes().contains(&node)
                    || subnet
                        .node_groups()
                        .iter()
                        .any(|group| groups.contains(group))
            })
            .collect())
    }

    async fn node_group_ids_of(
        &self,
        node: NodeId,
    ) -> Result<std::collections::BTreeSet<NodeGroupId>, DomainError> {
        let groups = self.node_groups.list().await?;
        Ok(groups
            .into_iter()
            .filter(|group| group.nodes().contains(&node))
            .map(|group| NodeGroupId::from_uuid(group.id().as_uuid()))
            .collect())
    }

    /// Add an address to a pool.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown pool,
    /// [`DomainError::Validation`] for an address outside the subnet, and
    /// [`DomainError::Conflict`] for a duplicate.
    pub async fn add_address(
        &self,
        id: IpPoolId,
        address: Ipv4Addr,
    ) -> Result<IpPool, DomainError> {
        let mut pool = self
            .pools
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("ip pool"))?;
        pool.add_address(PoolIp::new(domain_networking::IpAddressId::new(), address))?;
        self.pools.update(&pool).await?;
        Ok(pool)
    }

    /// Add every missing address between two inclusive endpoints.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown pool,
    /// [`DomainError::Validation`] for an inverted or out-of-subnet range or
    /// one longer than 5000 addresses, and propagates storage failures.
    pub async fn add_address_range(
        &self,
        id: IpPoolId,
        first: Ipv4Addr,
        last: Ipv4Addr,
    ) -> Result<IpPool, DomainError> {
        let mut pool = self
            .pools
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("ip pool"))?;
        pool.add_address_range(first, last, MAX_POOL_ADDRESS_RANGE)?;
        self.pools.update(&pool).await?;
        Ok(pool)
    }

    /// Allocate the next free address in a pool to a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown pool,
    /// [`DomainError::Conflict`] when the pool is exhausted, and propagates
    /// storage or audit failures.
    pub async fn allocate(
        &self,
        id: IpPoolId,
        server: ServerId,
        actor: Option<impl Into<AuditContext>>,
        now: jiff::Timestamp,
    ) -> Result<PoolIp, DomainError> {
        let context = match actor {
            Some(actor) => actor.into(),
            None => AuditContext::system("networking", Some("ip_allocation")),
        };
        let log_actor = context.user_id();
        let mut pool = self
            .pools
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("ip pool"))?;
        let allocated = pool.allocate(server)?;
        self.pools.update(&pool).await?;
        self.operations
            .append_ip_log(&IpLogEntry::new(
                domain_networking::IpLogId::new(),
                Some(server),
                IpAddr::V4(allocated.address()),
                log_actor,
                IpLogAction::Allocate,
                now,
            ))
            .await?;
        let server_record = self.servers.find_by_id(server).await?;
        let subject = AuditSubject::new(
            SubjectType::IpAllocation,
            allocated.address().to_string(),
            Some(pool.name().to_owned()),
        )?;
        let changes: Vec<FieldChange> = [
            FieldChange::diff("state", Some(json!("free")), Some(json!("assigned"))),
            FieldChange::diff("server_id", None, Some(json!(server.to_string()))),
        ]
        .into_iter()
        .flatten()
        .collect();
        let draft = scoped_to_server(
            context
                .draft(AuditEvent::IpAllocationCreated, now)
                .with_outcome(AuditOutcome::Success)
                .with_server(server)
                .with_subject(subject)
                .with_changes(changes)
                .with_properties(json!({
                    "pool_id": pool.id().to_string(),
                    "address": allocated.address().to_string(),
                    "server_id": server.to_string(),
                })),
            server_record.as_ref(),
        );
        self.audit.append(&draft).await?;
        Ok(allocated)
    }

    /// Release every address a server holds across pools.
    ///
    /// # Errors
    ///
    /// Propagates storage or audit failures.
    pub async fn release_server(
        &self,
        server: ServerId,
        actor: Option<impl Into<AuditContext>>,
        now: jiff::Timestamp,
    ) -> Result<(), DomainError> {
        let context = match actor {
            Some(actor) => actor.into(),
            None => AuditContext::system("networking", Some("ip_allocation")),
        };
        let log_actor = context.user_id();
        let server_record = self.servers.find_by_id(server).await?;
        for mut pool in self.pools.list().await? {
            let addresses = pool.addresses_for(server);
            if addresses.is_empty() {
                continue;
            }
            pool.release_server(server);
            self.pools.update(&pool).await?;
            for address in addresses {
                self.operations
                    .append_ip_log(&IpLogEntry::new(
                        domain_networking::IpLogId::new(),
                        Some(server),
                        IpAddr::V4(address.address()),
                        log_actor,
                        IpLogAction::Release,
                        now,
                    ))
                    .await?;
                let subject = AuditSubject::new(
                    SubjectType::IpAllocation,
                    address.address().to_string(),
                    Some(pool.name().to_owned()),
                )?;
                let changes: Vec<FieldChange> = [
                    FieldChange::diff("state", Some(json!("assigned")), Some(json!("free"))),
                    FieldChange::diff("server_id", Some(json!(server.to_string())), None),
                ]
                .into_iter()
                .flatten()
                .collect();
                let draft = scoped_to_server(
                    context
                        .draft(AuditEvent::IpAllocationReleased, now)
                        .with_outcome(AuditOutcome::Success)
                        .with_server(server)
                        .with_subject(subject)
                        .with_changes(changes)
                        .with_properties(json!({
                            "pool_id": pool.id().to_string(),
                            "address": address.address().to_string(),
                            "server_id": server.to_string(),
                        })),
                    server_record.as_ref(),
                );
                self.audit.append(&draft).await?;
            }
        }
        for mut subnet in self.ipv6.list().await? {
            let released = subnet.release_server(server);
            if released.is_empty() {
                continue;
            }
            self.ipv6.update(&subnet).await?;
            for allocation in released {
                let (log_address, text) = ipv6_allocation_text(&allocation);
                self.operations
                    .append_ip_log(&IpLogEntry::new(
                        domain_networking::IpLogId::new(),
                        Some(server),
                        log_address,
                        log_actor,
                        IpLogAction::Release,
                        now,
                    ))
                    .await?;
                let changes: Vec<FieldChange> = [
                    FieldChange::diff("state", Some(json!("assigned")), Some(json!("free"))),
                    FieldChange::diff("server_id", Some(json!(server.to_string())), None),
                ]
                .into_iter()
                .flatten()
                .collect();
                self.audit_ipv6(
                    &context,
                    server,
                    &subnet,
                    &text,
                    AuditEvent::IpAllocationReleased,
                    changes,
                    now,
                )
                .await?;
            }
        }
        Ok(())
    }

    /// Set the PTR name for an address in a pool.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown pool or address,
    /// [`DomainError::Validation`] for a blank name, and propagates storage or
    /// audit failures.
    pub async fn set_ptr(
        &self,
        pool_id: IpPoolId,
        address: Ipv4Addr,
        ptr: String,
        actor: impl Into<AuditContext>,
    ) -> Result<IpPool, DomainError> {
        let context: AuditContext = actor.into();
        let mut pool = self
            .pools
            .find_by_id(pool_id)
            .await?
            .ok_or_else(|| DomainError::not_found("ip pool"))?;
        let previous = pool
            .find_address_by_value(address)
            .and_then(|ip| ip.ptr().map(str::to_owned));
        pool.set_ptr(address, ptr.clone())?;
        self.pools.update(&pool).await?;
        if let Some(change) = FieldChange::diff(
            "ptr",
            previous.map(|value| json!(value)),
            Some(json!(ptr.clone())),
        ) {
            let subject = AuditSubject::new(
                SubjectType::IpAllocation,
                address.to_string(),
                Some(pool.name().to_owned()),
            )?;
            let draft = context
                .draft(AuditEvent::IpAllocationUpdated, jiff::Timestamp::now())
                .with_outcome(AuditOutcome::Success)
                .with_subject(subject)
                .with_changes(vec![change])
                .with_properties(json!({
                    "pool_id": pool.id().to_string(),
                    "address": address.to_string(),
                    "ptr": ptr,
                }));
            self.audit.append(&draft).await?;
        }
        Ok(pool)
    }

    /// IP log entries for a server.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn server_ip_log(&self, server: ServerId) -> Result<Vec<IpLogEntry>, DomainError> {
        self.operations.list_ip_log(server).await
    }

    /// Every IP log entry.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn all_ip_logs(&self) -> Result<Vec<IpLogEntry>, DomainError> {
        self.operations.list_all_ip_logs().await
    }

    /// Create an IPv6 subnet.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank name, malformed CIDR,
    /// gateway outside the subnet, or more than two DNS servers.
    pub async fn create_ipv6(&self, new: NewIpv6Subnet) -> Result<Ipv6Subnet, DomainError> {
        ensure_dns_limit(&new.dns_servers)?;
        let cidr = Ipv6Cidr::parse(&new.cidr)?;
        let mut subnet = Ipv6Subnet::new(Ipv6SubnetId::new(), new.name, cidr, new.gateway)?;
        subnet.set_mode(new.mode)?;
        subnet.set_dns_servers(new.dns_servers);
        subnet.set_nodes(new.nodes);
        subnet.set_node_groups(new.node_groups);
        self.ipv6.create(&subnet).await?;
        Ok(subnet)
    }

    /// Update an IPv6 subnet's name, mode, DNS servers, nodes, and node groups.
    ///
    /// The network, gateway, and allocations stay unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown subnet and
    /// [`DomainError::Validation`] for a blank name, more than two DNS
    /// servers, or a mode incompatible with the subnet or its allocations.
    pub async fn update_ipv6(
        &self,
        id: Ipv6SubnetId,
        update: UpdateIpv6Subnet,
    ) -> Result<Ipv6Subnet, DomainError> {
        ensure_dns_limit(&update.dns_servers)?;
        let mut subnet = self
            .ipv6
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("ipv6 subnet"))?;
        subnet.rename(update.name)?;
        if let Some(mode) = update.mode {
            subnet.set_mode(mode)?;
        }
        subnet.set_dns_servers(update.dns_servers);
        subnet.set_nodes(update.nodes);
        subnet.set_node_groups(update.node_groups);
        self.ipv6.update(&subnet).await?;
        Ok(subnet)
    }

    /// Every IPv6 subnet.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_ipv6(&self) -> Result<Vec<Ipv6Subnet>, DomainError> {
        self.ipv6.list().await
    }

    /// Allocate the next address from an IPv6 subnet.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown subnet,
    /// [`DomainError::Conflict`] when exhausted, and propagates storage or
    /// audit failures.
    pub async fn allocate_ipv6(
        &self,
        id: Ipv6SubnetId,
        actor: impl Into<AuditContext>,
    ) -> Result<Ipv6Addr, DomainError> {
        let context: AuditContext = actor.into();
        let mut subnet = self
            .ipv6
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("ipv6 subnet"))?;
        let address = subnet.allocate()?;
        self.ipv6.update(&subnet).await?;
        let subject = AuditSubject::new(SubjectType::IpAllocation, address.to_string(), None)?;
        let changes: Vec<FieldChange> =
            FieldChange::diff("address", None, Some(json!(address.to_string())))
                .into_iter()
                .collect();
        let draft = context
            .draft(AuditEvent::IpAllocationCreated, jiff::Timestamp::now())
            .with_outcome(AuditOutcome::Success)
            .with_subject(subject)
            .with_changes(changes)
            .with_properties(json!({
                "subnet_id": id.to_string(),
                "address": address.to_string(),
            }));
        self.audit.append(&draft).await?;
        Ok(address)
    }

    /// Grant a delegated `/64` router prefix from a subnet to an existing
    /// server on one of the subnet's nodes.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown subnet or server,
    /// [`DomainError::Validation`] when the subnet does not serve the server's
    /// node or its mode does not allocate router prefixes, and
    /// [`DomainError::Conflict`] when the server already has a prefix or the
    /// subnet has no free `/64` block.
    pub async fn allocate_router_prefix(
        &self,
        id: Ipv6SubnetId,
        server: ServerId,
        actor: impl Into<AuditContext>,
    ) -> Result<Ipv6Cidr, DomainError> {
        let context: AuditContext = actor.into();
        let now = jiff::Timestamp::now();
        let mut subnet = self
            .ipv6
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("ipv6 subnet"))?;
        let record = self
            .servers
            .find_by_id(server)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        if !self.subnet_serves_node(&subnet, record.node_id()).await? {
            return Err(DomainError::validation(
                "server",
                "the server is not on a node this subnet serves",
            ));
        }
        let prefix = subnet.allocate_router_prefix(server)?;
        self.ipv6.update(&subnet).await?;
        let (log_address, text) = ipv6_allocation_text(&Ipv6Allocation::Router(prefix));
        self.operations
            .append_ip_log(&IpLogEntry::new(
                domain_networking::IpLogId::new(),
                Some(server),
                log_address,
                context.user_id(),
                IpLogAction::Allocate,
                now,
            ))
            .await?;
        let changes: Vec<FieldChange> = [
            FieldChange::diff("state", None, Some(json!("assigned"))),
            FieldChange::diff("server_id", None, Some(json!(server.to_string()))),
        ]
        .into_iter()
        .flatten()
        .collect();
        self.audit_ipv6(
            &context,
            server,
            &subnet,
            &text,
            AuditEvent::IpAllocationCreated,
            changes,
            now,
        )
        .await?;
        Ok(prefix)
    }

    async fn subnet_serves_node(
        &self,
        subnet: &Ipv6Subnet,
        node: NodeId,
    ) -> Result<bool, DomainError> {
        if subnet.nodes().contains(&node) {
            return Ok(true);
        }
        let groups = self.node_group_ids_of(node).await?;
        Ok(subnet
            .node_groups()
            .iter()
            .any(|group| groups.contains(group)))
    }

    async fn allocate_ipv6_for(
        &self,
        id: Ipv6SubnetId,
        server: ServerId,
        actor: UserId,
        now: jiff::Timestamp,
    ) -> Result<Ipv6Allocation, DomainError> {
        let context: AuditContext = actor.into();
        let mut subnet = self
            .ipv6
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("ipv6 subnet"))?;
        let allocation = if subnet.mode().allows_address() {
            Ipv6Allocation::Address(subnet.allocate_address_for(server)?)
        } else {
            Ipv6Allocation::Router(subnet.allocate_router_prefix(server)?)
        };
        self.ipv6.update(&subnet).await?;
        let (log_address, text) = ipv6_allocation_text(&allocation);
        self.operations
            .append_ip_log(&IpLogEntry::new(
                domain_networking::IpLogId::new(),
                Some(server),
                log_address,
                context.user_id(),
                IpLogAction::Allocate,
                now,
            ))
            .await?;
        let changes: Vec<FieldChange> = [
            FieldChange::diff("state", None, Some(json!("assigned"))),
            FieldChange::diff("server_id", None, Some(json!(server.to_string()))),
        ]
        .into_iter()
        .flatten()
        .collect();
        self.audit_ipv6(
            &context,
            server,
            &subnet,
            &text,
            AuditEvent::IpAllocationCreated,
            changes,
            now,
        )
        .await?;
        Ok(allocation)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the audit draft needs the context, server, subnet, address, event, changes, and time"
    )]
    async fn audit_ipv6(
        &self,
        context: &AuditContext,
        server: ServerId,
        subnet: &Ipv6Subnet,
        address: &str,
        event: AuditEvent,
        changes: Vec<FieldChange>,
        now: jiff::Timestamp,
    ) -> Result<(), DomainError> {
        let record = self.servers.find_by_id(server).await?;
        let subject = AuditSubject::new(
            SubjectType::IpAllocation,
            address.to_owned(),
            Some(subnet.name().to_owned()),
        )?;
        let draft = scoped_to_server(
            context
                .draft(event, now)
                .with_outcome(AuditOutcome::Success)
                .with_server(server)
                .with_subject(subject)
                .with_changes(changes)
                .with_properties(json!({
                    "subnet_id": subnet.id().to_string(),
                    "address": address,
                    "server_id": server.to_string(),
                })),
            record.as_ref(),
        );
        self.audit.append(&draft).await.map(|_| ())
    }

    /// Create a VPC.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank name and
    /// [`DomainError::Conflict`] for a duplicate name in the same group.
    pub async fn create_vpc(
        &self,
        name: String,
        owner: UserId,
        group: ServerGroupId,
    ) -> Result<Vpc, DomainError> {
        let vpc = Vpc::new(VpcId::new(), name, owner, group)?;
        for existing in self.vpcs.list().await? {
            vpc.ensure_unique_name(&existing)?;
        }
        self.vpcs.create(&vpc).await?;
        Ok(vpc)
    }

    /// Every VPC, narrowed to the caller's own unless an administrator.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_vpcs(&self, owner: UserId, admin: bool) -> Result<Vec<Vpc>, DomainError> {
        let vpcs = self.vpcs.list().await?;
        if admin {
            return Ok(vpcs);
        }
        Ok(vpcs
            .into_iter()
            .filter(|vpc| vpc.owner() == owner)
            .collect())
    }

    /// Add a subnet to a VPC.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown VPC and
    /// [`DomainError::Validation`] for an overlapping CIDR or gateway outside
    /// the subnet.
    pub async fn add_vpc_subnet(
        &self,
        vpc_id: VpcId,
        cidr: String,
        gateway: Ipv4Addr,
    ) -> Result<Vpc, DomainError> {
        let mut vpc = self
            .vpcs
            .find_by_id(vpc_id)
            .await?
            .ok_or_else(|| DomainError::not_found("vpc"))?;
        let subnet = VpcSubnet::new(VpcSubnetId::new(), Ipv4Cidr::parse(&cidr)?, gateway)?;
        vpc.add_subnet(subnet)?;
        self.vpcs.update(&vpc).await?;
        Ok(vpc)
    }

    /// Delete a VPC with no attached servers.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown VPC and
    /// [`DomainError::Conflict`] when servers are attached.
    pub async fn delete_vpc(&self, id: VpcId) -> Result<(), DomainError> {
        let vpc = self
            .vpcs
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("vpc"))?;
        vpc.ensure_deletable()?;
        self.vpcs.delete(id).await
    }

    /// Attach a server to a VPC subnet, allocating an address.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown VPC and
    /// [`DomainError::Conflict`] when the subnet is exhausted.
    pub async fn attach_vpc_server(
        &self,
        vpc_id: VpcId,
        server: ServerId,
    ) -> Result<Vpc, DomainError> {
        let mut vpc = self
            .vpcs
            .find_by_id(vpc_id)
            .await?
            .ok_or_else(|| DomainError::not_found("vpc"))?;
        let Some(subnet) = vpc.subnets().first().cloned() else {
            return Err(DomainError::conflict("the vpc has no subnet"));
        };
        let record = self
            .servers
            .find_by_id(server)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        // A VPC attachment is a plan feature; a plan that withholds it refuses
        // the attach before the subnet changes.
        if let Some(plan_id) = record.plan_id()
            && let Some(plan) = self
                .plans
                .find_by_id(domain_platform::VpsPlanId::from_uuid(plan_id))
                .await?
            && !plan.features().vpc
        {
            return Err(DomainError::Forbidden);
        }
        let mut subnet = subnet;
        subnet.attach(server)?;
        let id = subnet.id();
        vpc.remove_subnet(id)?;
        vpc.add_subnet(subnet)?;
        self.vpcs.update(&vpc).await?;
        Ok(vpc)
    }

    /// Create a security group.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank name.
    pub async fn create_security_group(
        &self,
        name: String,
        owner: Option<UserId>,
    ) -> Result<SecurityGroup, DomainError> {
        let group = SecurityGroup::new(SecurityGroupId::new(), name, owner)?;
        self.groups.create(&group).await?;
        Ok(group)
    }

    /// Every security group visible to the caller.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_security_groups(
        &self,
        owner: UserId,
        admin: bool,
    ) -> Result<Vec<SecurityGroup>, DomainError> {
        let groups = self.groups.list().await?;
        if admin {
            return Ok(groups);
        }
        Ok(groups
            .into_iter()
            .filter(|group| group.owner().is_none_or(|holder| holder == owner))
            .collect())
    }

    /// Add a rule to a security group.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown group and
    /// [`DomainError::Validation`] for an invalid rule.
    pub async fn add_security_rule(
        &self,
        id: SecurityGroupId,
        rule: SecurityRule,
    ) -> Result<SecurityGroup, DomainError> {
        let mut group = self
            .groups
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("security group"))?;
        group.add_rule(rule);
        self.groups.update(&group).await?;
        Ok(group)
    }

    /// Delete a security group not assigned to a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown group and
    /// [`DomainError::Conflict`] when assigned.
    pub async fn delete_security_group(&self, id: SecurityGroupId) -> Result<(), DomainError> {
        let group = self
            .groups
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("security group"))?;
        group.ensure_deletable()?;
        self.groups.delete(id).await
    }

    /// Create a NAT gateway on a VPC subnet.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown VPC.
    pub async fn create_nat(
        &self,
        vpc_id: VpcId,
        subnet_id: VpcSubnetId,
    ) -> Result<NatGateway, DomainError> {
        let mut vpc = self
            .vpcs
            .find_by_id(vpc_id)
            .await?
            .ok_or_else(|| DomainError::not_found("vpc"))?;
        if !vpc.subnets().iter().any(|subnet| subnet.id() == subnet_id) {
            return Err(DomainError::not_found("vpc subnet"));
        }
        let gateway = NatGateway::new(NatGatewayId::new(), subnet_id);
        self.operations.save_nat(&gateway).await?;
        vpc.enable_nat(gateway.id());
        self.vpcs.update(&vpc).await?;
        Ok(gateway)
    }

    /// Request a peering between two VPCs.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a VPC peers with itself.
    pub async fn request_peering(
        &self,
        requester: VpcId,
        target: VpcId,
    ) -> Result<Peering, DomainError> {
        let peering = Peering::request(PeeringId::new(), requester, target)?;
        self.operations.save_peering(&peering).await?;
        Ok(peering)
    }

    /// Accept a pending peering.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown peering and
    /// [`DomainError::Conflict`] when not pending.
    pub async fn accept_peering(&self, id: PeeringId) -> Result<Peering, DomainError> {
        let mut peering = self
            .operations
            .find_peering(id)
            .await?
            .ok_or_else(|| DomainError::not_found("peering"))?;
        peering.accept()?;
        self.operations.save_peering(&peering).await?;
        Ok(peering)
    }

    /// Record a bandwidth sample and update the monthly record, suspending the
    /// server's network when the limit is reached.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server and propagates
    /// storage failures.
    pub async fn record_bandwidth(
        &self,
        server: ServerId,
        month: &str,
        bytes: u64,
        now: jiff::Timestamp,
    ) -> Result<BandwidthRecord, DomainError> {
        let mut server_record = self
            .servers
            .find_by_id(server)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        let existing = self.operations.find_bandwidth(server, month).await?;
        let limit = server_record.bandwidth_limit().as_bytes();
        let mut record = existing.unwrap_or(BandwidthRecord {
            server_id: server,
            month: month.to_owned(),
            used_bytes: 0,
            limit_bytes: limit,
        });
        record.used_bytes = record.used_bytes.saturating_add(bytes);
        record.limit_bytes = limit;
        self.operations.save_bandwidth(&record).await?;
        self.operations
            .append_bandwidth_sample(&BandwidthSample {
                server_id: server,
                at: now,
                bytes,
            })
            .await?;

        // The server counter tracks the month too; its return value says the
        // limit was reached on this sample. Overuse suspends the network flag,
        // not the administrator suspension.
        let suspended_now = server_record.record_bandwidth(bytes);
        self.servers.update(&server_record).await?;
        if suspended_now {
            self.audit_bandwidth_suspension(&server_record, month, now)
                .await?;
            self.send_bandwidth_overuse(&server_record).await;
        }
        Ok(record)
    }

    async fn audit_bandwidth_suspension(
        &self,
        server: &domain_servers::Server,
        month: &str,
        now: jiff::Timestamp,
    ) -> Result<(), DomainError> {
        let used_bytes = server.bandwidth_usage().used_bytes();
        let limit_bytes = server.bandwidth_limit().as_bytes();
        let context = AuditContext::system("networking", Some("bandwidth_overuse"));
        let suspended_changes: Vec<FieldChange> =
            FieldChange::diff("suspended", Some(json!(false)), Some(json!(true)))
                .into_iter()
                .collect();
        let suspended = scoped_to_server(
            context
                .draft(AuditEvent::ServerSuspended, now)
                .with_outcome(AuditOutcome::Success)
                .with_changes(suspended_changes)
                .with_properties(json!({
                    "reason": "bandwidth_overuse",
                    "used_bytes": used_bytes,
                    "limit_bytes": limit_bytes,
                    "month": month,
                })),
            Some(server),
        );
        self.audit.append(&suspended).await?;
        let status_changes: Vec<FieldChange> =
            FieldChange::diff("status", Some(json!("active")), Some(json!("suspended")))
                .into_iter()
                .collect();
        let status = scoped_to_server(
            context
                .draft(AuditEvent::ServerStatusChanged, now)
                .with_outcome(AuditOutcome::Success)
                .with_changes(status_changes)
                .with_properties(json!({
                    "reason": "bandwidth_overuse",
                    "previous": "active",
                    "status": "suspended",
                    "used_bytes": used_bytes,
                    "limit_bytes": limit_bytes,
                    "month": month,
                })),
            Some(server),
        );
        self.audit.append(&status).await?;
        Ok(())
    }

    /// Clear a bandwidth overuse suspension.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server.
    pub async fn unsuspend_bandwidth(&self, server: ServerId) -> Result<(), DomainError> {
        let mut record = self
            .servers
            .find_by_id(server)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        record.unsuspend_bandwidth();
        self.servers.update(&record).await
    }

    /// Bandwidth records for a server.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn bandwidth_records(
        &self,
        server: ServerId,
    ) -> Result<Vec<BandwidthRecord>, DomainError> {
        self.operations.list_bandwidth(server).await
    }

    /// Bandwidth samples for a server in a time range.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn bandwidth_samples(
        &self,
        server: ServerId,
        from: jiff::Timestamp,
        to: jiff::Timestamp,
    ) -> Result<Vec<BandwidthSample>, DomainError> {
        self.operations
            .list_bandwidth_samples(server, from, to)
            .await
    }

    /// Replace a server's monthly bandwidth allowance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server and
    /// [`DomainError::Validation`] for a limit out of range.
    pub async fn set_bandwidth_limit(
        &self,
        server: ServerId,
        limit_gb: u64,
    ) -> Result<domain_servers::Server, DomainError> {
        let mut record = self
            .servers
            .find_by_id(server)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        let limit = BandwidthLimitGb::from_gb(limit_gb)?;
        record.set_bandwidth_limit(limit);
        self.servers.update(&record).await?;
        Ok(record)
    }

    /// Apply network speed caps to a server through its node.
    ///
    /// The node applies the caps to the running instance; the server record
    /// carries them for reads.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server and propagates
    /// the node's refusal.
    pub async fn set_speed_caps(
        &self,
        server: ServerId,
        upload_mbps: u32,
        download_mbps: u32,
        interface_speed_mbps: u32,
    ) -> Result<domain_servers::Server, DomainError> {
        let mut record = self
            .servers
            .find_by_id(server)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        let caps = SpeedCaps::new(
            SpeedCapMbps::from_mbps(upload_mbps),
            SpeedCapMbps::from_mbps(download_mbps),
            SpeedCapMbps::from_mbps(interface_speed_mbps),
        )?;
        if let Some(provider_id) = record.provider_id().map(str::to_owned) {
            let instance = InstanceRef::parse(record.kind().as_str(), &provider_id)?;
            self.gateway
                .apply_speed_caps(
                    record.node_id(),
                    &instance,
                    u64::from(upload_mbps),
                    u64::from(download_mbps),
                )
                .await?;
        }
        record.set_speed_caps(caps);
        self.servers.update(&record).await?;
        Ok(record)
    }

    /// Reset a server's bandwidth usage for a month.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server.
    pub async fn reset_bandwidth(&self, server: ServerId, month: &str) -> Result<(), DomainError> {
        let mut record = self
            .servers
            .find_by_id(server)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        if let Some(mut monthly) = self.operations.find_bandwidth(server, month).await? {
            monthly.used_bytes = 0;
            self.operations.save_bandwidth(&monthly).await?;
        }
        record.reset_bandwidth_usage();
        self.servers.update(&record).await
    }
}

#[async_trait::async_trait]
impl domain_servers::ServerAddressAllocator for NetworkingService {
    async fn allocate(
        &self,
        node: NodeId,
        server: ServerId,
        actor: UserId,
        ipv6: bool,
    ) -> Result<Vec<domain_servers::ServerAddress>, DomainError> {
        let pools = self.pools_on(node).await?;
        let mut allocated = Vec::new();
        if !pools.is_empty() {
            let mut chosen = None;
            for pool in &pools {
                if pool
                    .addresses()
                    .iter()
                    .any(domain_networking::PoolIp::is_free)
                {
                    chosen = Some(pool.id());
                    break;
                }
            }
            let pool_id =
                chosen.ok_or_else(|| DomainError::conflict("no free ip in the node pools"))?;
            let ip = self
                .allocate(pool_id, server, Some(actor), jiff::Timestamp::now())
                .await?;
            allocated.push(domain_servers::ServerAddress {
                address: ip.address().to_string(),
                pool_id: Some(pool_id.to_string()),
                primary: ip.is_primary(),
                ipv6: false,
                router: false,
            });
        }
        if ipv6 {
            let subnets = self.subnets_on(node).await?;
            if let Some(subnet) = subnets.first() {
                let allocation = self
                    .allocate_ipv6_for(subnet.id(), server, actor, jiff::Timestamp::now())
                    .await?;
                allocated.push(server_address(&allocation));
            }
        }
        Ok(allocated)
    }

    async fn release(&self, server: ServerId, actor: UserId) -> Result<(), DomainError> {
        self.release_server(server, Some(actor), jiff::Timestamp::now())
            .await
    }

    async fn list(
        &self,
        server: ServerId,
    ) -> Result<Vec<domain_servers::ServerAddress>, DomainError> {
        let mut addresses = Vec::new();
        for pool in self.pools.list().await? {
            for ip in pool.addresses_for(server) {
                addresses.push(domain_servers::ServerAddress {
                    address: ip.address().to_string(),
                    pool_id: Some(pool.id().to_string()),
                    primary: ip.is_primary(),
                    ipv6: false,
                    router: false,
                });
            }
        }
        for subnet in self.ipv6.list().await? {
            for allocation in subnet.allocations_for(server) {
                addresses.push(server_address(&allocation));
            }
        }
        Ok(addresses)
    }
}

fn scoped_to_server(mut draft: AuditDraft, server: Option<&domain_servers::Server>) -> AuditDraft {
    if let Some(server) = server {
        draft = draft
            .with_server(server.id())
            .with_node(server.node_id())
            .with_subject(AuditSubject::server(
                server.id(),
                Some(server.name().to_owned()),
            ));
        if let ServerOwner::Organization(organization) = server.owner() {
            draft = draft
                .with_organization(organization)
                .with_subject(AuditSubject::organization(organization, None));
        }
    }
    draft
}

fn server_address(allocation: &Ipv6Allocation) -> domain_servers::ServerAddress {
    match allocation {
        Ipv6Allocation::Address(address) => domain_servers::ServerAddress {
            address: address.to_string(),
            pool_id: None,
            primary: false,
            ipv6: true,
            router: false,
        },
        Ipv6Allocation::Router(prefix) => domain_servers::ServerAddress {
            address: format!("{}/{}", prefix.network(), prefix.prefix()),
            pool_id: None,
            primary: false,
            ipv6: true,
            router: true,
        },
    }
}

fn ipv6_allocation_text(allocation: &Ipv6Allocation) -> (IpAddr, String) {
    match allocation {
        Ipv6Allocation::Address(address) => (IpAddr::V6(*address), address.to_string()),
        Ipv6Allocation::Router(prefix) => (
            IpAddr::V6(router_address(*prefix)),
            format!("{}/{}", prefix.network(), prefix.prefix()),
        ),
    }
}
