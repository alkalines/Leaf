//! VPCs, their subnets, security groups, NAT gateways, and peering.

use std::collections::BTreeSet;
use std::net::Ipv4Addr;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};
use serde::{Deserialize, Serialize};

use crate::ids::{
    IpPoolId, Ipv4Cidr, NatGatewayId, PeeringId, SecurityGroupId, ServerGroupId, VpcId, VpcSubnetId,
};

/// A VPC subnet inside a VPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VpcSubnet {
    id: VpcSubnetId,
    cidr: Ipv4Cidr,
    gateway: Ipv4Addr,
    dhcp: bool,
    servers: BTreeSet<ServerId>,
    allocations: std::collections::BTreeMap<ServerId, Ipv4Addr>,
}

impl VpcSubnet {
    /// Create a subnet with DHCP disabled by default.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the gateway lies outside the
    /// CIDR.
    pub fn new(id: VpcSubnetId, cidr: Ipv4Cidr, gateway: Ipv4Addr) -> Result<Self, DomainError> {
        if !cidr.contains(gateway) {
            return Err(DomainError::validation("gateway", "outside the subnet"));
        }

        Ok(Self {
            id,
            cidr,
            gateway,
            dhcp: false,
            servers: BTreeSet::new(),
            allocations: std::collections::BTreeMap::new(),
        })
    }

    /// The subnet identifier.
    #[must_use]
    pub fn id(&self) -> VpcSubnetId {
        self.id
    }

    /// The subnet CIDR.
    #[must_use]
    pub fn cidr(&self) -> Ipv4Cidr {
        self.cidr
    }

    /// The gateway address.
    #[must_use]
    pub fn gateway(&self) -> Ipv4Addr {
        self.gateway
    }

    /// Whether DHCP is enabled on the subnet.
    #[must_use]
    pub fn dhcp_enabled(&self) -> bool {
        self.dhcp
    }

    /// Enable or disable DHCP.
    pub fn set_dhcp(&mut self, enabled: bool) {
        self.dhcp = enabled;
    }

    /// The servers attached to the subnet.
    #[must_use]
    pub fn servers(&self) -> &BTreeSet<ServerId> {
        &self.servers
    }

    /// The addresses allocated to attached servers.
    #[must_use]
    pub fn allocations(&self) -> &std::collections::BTreeMap<ServerId, Ipv4Addr> {
        &self.allocations
    }

    /// Attach a server, allocating the next free address.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the subnet is exhausted.
    pub fn attach(&mut self, server: ServerId) -> Result<Ipv4Addr, DomainError> {
        if let Some(existing) = self.allocations.get(&server) {
            return Ok(*existing);
        }

        let address = self
            .next_free()
            .ok_or_else(|| DomainError::conflict("the vpc subnet has no free address"))?;
        self.allocations.insert(server, address);
        self.servers.insert(server);
        Ok(address)
    }

    /// Detach a server, releasing its address.
    pub fn detach(&mut self, server: ServerId) -> Option<Ipv4Addr> {
        self.servers.remove(&server);
        self.allocations.remove(&server)
    }

    /// Refuse deleting a subnet with attached servers.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when servers are attached.
    pub fn ensure_deletable(&self) -> Result<(), DomainError> {
        if !self.servers.is_empty() {
            return Err(DomainError::conflict("the subnet has attached servers"));
        }

        Ok(())
    }

    fn next_free(&self) -> Option<Ipv4Addr> {
        let network = u32::from(self.cidr.network());
        let broadcast = u32::from(self.cidr.broadcast());
        let gateway = u32::from(self.gateway);
        let taken: BTreeSet<u32> = self.allocations.values().map(|ip| u32::from(*ip)).collect();

        for candidate in (network + 1)..broadcast {
            if candidate == gateway || taken.contains(&candidate) {
                continue;
            }
            return Some(Ipv4Addr::from(candidate));
        }

        None
    }
}

