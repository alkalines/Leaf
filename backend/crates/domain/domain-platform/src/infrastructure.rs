//! Node groups, server groups, HA, imports, baremetal, load balancers, and
//! passthrough devices.

use std::collections::BTreeSet;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use serde::{Deserialize, Serialize};

use crate::ids::{
    BaremetalId, DatacenterId, FloorId, ImportSourceId, LoadBalancerId, NodeGroupId,
    PassthroughDeviceId, RackId, RackPositionId, ServerGroupId,
};

/// A group (region) of nodes used for placement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeGroup {
    id: NodeGroupId,
    name: String,
    nodes: BTreeSet<NodeId>,
}

impl NodeGroup {
    /// Create an empty node group.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn new(id: NodeGroupId, name: String) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }

        Ok(Self {
            id,
            name,
            nodes: BTreeSet::new(),
        })
    }

    /// The group identifier.
    #[must_use]
    pub fn id(&self) -> NodeGroupId {
        self.id
    }

    /// The group name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The member nodes.
    #[must_use]
    pub fn nodes(&self) -> &BTreeSet<NodeId> {
        &self.nodes
    }

    /// Add a node to the group.
    pub fn add_node(&mut self, node: NodeId) {
        self.nodes.insert(node);
    }

    /// Remove a node from the group.
    pub fn remove_node(&mut self, node: NodeId) -> bool {
        self.nodes.remove(&node)
    }

    /// Whether a server may be placed on `node`.
    #[must_use]
    pub fn allows_placement(&self, node: NodeId) -> bool {
        self.nodes.contains(&node)
    }
}

/// A group of servers used for placement and VPC scoping.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerGroup {
    id: ServerGroupId,
    name: String,
    node_groups: BTreeSet<NodeGroupId>,
    members: BTreeSet<ServerId>,
}

impl ServerGroup {
    /// Create an empty server group.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn new(id: ServerGroupId, name: String) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }

        Ok(Self {
            id,
            name,
            node_groups: BTreeSet::new(),
            members: BTreeSet::new(),
        })
    }

    /// The group identifier.
    #[must_use]
    pub fn id(&self) -> ServerGroupId {
        self.id
    }

    /// The group name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The node groups the server group may place on.
    #[must_use]
    pub fn node_groups(&self) -> &BTreeSet<NodeGroupId> {
        &self.node_groups
    }

    /// Add a node group the servers may be placed on.
    pub fn add_node_group(&mut self, group: NodeGroupId) {
        self.node_groups.insert(group);
    }

    /// The member servers.
    #[must_use]
    pub fn members(&self) -> &BTreeSet<ServerId> {
        &self.members
    }

    /// Add a member server.
    pub fn add_member(&mut self, server: ServerId) {
        self.members.insert(server);
    }

    /// Remove a member server.
    pub fn remove_member(&mut self, server: ServerId) -> bool {
        self.members.remove(&server)
    }
}

/// High-availability state of a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HighAvailability {
    server_id: ServerId,
    enabled: bool,
    original_node: NodeId,
    failover_node: Option<NodeId>,
    failovers: Vec<FailoverEvent>,
}

/// One failover record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailoverEvent {
    /// The node that failed.
    pub from: NodeId,
    /// The node the server moved to.
    pub to: NodeId,
    /// When the failover happened.
    pub at: jiff::Timestamp,
}

impl HighAvailability {
    /// Create an HA record for a server on its node.
    #[must_use]
    pub fn new(server_id: ServerId, node_id: NodeId) -> Self {
        Self {
            server_id,
            enabled: false,
            original_node: node_id,
            failover_node: None,
            failovers: Vec::new(),
        }
    }

    /// The server.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.server_id
    }

    /// Whether HA is enabled.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// The node the server originally ran on.
    #[must_use]
    pub fn original_node(&self) -> NodeId {
        self.original_node
    }

    /// The node the server failed over to, when any.
    #[must_use]
    pub fn failover_node(&self) -> Option<NodeId> {
        self.failover_node
    }

    /// The recorded failovers.
    #[must_use]
    pub fn failovers(&self) -> &[FailoverEvent] {
        &self.failovers
    }

    /// Enable HA, which requires shared storage on the node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the node lacks shared storage.
    pub fn enable(&mut self, node_has_shared_storage: bool) -> Result<(), DomainError> {
        if !node_has_shared_storage {
            return Err(DomainError::validation(
                "shared_storage",
                "high availability requires shared storage on the node",
            ));
        }

        self.enabled = true;
        Ok(())
    }

    /// Disable HA.
    pub fn disable(&mut self) {
        self.enabled = false;
    }

    /// Fail over to another node when the current node goes offline.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when HA is disabled or no failover
    /// node is available.
    pub fn failover(&mut self, to: NodeId, at: jiff::Timestamp) -> Result<(), DomainError> {
        if !self.enabled {
            return Err(DomainError::conflict("high availability is not enabled"));
        }
        if to == self.current_node() {
            return Err(DomainError::conflict(
                "the failover node is the current node",
            ));
        }

        let from = self.current_node();
        self.failover_node = Some(to);
        self.failovers.push(FailoverEvent { from, to, at });
        Ok(())
    }

    /// Restore the original placement when the failed node returns.
    pub fn restore_original(&mut self) {
        self.failover_node = None;
    }

    /// The node the server currently runs on.
    #[must_use]
    pub fn current_node(&self) -> NodeId {
        self.failover_node.unwrap_or(self.original_node)
    }
}

/// The platforms Leaf can import instances from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportPlatform {
    /// `SolusVM`.
    SolusVm,
    /// Proxmox VE.
    Proxmox,
    /// `OpenVZ` 6 or 7.
    OpenVz,
    /// Xen.
    Xen,
    /// `XenServer` or `XCP-ng`.
    XenServer,
    /// KVM.
    Kvm,
    /// `VMware`.
    VMware,
}

impl ImportPlatform {
    /// Every platform, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 7] {
        [
            Self::SolusVm,
            Self::Proxmox,
            Self::OpenVz,
            Self::Xen,
            Self::XenServer,
            Self::Kvm,
            Self::VMware,
        ]
    }

    /// The wire form of the platform.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SolusVm => "solusvm",
            Self::Proxmox => "proxmox",
            Self::OpenVz => "openvz",
            Self::Xen => "xen",
            Self::XenServer => "xenserver",
            Self::Kvm => "kvm",
            Self::VMware => "vmware",
        }
    }
}

/// One instance discovered on an import source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredInstance {
    /// The source platform's identifier.
    pub external_id: String,
    /// The instance name.
    pub name: String,
    /// CPU cores.
    pub cores: u32,
    /// Memory in megabytes.
    pub memory_mb: u64,
    /// Disk in gigabytes.
    pub disk_gb: u64,
    /// The source node placement.
    pub node: String,
}

/// A registered import source with encrypted connection parameters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportSource {
    id: ImportSourceId,
    platform: ImportPlatform,
    address: String,
    credentials_ciphertext: Option<String>,
    discovered: Vec<DiscoveredInstance>,
}

impl ImportSource {
    /// Register an import source.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the address is blank.
    pub fn new(
        id: ImportSourceId,
        platform: ImportPlatform,
        address: String,
    ) -> Result<Self, DomainError> {
        if address.trim().is_empty() {
            return Err(DomainError::validation("address", "blank"));
        }

        Ok(Self {
            id,
            platform,
            address,
            credentials_ciphertext: None,
            discovered: Vec::new(),
        })
    }

    /// The source identifier.
    #[must_use]
    pub fn id(&self) -> ImportSourceId {
        self.id
    }

    /// The platform.
    #[must_use]
    pub fn platform(&self) -> ImportPlatform {
        self.platform
    }

    /// The source address.
    #[must_use]
    pub fn address(&self) -> &str {
        &self.address
    }

    /// Whether credentials are stored, without exposing them.
    #[must_use]
    pub fn has_credentials(&self) -> bool {
        self.credentials_ciphertext.is_some()
    }

    /// Store encrypted credentials.
    pub fn set_credentials(&mut self, ciphertext: Option<String>) {
        self.credentials_ciphertext = ciphertext;
    }