/// A virtual private cloud owned by a user inside a server group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vpc {
    id: VpcId,
    name: String,
    owner: UserId,
    server_group: ServerGroupId,
    subnets: Vec<VpcSubnet>,
    peering_ids: BTreeSet<PeeringId>,
    security_group_ids: BTreeSet<SecurityGroupId>,
    nat_gateway: Option<NatGatewayId>,
}

impl Vpc {
    /// Create an empty VPC.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn new(
        id: VpcId,
        name: String,
        owner: UserId,
        server_group: ServerGroupId,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }

        Ok(Self {
            id,
            name,
            owner,
            server_group,
            subnets: Vec::new(),
            peering_ids: BTreeSet::new(),
            security_group_ids: BTreeSet::new(),
            nat_gateway: None,
        })
    }

    /// The VPC identifier.
    #[must_use]
    pub fn id(&self) -> VpcId {
        self.id
    }

    /// The VPC name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The user who owns the VPC.
    #[must_use]
    pub fn owner(&self) -> UserId {
        self.owner
    }

    /// The server group the VPC belongs to.
    #[must_use]
    pub fn server_group(&self) -> ServerGroupId {
        self.server_group
    }

    /// The subnets in the VPC.
    #[must_use]
    pub fn subnets(&self) -> &[VpcSubnet] {
        &self.subnets
    }

    /// Add a subnet, rejecting overlap with an existing one.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the CIDR overlaps an existing
    /// subnet.
    pub fn add_subnet(&mut self, subnet: VpcSubnet) -> Result<(), DomainError> {
        if self
            .subnets
            .iter()
            .any(|existing| existing.cidr().overlaps(&subnet.cidr()))
        {
            return Err(DomainError::validation(
                "cidr",
                "overlaps an existing subnet",
            ));
        }

        self.subnets.push(subnet);
        Ok(())
    }

    /// Remove a subnet with no attached servers.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when absent and
    /// [`DomainError::Conflict`] when servers are attached.
    pub fn remove_subnet(&mut self, id: VpcSubnetId) -> Result<(), DomainError> {
        let position = self
            .subnets
            .iter()
            .position(|subnet| subnet.id() == id)
            .ok_or_else(|| DomainError::not_found("vpc subnet"))?;
        self.subnets[position].ensure_deletable()?;
        self.subnets.remove(position);
        Ok(())
    }

    /// The number of servers attached across every subnet.
    #[must_use]
    pub fn attached_server_count(&self) -> usize {
        self.subnets
            .iter()
            .map(|subnet| subnet.servers().len())
            .sum()
    }

    /// Refuse deleting the VPC while servers are attached.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when servers are attached.
    pub fn ensure_deletable(&self) -> Result<(), DomainError> {
        if self.attached_server_count() > 0 {
            return Err(DomainError::conflict("the vpc has attached servers"));
        }

        Ok(())
    }

    /// Check whether a user may create another VPC with this name.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the user already has a VPC with
    /// the same name in the same server group.
    pub fn ensure_unique_name(&self, other: &Self) -> Result<(), DomainError> {
        if self.owner == other.owner
            && self.server_group == other.server_group
            && self.name.eq_ignore_ascii_case(&other.name)
        {
            return Err(DomainError::conflict(
                "a vpc with that name already exists in this group",
            ));
        }

        Ok(())
    }

    /// Detach a server from every subnet, releasing its addresses.
    pub fn detach_server(&mut self, server: ServerId) -> bool {
        let mut detached = false;
        for subnet in &mut self.subnets {
            if subnet.detach(server).is_some() {
                detached = true;
            }
        }
        detached
    }

    /// Record a peering the VPC participates in.
    pub fn add_peering(&mut self, peering: PeeringId) {
        self.peering_ids.insert(peering);
    }

    /// Remove a peering reference.
    pub fn remove_peering(&mut self, peering: PeeringId) -> bool {
        self.peering_ids.remove(&peering)
    }

    /// The peerings the VPC participates in.
    #[must_use]
    pub fn peerings(&self) -> &BTreeSet<PeeringId> {
        &self.peering_ids
    }

    /// Assign a security group to the VPC.
    pub fn add_security_group(&mut self, group: SecurityGroupId) {
        self.security_group_ids.insert(group);
    }

    /// Remove a security group assignment.
    pub fn remove_security_group(&mut self, group: SecurityGroupId) -> bool {
        self.security_group_ids.remove(&group)
    }

    /// The security groups assigned to the VPC.
    #[must_use]
    pub fn security_groups(&self) -> &BTreeSet<SecurityGroupId> {
        &self.security_group_ids
    }

    /// The NAT gateway on the VPC, when enabled.
    #[must_use]
    pub fn nat_gateway(&self) -> Option<NatGatewayId> {
        self.nat_gateway
    }

    /// Enable a NAT gateway.
    pub fn enable_nat(&mut self, gateway: NatGatewayId) {
        self.nat_gateway = Some(gateway);
    }

    /// Disable the NAT gateway.
    pub fn disable_nat(&mut self) -> Option<NatGatewayId> {
        self.nat_gateway.take()
    }
}