    /// The discovered instances.
    #[must_use]
    pub fn discovered(&self) -> &[DiscoveredInstance] {
        &self.discovered
    }

    /// Replace the discovered inventory.
    pub fn set_discovered(&mut self, instances: Vec<DiscoveredInstance>) {
        self.discovered = instances;
    }

    /// The source platform and original identifier recorded on an imported
    /// server.
    #[must_use]
    pub fn provenance(&self, instance: &DiscoveredInstance) -> ImportProvenance {
        ImportProvenance {
            platform: self.platform.as_str().to_owned(),
            original_id: instance.external_id.clone(),
        }
    }
}

/// The source platform and original identifier recorded on an imported server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportProvenance {
    /// The platform name.
    pub platform: String,
    /// The original identifier.
    pub original_id: String,
}

/// A position in the datacenter hierarchy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RackPosition {
    id: RackPositionId,
    rack: RackId,
    unit: u16,
    occupant: Option<BaremetalId>,
}

impl RackPosition {
    /// Create a free rack position.
    #[must_use]
    pub fn new(id: RackPositionId, rack: RackId, unit: u16) -> Self {
        Self {
            id,
            rack,
            unit,
            occupant: None,
        }
    }

    /// The position identifier.
    #[must_use]
    pub fn id(&self) -> RackPositionId {
        self.id
    }

    /// The rack.
    #[must_use]
    pub fn rack(&self) -> RackId {
        self.rack
    }

    /// The rack unit.
    #[must_use]
    pub fn unit(&self) -> u16 {
        self.unit
    }

    /// The server occupying the position, if any.
    #[must_use]
    pub fn occupant(&self) -> Option<BaremetalId> {
        self.occupant
    }

    /// Place a server in the position.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when another server occupies it.
    pub fn occupy(&mut self, server: BaremetalId) -> Result<(), DomainError> {
        if let Some(current) = self.occupant {
            if current == server {
                return Ok(());
            }
            return Err(DomainError::conflict("the rack position is occupied"));
        }
        self.occupant = Some(server);
        Ok(())
    }

    /// Free the position.
    pub fn vacate(&mut self) -> Option<BaremetalId> {
        self.occupant.take()
    }
}

/// The datacenter hierarchy: datacenters, floors, and racks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Datacenter {
    id: DatacenterId,
    name: String,
    floors: Vec<Floor>,
}

/// One floor in a datacenter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Floor {
    /// The floor identifier.
    pub id: FloorId,
    /// The floor name.
    pub name: String,
    /// The racks on the floor.
    pub racks: Vec<Rack>,
}

/// One rack on a floor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rack {
    /// The rack identifier.
    pub id: RackId,
    /// The rack name.
    pub name: String,
    /// The positions in the rack.
    pub positions: Vec<RackPosition>,
}

impl Datacenter {
    /// Create a datacenter.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn new(id: DatacenterId, name: String) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }

        Ok(Self {
            id,
            name,
            floors: Vec::new(),
        })
    }

    /// The datacenter identifier.
    #[must_use]
    pub fn id(&self) -> DatacenterId {
        self.id
    }

    /// The datacenter name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The floors.
    #[must_use]
    pub fn floors(&self) -> &[Floor] {
        &self.floors
    }

    /// Add a floor.
    pub fn add_floor(&mut self, floor: Floor) {
        self.floors.push(floor);
    }
}

/// The kind of management controller a baremetal server has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ManagementController {
    /// IPMI.
    Ipmi,
    /// Redfish.
    Redfish,
    /// Vendor-specific controller.
    Vendor,
}

/// A physical server managed through its controller.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaremetalServer {
    id: BaremetalId,
    name: String,
    position: Option<RackPositionId>,
    hardware: String,
    controller: ManagementController,
    management_address: String,
    owner: Option<UserId>,
    powered_on: bool,
    health: String,
    booted_iso: Option<String>,
}

impl BaremetalServer {
    /// Register a baremetal server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name or management address
    /// is blank.
    pub fn new(
        id: BaremetalId,
        name: String,
        hardware: String,
        controller: ManagementController,
        management_address: String,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        if management_address.trim().is_empty() {
            return Err(DomainError::validation("management_address", "blank"));
        }

        Ok(Self {
            id,
            name,
            position: None,
            hardware,
            controller,
            management_address,
            owner: None,
            powered_on: false,
            health: "unknown".to_owned(),
            booted_iso: None,
        })
    }

    /// The server identifier.
    #[must_use]
    pub fn id(&self) -> BaremetalId {
        self.id
    }

    /// The server name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The rack position, when placed.
    #[must_use]
    pub fn position(&self) -> Option<RackPositionId> {
        self.position
    }

    /// The hardware profile.
    #[must_use]
    pub fn hardware(&self) -> &str {
        &self.hardware
    }

    /// The management controller kind.
    #[must_use]
    pub fn controller(&self) -> ManagementController {
        self.controller
    }

    /// The management controller address.
    #[must_use]
    pub fn management_address(&self) -> &str {
        &self.management_address
    }

    /// The assigned owner, if any.
    #[must_use]
    pub fn owner(&self) -> Option<UserId> {
        self.owner
    }

    /// Whether the server is powered on.
    #[must_use]
    pub fn is_powered_on(&self) -> bool {
        self.powered_on
    }

    /// The reported health.
    #[must_use]
    pub fn health(&self) -> &str {
        &self.health
    }

    /// The ISO queued for next boot.
    #[must_use]
    pub fn booted_iso(&self) -> Option<&str> {
        self.booted_iso.as_deref()
    }

    /// Place the server in a rack position.
    pub fn place(&mut self, position: RackPositionId) {
        self.position = Some(position);
    }

    /// Clear the placement.
    pub fn clear_position(&mut self) {
        self.position = None;
    }

    /// Assign the server to a user.
    pub fn assign(&mut self, owner: UserId) {
        self.owner = Some(owner);
    }

    /// Release the assignment.
    pub fn unassign(&mut self) {
        self.owner = None;
    }

    /// Power the server on through its controller.
    pub fn power_on(&mut self) {
        self.powered_on = true;
        self.booted_iso = None;
    }

    /// Power the server off.
    pub fn power_off(&mut self) {
        self.powered_on = false;
    }

    /// Reset the server.
    pub fn reset(&mut self) {
        self.powered_on = true;
    }

    /// Report the controller's health status.
    pub fn report_health(&mut self, health: String) {
        self.health = health;
    }

    /// Queue an ISO for the next boot.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the ISO name is blank.
    pub fn attach_iso(&mut self, iso: String) -> Result<(), DomainError> {
        if iso.trim().is_empty() {
            return Err(DomainError::validation("iso", "blank"));
        }
        self.booted_iso = Some(iso);
        Ok(())
    }

    /// Cancel the service: release assignment, free the position, and record
    /// the cancellation.
    pub fn cancel_service(&mut self) {
        self.owner = None;
        self.position = None;
        self.powered_on = false;
    }
}

/// The proxy mode of a load balancer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoadBalancerMode {
    /// TCP layer 4.
    Tcp,
    /// HTTP/HTTPS layer 7.
    Http,
}

/// The balancing algorithm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoadBalancerAlgorithm {
    /// Round robin.
    RoundRobin,
    /// Least connections.
    LeastConnections,
    /// Source IP hash.
    Source,
}

/// A member server of a load balancer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadBalancerMember {
    server_id: ServerId,
    port: u16,
    weight: u16,
    healthy: bool,
}

impl LoadBalancerMember {
    /// Add a member server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the port or weight is zero.
    pub fn new(server_id: ServerId, port: u16, weight: u16) -> Result<Self, DomainError> {
        if port == 0 {
            return Err(DomainError::validation("port", "must be positive"));
        }
        if weight == 0 {
            return Err(DomainError::validation("weight", "must be positive"));
        }

        Ok(Self {
            server_id,
            port,
            weight,
            healthy: true,
        })
    }

    /// The member server.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.server_id
    }

    /// The target port.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The weight.
    #[must_use]
    pub fn weight(&self) -> u16 {
        self.weight
    }

    /// Whether the member passes its health check.
    #[must_use]
    pub fn is_healthy(&self) -> bool {
        self.healthy
    }

    /// Record a health-check result.
    pub fn set_healthy(&mut self, healthy: bool) {
        self.healthy = healthy;
    }
}