/// One ingress or egress rule in a security group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityRule {
    direction: RuleDirection,
    protocol: String,
    cidr: String,
    port_min: u16,
    port_max: u16,
    allow: bool,
}

/// Whether a rule applies to traffic entering or leaving the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleDirection {
    /// Traffic entering the server.
    Ingress,
    /// Traffic leaving the server.
    Egress,
}

impl SecurityRule {
    /// Build a rule, validating the port range and protocol.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the protocol is blank or the
    /// port range is inverted.
    pub fn new(
        direction: RuleDirection,
        protocol: String,
        cidr: String,
        port_min: u16,
        port_max: u16,
        allow: bool,
    ) -> Result<Self, DomainError> {
        if protocol.trim().is_empty() {
            return Err(DomainError::validation("protocol", "blank"));
        }
        if port_max < port_min {
            return Err(DomainError::validation("port_range", "inverted range"));
        }

        Ok(Self {
            direction,
            protocol,
            cidr,
            port_min,
            port_max,
            allow,
        })
    }

    /// The direction the rule applies to.
    #[must_use]
    pub fn direction(&self) -> RuleDirection {
        self.direction
    }

    /// The protocol.
    #[must_use]
    pub fn protocol(&self) -> &str {
        &self.protocol
    }

    /// The CIDR the rule matches.
    #[must_use]
    pub fn cidr(&self) -> &str {
        &self.cidr
    }

    /// The lowest matching port.
    #[must_use]
    pub fn port_min(&self) -> u16 {
        self.port_min
    }

    /// The highest matching port.
    #[must_use]
    pub fn port_max(&self) -> u16 {
        self.port_max
    }

    /// Whether the rule allows or denies matching traffic.
    #[must_use]
    pub fn is_allow(&self) -> bool {
        self.allow
    }
}

/// A reusable set of ingress and egress rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityGroup {
    id: SecurityGroupId,
    name: String,
    owner: Option<UserId>,
    rules: Vec<SecurityRule>,
    servers: BTreeSet<ServerId>,
}

impl SecurityGroup {
    /// Create an empty security group.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn new(
        id: SecurityGroupId,
        name: String,
        owner: Option<UserId>,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }

        Ok(Self {
            id,
            name,
            owner,
            rules: Vec::new(),
            servers: BTreeSet::new(),
        })
    }

    /// The group identifier.
    #[must_use]
    pub fn id(&self) -> SecurityGroupId {
        self.id
    }

    /// The group name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The owner, or `None` for an administrator group.
    #[must_use]
    pub fn owner(&self) -> Option<UserId> {
        self.owner
    }

    /// The rules in the group.
    #[must_use]
    pub fn rules(&self) -> &[SecurityRule] {
        &self.rules
    }

    /// Add a rule.
    pub fn add_rule(&mut self, rule: SecurityRule) {
        self.rules.push(rule);
    }

    /// Assign the group to a server.
    pub fn assign_to(&mut self, server: ServerId) {
        self.servers.insert(server);
    }

    /// Unassign the group from a server.
    pub fn unassign_from(&mut self, server: ServerId) -> bool {
        self.servers.remove(&server)
    }

    /// The servers the group is assigned to.
    #[must_use]
    pub fn servers(&self) -> &BTreeSet<ServerId> {
        &self.servers
    }

    /// Refuse deleting a group assigned to a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when assigned.
    pub fn ensure_deletable(&self) -> Result<(), DomainError> {
        if !self.servers.is_empty() {
            return Err(DomainError::conflict(
                "the security group is assigned to a server",
            ));
        }

        Ok(())
    }
}