/// A certificate attached to an HTTPS load balancer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadBalancerCertificate {
    name: String,
    certificate: String,
    private_key_ciphertext: String,
    chain: String,
}

impl LoadBalancerCertificate {
    /// Attach a certificate; the private key is stored encrypted.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name or certificate is
    /// blank.
    pub fn new(
        name: String,
        certificate: String,
        private_key_ciphertext: String,
        chain: String,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        if certificate.trim().is_empty() {
            return Err(DomainError::validation("certificate", "blank"));
        }

        Ok(Self {
            name,
            certificate,
            private_key_ciphertext,
            chain,
        })
    }

    /// The certificate name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The public certificate.
    #[must_use]
    pub fn certificate(&self) -> &str {
        &self.certificate
    }

    /// The encrypted private key, never returned by reads.
    #[must_use]
    pub fn private_key_ciphertext(&self) -> &str {
        &self.private_key_ciphertext
    }

    /// The chain.
    #[must_use]
    pub fn chain(&self) -> &str {
        &self.chain
    }
}

/// Live traffic statistics for a load balancer.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LoadBalancerStats {
    /// Requests per second.
    pub requests_per_second: u64,
    /// Active connections.
    pub active_connections: u64,
}

/// A load balancer running as a dedicated instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadBalancer {
    id: LoadBalancerId,
    name: String,
    address: String,
    port: u16,
    mode: LoadBalancerMode,
    algorithm: LoadBalancerAlgorithm,
    health_check_path: String,
    members: Vec<LoadBalancerMember>,
    certificates: Vec<LoadBalancerCertificate>,
    stats: LoadBalancerStats,
}

impl LoadBalancer {
    /// Create a load balancer.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name or address is blank or
    /// the port is zero.
    pub fn new(
        id: LoadBalancerId,
        name: String,
        address: String,
        port: u16,
        mode: LoadBalancerMode,
        algorithm: LoadBalancerAlgorithm,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        if address.trim().is_empty() {
            return Err(DomainError::validation("address", "blank"));
        }
        if port == 0 {
            return Err(DomainError::validation("port", "must be positive"));
        }

        Ok(Self {
            id,
            name,
            address,
            port,
            mode,
            algorithm,
            health_check_path: "/".to_owned(),
            members: Vec::new(),
            certificates: Vec::new(),
            stats: LoadBalancerStats::default(),
        })
    }

    /// The load balancer identifier.
    #[must_use]
    pub fn id(&self) -> LoadBalancerId {
        self.id
    }

    /// The name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The listen address.
    #[must_use]
    pub fn address(&self) -> &str {
        &self.address
    }

    /// The listen port.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The proxy mode.
    #[must_use]
    pub fn mode(&self) -> LoadBalancerMode {
        self.mode
    }

    /// The balancing algorithm.
    #[must_use]
    pub fn algorithm(&self) -> LoadBalancerAlgorithm {
        self.algorithm
    }

    /// The health-check path.
    #[must_use]
    pub fn health_check_path(&self) -> &str {
        &self.health_check_path
    }

    /// The member servers.
    #[must_use]
    pub fn members(&self) -> &[LoadBalancerMember] {
        &self.members
    }

    /// The attached certificates.
    #[must_use]
    pub fn certificates(&self) -> &[LoadBalancerCertificate] {
        &self.certificates
    }

    /// The last reported statistics.
    #[must_use]
    pub fn stats(&self) -> &LoadBalancerStats {
        &self.stats
    }

    /// Set the health-check path.
    pub fn set_health_check_path(&mut self, path: String) {
        self.health_check_path = path;
    }

    /// Add a member, refusing a server that is itself a load balancer.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the member is a load balancer.
    pub fn add_member(
        &mut self,
        member: LoadBalancerMember,
        is_load_balancer: bool,
    ) -> Result<(), DomainError> {
        if is_load_balancer {
            return Err(DomainError::validation(
                "server_id",
                "a load balancer cannot be a member of another load balancer",
            ));
        }
        self.members.push(member);
        Ok(())
    }

    /// Remove a member, reporting whether it was present.
    pub fn remove_member(&mut self, server_id: ServerId) -> bool {
        let before = self.members.len();
        self.members
            .retain(|member| member.server_id() != server_id);
        self.members.len() != before
    }

    /// Attach an SSL certificate; requires HTTP mode.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the balancer is not HTTP mode.
    pub fn attach_certificate(
        &mut self,
        certificate: LoadBalancerCertificate,
    ) -> Result<(), DomainError> {
        if self.mode != LoadBalancerMode::Http {
            return Err(DomainError::conflict(
                "certificates apply only to http load balancers",
            ));
        }
        self.certificates.push(certificate);
        Ok(())
    }

    /// Record a member's health-check result.
    pub fn record_member_health(&mut self, server_id: ServerId, healthy: bool) {
        for member in &mut self.members {
            if member.server_id() == server_id {
                member.set_healthy(healthy);
            }
        }
    }

    /// The members that receive traffic.
    #[must_use]
    pub fn healthy_members(&self) -> Vec<&LoadBalancerMember> {
        self.members
            .iter()
            .filter(|member| member.is_healthy())
            .collect()
    }

    /// Record live statistics.
    pub fn report_stats(&mut self, stats: LoadBalancerStats) {
        self.stats = stats;
    }
}

/// The kind of host device passed through to a VM.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    /// A GPU.
    Gpu,
    /// A USB device.
    Usb,
    /// Another device.
    Other,
}

/// A passthrough-capable device reported by a node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassthroughDevice {
    id: PassthroughDeviceId,
    node_id: NodeId,
    vendor_id: String,
    product_id: String,
    kind: DeviceKind,
    vga_controller: bool,
    assigned_to: Option<ServerId>,
}

impl PassthroughDevice {
    /// Register a device for passthrough.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a vendor or product id is
    /// blank.
    pub fn new(
        id: PassthroughDeviceId,
        node_id: NodeId,
        vendor_id: String,
        product_id: String,
        kind: DeviceKind,
    ) -> Result<Self, DomainError> {
        if vendor_id.trim().is_empty() {
            return Err(DomainError::validation("vendor_id", "blank"));
        }
        if product_id.trim().is_empty() {
            return Err(DomainError::validation("product_id", "blank"));
        }

        Ok(Self {
            id,
            node_id,
            vendor_id,
            product_id,
            kind,
            vga_controller: false,
            assigned_to: None,
        })
    }

    /// The device identifier.
    #[must_use]
    pub fn id(&self) -> PassthroughDeviceId {
        self.id
    }

    /// The node reporting the device.
    #[must_use]
    pub fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// The vendor identifier.
    #[must_use]
    pub fn vendor_id(&self) -> &str {
        &self.vendor_id
    }

    /// The product identifier.
    #[must_use]
    pub fn product_id(&self) -> &str {
        &self.product_id
    }

    /// The device kind.
    #[must_use]
    pub fn kind(&self) -> DeviceKind {
        self.kind
    }

    /// Whether the device is exposed as a VGA controller.
    #[must_use]
    pub fn is_vga_controller(&self) -> bool {
        self.vga_controller
    }

    /// The VM the device is assigned to, if any.
    #[must_use]
    pub fn assigned_to(&self) -> Option<ServerId> {
        self.assigned_to
    }

    /// Mark a GPU as the VM's VGA controller.
    pub fn mark_vga_controller(&mut self) {
        self.vga_controller = true;
    }

    /// Attach the device to a VM.
    ///
    /// Refused when the device is already attached to another VM, or when the
    /// VM is running and the node does not support hot-plug.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] on either refusal.
    pub fn attach(
        &mut self,
        server_id: ServerId,
        server_running: bool,
        hot_plug_supported: bool,
    ) -> Result<(), DomainError> {
        if let Some(current) = self.assigned_to {
            if current == server_id {
                return Ok(());
            }
            return Err(DomainError::conflict(
                "the device is attached to another vm",
            ));
        }
        if server_running && !hot_plug_supported {
            return Err(DomainError::conflict(
                "the vm is running and the node does not support hot-plug",
            ));
        }

        self.assigned_to = Some(server_id);
        Ok(())
    }