/// A NAT gateway on a VPC subnet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NatGateway {
    id: NatGatewayId,
    subnet_id: VpcSubnetId,
    active: bool,
    bytes_in: u64,
    bytes_out: u64,
}

impl NatGateway {
    /// Create an inactive gateway.
    #[must_use]
    pub fn new(id: NatGatewayId, subnet_id: VpcSubnetId) -> Self {
        Self {
            id,
            subnet_id,
            active: false,
            bytes_in: 0,
            bytes_out: 0,
        }
    }

    /// The gateway identifier.
    #[must_use]
    pub fn id(&self) -> NatGatewayId {
        self.id
    }

    /// The subnet the gateway serves.
    #[must_use]
    pub fn subnet_id(&self) -> VpcSubnetId {
        self.subnet_id
    }

    /// Whether the gateway is active.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Traffic counters: bytes in and bytes out.
    #[must_use]
    pub fn traffic(&self) -> (u64, u64) {
        (self.bytes_in, self.bytes_out)
    }

    /// Enable the gateway.
    pub fn enable(&mut self) {
        self.active = true;
    }

    /// Disable the gateway.
    pub fn disable(&mut self) {
        self.active = false;
    }

    /// Add traffic counters.
    pub fn record_traffic(&mut self, bytes_in: u64, bytes_out: u64) {
        self.bytes_in = self.bytes_in.saturating_add(bytes_in);
        self.bytes_out = self.bytes_out.saturating_add(bytes_out);
    }
}

/// The lifecycle of a VPC peering request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeeringState {
    /// Requested, awaiting the target side.
    Pending,
    /// Accepted and tunnels established.
    Active,
    /// Rejected by the target side.
    Rejected,
    /// Tunnels torn down.
    Inactive,
}

/// A peering request between two VPCs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Peering {
    id: PeeringId,
    requester: VpcId,
    target: VpcId,
    state: PeeringState,
    tunnels: BTreeSet<String>,
}

impl Peering {
    /// Request peering between two distinct VPCs.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a VPC peers with itself.
    pub fn request(id: PeeringId, requester: VpcId, target: VpcId) -> Result<Self, DomainError> {
        if requester == target {
            return Err(DomainError::validation(
                "target",
                "a vpc cannot peer with itself",
            ));
        }

        Ok(Self {
            id,
            requester,
            target,
            state: PeeringState::Pending,
            tunnels: BTreeSet::new(),
        })
    }

    /// The peering identifier.
    #[must_use]
    pub fn id(&self) -> PeeringId {
        self.id
    }

    /// The requesting VPC.
    #[must_use]
    pub fn requester(&self) -> VpcId {
        self.requester
    }

    /// The target VPC.
    #[must_use]
    pub fn target(&self) -> VpcId {
        self.target
    }

    /// The current state.
    #[must_use]
    pub fn state(&self) -> PeeringState {
        self.state
    }

    /// The established tunnels.
    #[must_use]
    pub fn tunnels(&self) -> &BTreeSet<String> {
        &self.tunnels
    }

    /// Accept the request and establish tunnels.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the request is not pending.
    pub fn accept(&mut self) -> Result<(), DomainError> {
        if self.state != PeeringState::Pending {
            return Err(DomainError::conflict("the peering request is not pending"));
        }
        self.state = PeeringState::Active;
        self.tunnels
            .insert(format!("{}<->{}", self.requester, self.target));
        Ok(())
    }

    /// Reject the request.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the request is not pending.
    pub fn reject(&mut self) -> Result<(), DomainError> {
        if self.state != PeeringState::Pending {
            return Err(DomainError::conflict("the peering request is not pending"));
        }
        self.state = PeeringState::Rejected;
        Ok(())
    }