    /// Detach the device.
    pub fn detach(&mut self) -> Option<ServerId> {
        self.assigned_to.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(second: i64) -> jiff::Timestamp {
        jiff::Timestamp::from_second(second).expect("valid instant")
    }

    #[test]
    fn node_group_limits_placement_to_members() {
        let mut group = NodeGroup::new(NodeGroupId::new(), "eu-west".to_owned()).expect("valid");
        let node = NodeId::new();
        group.add_node(node);

        assert!(group.allows_placement(node));
        assert!(!group.allows_placement(NodeId::new()));
        assert_eq!(group.nodes().len(), 1);
        assert!(group.remove_node(node));
    }

    #[test]
    fn high_availability_requires_shared_storage_and_records_failover() {
        let server = ServerId::new();
        let original = NodeId::new();
        let mut ha = HighAvailability::new(server, original);

        let error = ha.enable(false).expect_err("no shared storage");
        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "shared_storage")
        );
        assert!(!ha.is_enabled());

        ha.enable(true).expect("enable with shared storage");
        let failover = NodeId::new();
        ha.failover(failover, at(1)).expect("failover");
        assert_eq!(ha.current_node(), failover);
        assert_eq!(ha.failovers().len(), 1);
        assert_eq!(ha.failovers()[0].from, original);
        assert_eq!(ha.failovers()[0].to, failover);

        ha.restore_original();
        assert_eq!(ha.current_node(), original);
    }

    #[test]
    fn failover_without_ha_is_refused() {
        let mut ha = HighAvailability::new(ServerId::new(), NodeId::new());
        let error = ha.failover(NodeId::new(), at(1)).expect_err("HA disabled");
        assert!(matches!(error, DomainError::Conflict(_)));
    }

    #[test]
    fn import_source_records_provenance_and_hides_credentials() {
        let mut source = ImportSource::new(
            ImportSourceId::new(),
            ImportPlatform::Proxmox,
            "https://pve.example.test:8006".to_owned(),
        )
        .expect("valid source");
        source.set_credentials(Some("enc:v1:token".to_owned()));
        assert!(source.has_credentials());

        let instance = DiscoveredInstance {
            external_id: "qemu/100".to_owned(),
            name: "web-1".to_owned(),
            cores: 2,
            memory_mb: 2048,
            disk_gb: 20,
            node: "pve-1".to_owned(),
        };
        let provenance = source.provenance(&instance);
        assert_eq!(provenance.platform, "proxmox");
        assert_eq!(provenance.original_id, "qemu/100");
    }

    #[test]
    fn every_import_platform_has_a_wire_form() {
        let names: BTreeSet<&str> = ImportPlatform::all()
            .iter()
            .map(ImportPlatform::as_str)
            .collect();
        assert_eq!(names.len(), ImportPlatform::all().len());
    }

    #[test]
    fn rack_position_holds_one_server() {
        let mut position = RackPosition::new(RackPositionId::new(), RackId::new(), 12);
        let first = BaremetalId::new();
        let second = BaremetalId::new();

        position.occupy(first).expect("first server");
        position.occupy(first).expect("same server idempotent");
        let error = position.occupy(second).expect_err("occupied");
        assert!(matches!(error, DomainError::Conflict(_)));

        assert_eq!(position.vacate(), Some(first));
        position.occupy(second).expect("freed position");
    }

    #[test]
    fn baremetal_power_iso_and_cancel_service() {
        let mut server = BaremetalServer::new(
            BaremetalId::new(),
            "bm-1".to_owned(),
            "2x Xeon".to_owned(),
            ManagementController::Ipmi,
            "10.0.0.20".to_owned(),
        )
        .expect("valid");
        let owner = UserId::new();
        server.assign(owner);
        server.place(RackPositionId::new());

        server.attach_iso("debian-13.iso".to_owned()).expect("iso");
        server.power_on();
        assert!(server.is_powered_on());
        assert_eq!(server.booted_iso(), None, "iso is consumed on boot");

        server.report_health("ok".to_owned());
        assert_eq!(server.health(), "ok");

        server.cancel_service();
        assert_eq!(server.owner(), None);
        assert_eq!(server.position(), None);
        assert!(!server.is_powered_on());
    }

    #[test]
    fn load_balancer_members_refuse_another_balancer() {
        let mut lb = LoadBalancer::new(
            LoadBalancerId::new(),
            "web-lb".to_owned(),
            "0.0.0.0".to_owned(),
            443,
            LoadBalancerMode::Http,
            LoadBalancerAlgorithm::RoundRobin,
        )
        .expect("valid lb");
        let member = LoadBalancerMember::new(ServerId::new(), 8080, 1).expect("valid member");

        let error = lb
            .add_member(member.clone(), true)
            .expect_err("a load balancer cannot be a member");
        assert!(matches!(error, DomainError::Validation { field, .. } if field == "server_id"));
        lb.add_member(member, false).expect("plain server");
        assert_eq!(lb.members().len(), 1);
    }

    #[test]
    fn load_balancer_routes_only_to_healthy_members() {
        let mut lb = LoadBalancer::new(
            LoadBalancerId::new(),
            "web-lb".to_owned(),
            "0.0.0.0".to_owned(),
            80,
            LoadBalancerMode::Http,
            LoadBalancerAlgorithm::RoundRobin,
        )
        .expect("valid lb");
        let first = LoadBalancerMember::new(ServerId::new(), 8080, 1).expect("valid");
        let second = LoadBalancerMember::new(ServerId::new(), 8080, 1).expect("valid");
        let first_id = first.server_id();
        lb.add_member(first, false).expect("member");
        lb.add_member(second, false).expect("member");

        lb.record_member_health(first_id, false);

        let healthy = lb.healthy_members();
        assert_eq!(healthy.len(), 1);
        assert_ne!(healthy[0].server_id(), first_id);
    }

    #[test]
    fn certificate_requires_http_mode_and_hides_the_key() {
        let mut tcp = LoadBalancer::new(
            LoadBalancerId::new(),
            "tcp-lb".to_owned(),
            "0.0.0.0".to_owned(),
            5432,
            LoadBalancerMode::Tcp,
            LoadBalancerAlgorithm::LeastConnections,
        )
        .expect("valid lb");
        let certificate = LoadBalancerCertificate::new(
            "wildcard".to_owned(),
            "-----BEGIN CERTIFICATE-----".to_owned(),
            "enc:v1:key".to_owned(),
            String::new(),
        )
        .expect("valid cert");

        let error = tcp
            .attach_certificate(certificate.clone())
            .expect_err("tcp balancer");
        assert!(matches!(error, DomainError::Conflict(_)));

        let mut http = LoadBalancer::new(
            LoadBalancerId::new(),
            "https-lb".to_owned(),
            "0.0.0.0".to_owned(),
            443,
            LoadBalancerMode::Http,
            LoadBalancerAlgorithm::RoundRobin,
        )
        .expect("valid lb");
        http.attach_certificate(certificate).expect("http accepts");
        assert_eq!(http.certificates().len(), 1);
        assert_eq!(
            http.certificates()[0].private_key_ciphertext(),
            "enc:v1:key"
        );
    }

    #[test]
    fn passthrough_device_is_attached_once_and_respects_hot_plug() {
        let mut device = PassthroughDevice::new(
            PassthroughDeviceId::new(),
            NodeId::new(),
            "10de".to_owned(),
            "2204".to_owned(),
            DeviceKind::Gpu,
        )
        .expect("valid device");
        device.mark_vga_controller();
        assert!(device.is_vga_controller());

        let first = ServerId::new();
        let second = ServerId::new();
        let error = device.attach(first, true, false).expect_err("no hot-plug");
        assert!(matches!(error, DomainError::Conflict(_)));

        device.attach(first, false, false).expect("stopped vm");
        assert_eq!(device.assigned_to(), Some(first));
        let error = device
            .attach(second, false, false)
            .expect_err("attached to another vm");
        assert!(matches!(error, DomainError::Conflict(_)));

        assert_eq!(device.detach(), Some(first));
    }
}