    /// Deactivate an active peering, tearing down its tunnels.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the peering is not active.
    pub fn deactivate(&mut self) -> Result<(), DomainError> {
        if self.state != PeeringState::Active {
            return Err(DomainError::conflict("the peering is not active"));
        }
        self.state = PeeringState::Inactive;
        self.tunnels.clear();
        Ok(())
    }

    /// Refuse deleting peering with cross-attached servers.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when servers cross-attach.
    pub fn ensure_deletable(&self, cross_attached_servers: usize) -> Result<(), DomainError> {
        if cross_attached_servers > 0 {
            return Err(DomainError::conflict(
                "servers are cross-attached through this peering",
            ));
        }

        Ok(())
    }
}

/// A VPC network monitor snapshot: subnets, attachments, and tunnels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VpcTopology {
    /// The VPC.
    pub vpc_id: VpcId,
    /// The subnet ids.
    pub subnets: Vec<VpcSubnetId>,
    /// The servers attached per subnet.
    pub attached_servers: Vec<(VpcSubnetId, ServerId)>,
    /// The active peering tunnels.
    pub tunnels: Vec<String>,
}

/// A NAT gateway or security group attached to a VPC subnet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VpcNetworkSettings {
    /// The pool the VPC draws addresses from, when any.
    pub pool_id: Option<IpPoolId>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cidr(text: &str) -> Ipv4Cidr {
        Ipv4Cidr::parse(text).expect("valid cidr")
    }

    #[test]
    fn vpc_rejects_duplicate_names_per_user_and_group() {
        let user = UserId::new();
        let group = ServerGroupId::new();
        let first = Vpc::new(VpcId::new(), "prod".to_owned(), user, group).expect("valid");
        let second = Vpc::new(VpcId::new(), "prod".to_owned(), user, group).expect("valid");
        let other_user =
            Vpc::new(VpcId::new(), "prod".to_owned(), UserId::new(), group).expect("valid");
        let other_group =
            Vpc::new(VpcId::new(), "prod".to_owned(), user, ServerGroupId::new()).expect("valid");

        let error = first.ensure_unique_name(&second).expect_err("duplicate");
        assert!(matches!(error, DomainError::Conflict(_)));
        first
            .ensure_unique_name(&other_user)
            .expect("different user");
        first
            .ensure_unique_name(&other_group)
            .expect("different group");
    }

    #[test]
    fn vpc_rejects_overlapping_subnets() {
        let mut vpc = Vpc::new(
            VpcId::new(),
            "prod".to_owned(),
            UserId::new(),
            ServerGroupId::new(),
        )
        .expect("valid");
        vpc.add_subnet(
            VpcSubnet::new(
                VpcSubnetId::new(),
                cidr("10.10.0.0/16"),
                Ipv4Addr::new(10, 10, 0, 1),
            )
            .expect("valid"),
        )
        .expect("first subnet");

        let overlap = VpcSubnet::new(
            VpcSubnetId::new(),
            cidr("10.10.5.0/24"),
            Ipv4Addr::new(10, 10, 5, 1),
        )
        .expect("valid");
        let error = vpc.add_subnet(overlap).expect_err("overlap");
        assert!(matches!(error, DomainError::Validation { field, .. } if field == "cidr"));

        let disjoint = VpcSubnet::new(
            VpcSubnetId::new(),
            cidr("10.11.0.0/24"),
            Ipv4Addr::new(10, 11, 0, 1),
        )
        .expect("valid");
        vpc.add_subnet(disjoint).expect("disjoint subnet");
    }

    #[test]
    fn subnet_attach_allocates_and_detach_releases() {
        let mut subnet = VpcSubnet::new(
            VpcSubnetId::new(),
            cidr("10.10.0.0/29"),
            Ipv4Addr::new(10, 10, 0, 1),
        )
        .expect("valid");
        let server = ServerId::new();

        let address = subnet.attach(server).expect("attach");
        assert_eq!(address, Ipv4Addr::new(10, 10, 0, 2));
        assert!(subnet.servers().contains(&server));

        let error = subnet.ensure_deletable().expect_err("attached");
        assert!(matches!(error, DomainError::Conflict(_)));

        assert_eq!(subnet.detach(server), Some(address));
        assert!(subnet.servers().is_empty());
        subnet.ensure_deletable().expect("detached");
    }

    #[test]
    fn vpc_with_attached_servers_cannot_be_deleted() {
        let mut vpc = Vpc::new(
            VpcId::new(),
            "prod".to_owned(),
            UserId::new(),
            ServerGroupId::new(),
        )
        .expect("valid");
        let mut subnet = VpcSubnet::new(
            VpcSubnetId::new(),
            cidr("10.10.0.0/24"),
            Ipv4Addr::new(10, 10, 0, 1),
        )
        .expect("valid");
        subnet.attach(ServerId::new()).expect("attach");
        vpc.add_subnet(subnet).expect("add");

        let error = vpc.ensure_deletable().expect_err("has servers");
        assert!(matches!(error, DomainError::Conflict(_)));
    }

    #[test]
    fn security_group_rules_and_assignment_guard() {
        let mut group =
            SecurityGroup::new(SecurityGroupId::new(), "web".to_owned(), None).expect("valid");
        let rule = SecurityRule::new(
            RuleDirection::Ingress,
            "tcp".to_owned(),
            "0.0.0.0/0".to_owned(),
            80,
            443,
            true,
        )
        .expect("valid rule");
        group.add_rule(rule);
        assert_eq!(group.rules().len(), 1);

        let server = ServerId::new();
        group.assign_to(server);
        let error = group.ensure_deletable().expect_err("assigned");
        assert!(matches!(error, DomainError::Conflict(_)));
        assert!(group.unassign_from(server));
        group.ensure_deletable().expect("unassigned");
    }

    #[test]
    fn security_rule_rejects_inverted_ports() {
        let error = SecurityRule::new(
            RuleDirection::Egress,
            "tcp".to_owned(),
            "0.0.0.0/0".to_owned(),
            443,
            80,
            true,
        )
        .expect_err("inverted range");
        assert!(matches!(error, DomainError::Validation { field, .. } if field == "port_range"));
    }

    #[test]
    fn nat_gateway_toggles_and_counts_traffic() {
        let mut gateway = NatGateway::new(NatGatewayId::new(), VpcSubnetId::new());
        assert!(!gateway.is_active());
        gateway.enable();
        assert!(gateway.is_active());
        gateway.record_traffic(100, 200);
        assert_eq!(gateway.traffic(), (100, 200));
        gateway.disable();
        assert!(!gateway.is_active());
    }

    #[test]
    fn peering_accept_reject_and_deactivate() {
        let requester = VpcId::new();
        let target = VpcId::new();
        let mut peering = Peering::request(PeeringId::new(), requester, target).expect("valid");
        assert_eq!(peering.state(), PeeringState::Pending);

        peering.accept().expect("accept");
        assert_eq!(peering.state(), PeeringState::Active);
        assert_eq!(peering.tunnels().len(), 1);

        peering.deactivate().expect("deactivate");
        assert_eq!(peering.state(), PeeringState::Inactive);
        assert!(peering.tunnels().is_empty());

        let mut rejected = Peering::request(PeeringId::new(), requester, target).expect("valid");
        rejected.reject().expect("reject");
        assert_eq!(rejected.state(), PeeringState::Rejected);
        assert!(rejected.tunnels().is_empty());
    }

    #[test]
    fn peering_with_cross_attached_servers_cannot_be_deleted() {
        let peering =
            Peering::request(PeeringId::new(), VpcId::new(), VpcId::new()).expect("valid");
        let error = peering.ensure_deletable(1).expect_err("cross-attached");
        assert!(matches!(error, DomainError::Conflict(_)));
        peering.ensure_deletable(0).expect("idle");
    }

    #[test]
    fn vpc_cannot_peer_with_itself() {
        let id = VpcId::new();
        assert!(Peering::request(PeeringId::new(), id, id).is_err());
    }
}
