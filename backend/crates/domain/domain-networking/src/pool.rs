//! IPv4 IP pools, their addresses, and IPv6 subnets.

use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use serde::{Deserialize, Serialize};

use crate::ids::{IpAddressId, IpPoolId, Ipv4Cidr, Ipv6Cidr, Ipv6SubnetId, NodeGroupId};

/// The allocation state of one address in a pool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", content = "value", rename_all = "snake_case")]
pub enum IpState {
    /// Available to allocate.
    Free,
    /// Allocated to a server.
    Assigned(ServerId),
    /// Held by an administrator; not allocatable.
    Locked,
    /// Reserved by the network; not allocatable.
    Reserved,
}

/// One address in an IPv4 pool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoolIp {
    id: IpAddressId,
    address: Ipv4Addr,
    state: IpState,
    primary: bool,
    ptr: Option<String>,
}

impl PoolIp {
    /// Add a free address to a pool.
    #[must_use]
    pub fn new(id: IpAddressId, address: Ipv4Addr) -> Self {
        Self {
            id,
            address,
            state: IpState::Free,
            primary: false,
            ptr: None,
        }
    }

    /// The address identifier.
    #[must_use]
    pub fn id(&self) -> IpAddressId {
        self.id
    }

    /// The IPv4 address.
    #[must_use]
    pub fn address(&self) -> Ipv4Addr {
        self.address
    }

    /// The allocation state.
    #[must_use]
    pub fn state(&self) -> &IpState {
        &self.state
    }

    /// Whether the address is the server's primary IP.
    #[must_use]
    pub fn is_primary(&self) -> bool {
        self.primary
    }

    /// The PTR name configured for the address.
    #[must_use]
    pub fn ptr(&self) -> Option<&str> {
        self.ptr.as_deref()
    }

    /// Whether the address is free to allocate.
    #[must_use]
    pub fn is_free(&self) -> bool {
        matches!(self.state, IpState::Free)
    }

    /// Allocate the address to a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the address is not free.
    pub fn assign(&mut self, server_id: ServerId) -> Result<(), DomainError> {
        if !self.is_free() {
            return Err(DomainError::conflict("the ip is not free"));
        }

        self.state = IpState::Assigned(server_id);
        Ok(())
    }

    /// Release the address back to the pool.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the address is not assigned.
    pub fn release(&mut self) -> Result<(), DomainError> {
        if !matches!(self.state, IpState::Assigned(_)) {
            return Err(DomainError::conflict("the ip is not assigned"));
        }

        self.state = IpState::Free;
        self.primary = false;
        self.ptr = None;
        Ok(())
    }

    /// Mark the address locked.
    pub fn lock(&mut self) {
        self.state = IpState::Locked;
    }

    /// Mark the address reserved.
    pub fn reserve(&mut self) {
        self.state = IpState::Reserved;
    }

    /// Mark the address primary for its server.
    pub fn set_primary(&mut self, primary: bool) {
        self.primary = primary;
    }

    /// Set the PTR name.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn set_ptr(&mut self, name: String) -> Result<(), DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("ptr", "blank"));
        }
        self.ptr = Some(name);
        Ok(())
    }

    /// Refuse removing an address assigned to a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when assigned.
    pub fn ensure_removable(&self) -> Result<(), DomainError> {
        if matches!(self.state, IpState::Assigned(_)) {
            return Err(DomainError::conflict(
                "the ip is assigned to a server and cannot be removed",
            ));
        }

        Ok(())
    }
}

/// An IPv4 pool serving a set of nodes and node groups.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IpPool {
    id: IpPoolId,
    name: String,
    cidr: Ipv4Cidr,
    gateway: Ipv4Addr,
    dns_servers: Vec<IpAddr>,
    nodes: BTreeSet<NodeId>,
    #[serde(default)]
    node_groups: BTreeSet<NodeGroupId>,
    addresses: Vec<PoolIp>,
    reverse_dns: bool,
}

impl IpPool {
    /// Create an empty pool for a subnet and gateway.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank or the
    /// gateway lies outside the subnet.
    pub fn new(
        id: IpPoolId,
        name: String,
        cidr: Ipv4Cidr,
        gateway: Ipv4Addr,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        if !cidr.contains(gateway) {
            return Err(DomainError::validation(
                "gateway",
                "outside the pool subnet",
            ));
        }

        Ok(Self {
            id,
            name,
            cidr,
            gateway,
            dns_servers: Vec::new(),
            nodes: BTreeSet::new(),
            node_groups: BTreeSet::new(),
            addresses: Vec::new(),
            reverse_dns: false,
        })
    }

    /// The pool identifier.
    #[must_use]
    pub fn id(&self) -> IpPoolId {
        self.id
    }

    /// The pool name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The subnet.
    #[must_use]
    pub fn cidr(&self) -> Ipv4Cidr {
        self.cidr
    }

    /// The gateway.
    #[must_use]
    pub fn gateway(&self) -> Ipv4Addr {
        self.gateway
    }

    /// The netmask.
    #[must_use]
    pub fn netmask(&self) -> Ipv4Addr {
        self.cidr.netmask()
    }

    /// The configured DNS servers.
    #[must_use]
    pub fn dns_servers(&self) -> &[IpAddr] {
        &self.dns_servers
    }

    /// The nodes the pool serves.
    #[must_use]
    pub fn nodes(&self) -> &BTreeSet<NodeId> {
        &self.nodes
    }

    /// The node groups the pool is associated with.
    #[must_use]
    pub fn node_groups(&self) -> &BTreeSet<NodeGroupId> {
        &self.node_groups
    }

    /// The addresses in the pool.
    #[must_use]
    pub fn addresses(&self) -> &[PoolIp] {
        &self.addresses
    }

    /// Whether reverse DNS is enabled for the pool.
    #[must_use]
    pub fn reverse_dns_enabled(&self) -> bool {
        self.reverse_dns
    }

    /// Replace the DNS servers.
    pub fn set_dns_servers(&mut self, servers: Vec<IpAddr>) {
        self.dns_servers = servers;
    }

    /// Replace the pool name.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn rename(&mut self, name: String) -> Result<(), DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        self.name = name;
        Ok(())
    }

    /// Associate a node with the pool.
    pub fn add_node(&mut self, node: NodeId) {
        self.nodes.insert(node);
    }

    /// Replace the nodes the pool serves.
    pub fn set_nodes(&mut self, nodes: Vec<NodeId>) {
        self.nodes = nodes.into_iter().collect();
    }

    /// Associate a node group with the pool.
    pub fn add_node_group(&mut self, group: NodeGroupId) {
        self.node_groups.insert(group);
    }

    /// Replace the node groups the pool is associated with.
    pub fn set_node_groups(&mut self, groups: Vec<NodeGroupId>) {
        self.node_groups = groups.into_iter().collect();
    }

    /// Enable or disable reverse DNS for the pool.
    pub fn set_reverse_dns(&mut self, enabled: bool) {
        self.reverse_dns = enabled;
    }

    /// Add an address to the pool, rejecting a duplicate or one outside the
    /// subnet.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the address is outside the
    /// subnet and [`DomainError::Conflict`] when already present.
    pub fn add_address(&mut self, ip: PoolIp) -> Result<(), DomainError> {
        if !self.cidr.contains(ip.address()) {
            return Err(DomainError::validation(
                "address",
                "outside the pool subnet",
            ));
        }
        if self
            .addresses
            .iter()
            .any(|stored| stored.address() == ip.address())
        {
            return Err(DomainError::conflict("the ip is already in the pool"));
        }

        self.addresses.push(ip);
        Ok(())
    }

    /// Add every missing address between two inclusive endpoints.
    ///
    /// Endpoints must be ordered, lie inside the subnet, and the inclusive
    /// span must not exceed `max`. Existing addresses are skipped, so
    /// repeating the same range adds nothing.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the range is inverted, an
    /// endpoint is outside the subnet, or the span exceeds `max`.
    pub fn add_address_range(
        &mut self,
        first: Ipv4Addr,
        last: Ipv4Addr,
        max: usize,
    ) -> Result<usize, DomainError> {
        if first > last {
            return Err(DomainError::validation(
                "range",
                "first address must not follow last",
            ));
        }
        if !self.cidr.contains(first) {
            return Err(DomainError::validation("first", "outside the pool subnet"));
        }
        if !self.cidr.contains(last) {
            return Err(DomainError::validation("last", "outside the pool subnet"));
        }

        let span = u64::from(u32::from(last) - u32::from(first)) + 1;
        let cap = u64::try_from(max).unwrap_or(u64::MAX);
        if span > cap {
            return Err(DomainError::validation(
                "range",
                format!("at most {max} addresses"),
            ));
        }

        let mut added = 0;
        for value in u32::from(first)..=u32::from(last) {
            let address = Ipv4Addr::from(value);
            if self.addresses.iter().any(|ip| ip.address() == address) {
                continue;
            }
            self.addresses
                .push(PoolIp::new(IpAddressId::new(), address));
            added += 1;
        }
        Ok(added)
    }

    /// Find an address by identifier.
    #[must_use]
    pub fn find_address(&self, id: IpAddressId) -> Option<&PoolIp> {
        self.addresses.iter().find(|ip| ip.id() == id)
    }

    /// Find an address by value.
    #[must_use]
    pub fn find_address_by_value(&self, address: Ipv4Addr) -> Option<&PoolIp> {
        self.addresses.iter().find(|ip| ip.address() == address)
    }

    /// Set the PTR name for an address in the pool.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the address is absent and
    /// [`DomainError::Validation`] when the name is blank.
    pub fn set_ptr(&mut self, address: Ipv4Addr, ptr: String) -> Result<(), DomainError> {
        let Some(existing) = self.addresses.iter_mut().find(|ip| ip.address() == address) else {
            return Err(DomainError::not_found("ip address"));
        };
        existing.set_ptr(ptr)
    }

    /// Remove an address that is not assigned to a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when absent and
    /// [`DomainError::Conflict`] when assigned.
    pub fn remove_address(&mut self, id: IpAddressId) -> Result<(), DomainError> {
        let position = self
            .addresses
            .iter()
            .position(|ip| ip.id() == id)
            .ok_or_else(|| DomainError::not_found("ip address"))?;

        self.addresses[position].ensure_removable()?;
        self.addresses.remove(position);
        Ok(())
    }

    /// Allocate a free address to a server, marking the first allocation
    /// primary.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when no address is free.
    pub fn allocate(&mut self, server_id: ServerId) -> Result<PoolIp, DomainError> {
        let has_primary = self.addresses.iter().any(|ip| {
            matches!(ip.state(), IpState::Assigned(holder) if *holder == server_id)
                && ip.is_primary()
        });
        let position = self
            .addresses
            .iter()
            .position(PoolIp::is_free)
            .ok_or_else(|| DomainError::conflict("no free ip in the pool"))?;

        self.addresses[position].assign(server_id)?;
        if !has_primary {
            self.addresses[position].set_primary(true);
        }
        Ok(self.addresses[position].clone())
    }

    /// Release every address held by a server.
    pub fn release_server(&mut self, server_id: ServerId) {
        for ip in &mut self.addresses {
            if matches!(ip.state(), IpState::Assigned(holder) if *holder == server_id) {
                let _ = ip.release();
            }
        }
    }

    /// The addresses assigned to a server.
    #[must_use]
    pub fn addresses_for(&self, server_id: ServerId) -> Vec<PoolIp> {
        self.addresses
            .iter()
            .filter(|ip| matches!(ip.state(), IpState::Assigned(holder) if *holder == server_id))
            .cloned()
            .collect()
    }
}

/// Prefix length of a delegated router prefix.
pub const ROUTER_PREFIX_LEN: u8 = 64;

/// How an IPv6 subnet hands public addresses to servers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ipv6Mode {
    /// One individual client address per server.
    #[default]
    Address,
    /// One delegated router prefix per server.
    Router,
    /// Individual addresses by default, with an administrator-granted router
    /// prefix.
    Mixed,
}

impl Ipv6Mode {
    /// The lowercase wire form.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Address => "address",
            Self::Router => "router",
            Self::Mixed => "mixed",
        }
    }

    /// Whether the mode allocates individual client addresses.
    #[must_use]
    pub fn allows_address(&self) -> bool {
        matches!(self, Self::Address | Self::Mixed)
    }

    /// Whether the mode allocates delegated router prefixes.
    #[must_use]
    pub fn allows_router(&self) -> bool {
        matches!(self, Self::Router | Self::Mixed)
    }

    /// Parse the wire form.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unknown mode.
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        match text.trim() {
            "address" => Ok(Self::Address),
            "router" => Ok(Self::Router),
            "mixed" => Ok(Self::Mixed),
            other => Err(DomainError::validation(
                "mode",
                format!("unknown ipv6 mode `{other}`"),
            )),
        }
    }
}

/// An IPv6 allocation held by one server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ipv6Allocation {
    /// One individual public client address.
    Address(Ipv6Addr),
    /// One delegated router prefix.
    Router(Ipv6Cidr),
}

/// The router address of a delegated prefix: its first host.
#[must_use]
pub fn router_address(prefix: Ipv6Cidr) -> Ipv6Addr {
    prefix.nth(1)
}

/// An IPv6 subnet servers allocate addresses from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ipv6Subnet {
    id: Ipv6SubnetId,
    #[serde(default)]
    name: String,
    cidr: Ipv6Cidr,
    gateway: Ipv6Addr,
    pool_id: Option<IpPoolId>,
    nodes: BTreeSet<NodeId>,
    #[serde(default)]
    node_groups: BTreeSet<NodeGroupId>,
    #[serde(default)]
    dns_servers: Vec<IpAddr>,
    #[serde(default)]
    mode: Ipv6Mode,
    allocated: BTreeSet<Ipv6Addr>,
    #[serde(default)]
    address_owners: BTreeMap<Ipv6Addr, ServerId>,
    #[serde(default)]
    router_prefixes: BTreeMap<ServerId, Ipv6Cidr>,
}

impl Ipv6Subnet {
    /// Create a subnet.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank or the
    /// gateway is outside the subnet.
    pub fn new(
        id: Ipv6SubnetId,
        name: String,
        cidr: Ipv6Cidr,
        gateway: Ipv6Addr,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        if !cidr.contains(gateway) {
            return Err(DomainError::validation("gateway", "outside the subnet"));
        }

        Ok(Self {
            id,
            name,
            cidr,
            gateway,
            pool_id: None,
            nodes: BTreeSet::new(),
            node_groups: BTreeSet::new(),
            dns_servers: Vec::new(),
            mode: Ipv6Mode::Address,
            allocated: BTreeSet::new(),
            address_owners: BTreeMap::new(),
            router_prefixes: BTreeMap::new(),
        })
    }

    /// The subnet identifier.
    #[must_use]
    pub fn id(&self) -> Ipv6SubnetId {
        self.id
    }

    /// The subnet name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The CIDR.
    #[must_use]
    pub fn cidr(&self) -> Ipv6Cidr {
        self.cidr
    }

    /// The netmask derived from the prefix.
    #[must_use]
    pub fn netmask(&self) -> Ipv6Addr {
        self.cidr.netmask()
    }

    /// The gateway.
    #[must_use]
    pub fn gateway(&self) -> Ipv6Addr {
        self.gateway
    }

    /// The IPv4 pool the subnet is associated with, when any.
    #[must_use]
    pub fn pool_id(&self) -> Option<IpPoolId> {
        self.pool_id
    }

    /// The nodes the subnet serves.
    #[must_use]
    pub fn nodes(&self) -> &BTreeSet<NodeId> {
        &self.nodes
    }

    /// The node groups the subnet is associated with.
    #[must_use]
    pub fn node_groups(&self) -> &BTreeSet<NodeGroupId> {
        &self.node_groups
    }

    /// The configured DNS servers.
    #[must_use]
    pub fn dns_servers(&self) -> &[IpAddr] {
        &self.dns_servers
    }

    /// Replace the subnet name.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn rename(&mut self, name: String) -> Result<(), DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        self.name = name;
        Ok(())
    }

    /// Replace the DNS servers.
    pub fn set_dns_servers(&mut self, servers: Vec<IpAddr>) {
        self.dns_servers = servers;
    }

    /// Associate the subnet with an IPv4 pool.
    pub fn set_pool_id(&mut self, pool_id: Option<IpPoolId>) {
        self.pool_id = pool_id;
    }

    /// Associate a node with the subnet.
    pub fn add_node(&mut self, node: NodeId) {
        self.nodes.insert(node);
    }

    /// Replace the nodes the subnet serves.
    pub fn set_nodes(&mut self, nodes: Vec<NodeId>) {
        self.nodes = nodes.into_iter().collect();
    }

    /// Associate a node group with the subnet.
    pub fn add_node_group(&mut self, group: NodeGroupId) {
        self.node_groups.insert(group);
    }

    /// Replace the node groups the subnet is associated with.
    pub fn set_node_groups(&mut self, groups: Vec<NodeGroupId>) {
        self.node_groups = groups.into_iter().collect();
    }

    /// The subnet allocation mode.
    #[must_use]
    pub fn mode(&self) -> Ipv6Mode {
        self.mode
    }

    /// Change the subnet allocation mode.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the subnet is too small for
    /// router prefixes or existing allocations are incompatible with the mode.
    pub fn set_mode(&mut self, mode: Ipv6Mode) -> Result<(), DomainError> {
        if mode.allows_router() && self.cidr.prefix() >= ROUTER_PREFIX_LEN {
            return Err(DomainError::validation(
                "mode",
                "router mode needs a subnet larger than /64",
            ));
        }
        if mode == Ipv6Mode::Address && !self.router_prefixes.is_empty() {
            return Err(DomainError::validation(
                "mode",
                "the subnet has router prefixes allocated",
            ));
        }
        if mode == Ipv6Mode::Router && !self.address_owners.is_empty() {
            return Err(DomainError::validation(
                "mode",
                "the subnet has server addresses allocated",
            ));
        }
        self.mode = mode;
        Ok(())
    }

    /// The router prefixes delegated from this subnet, keyed by server.
    #[must_use]
    pub fn router_prefixes(&self) -> &BTreeMap<ServerId, Ipv6Cidr> {
        &self.router_prefixes
    }

    /// The allocations held by a server.
    #[must_use]
    pub fn allocations_for(&self, server: ServerId) -> Vec<Ipv6Allocation> {
        let mut allocations: Vec<Ipv6Allocation> = self
            .address_owners
            .iter()
            .filter(|(_, owner)| **owner == server)
            .map(|(address, _)| Ipv6Allocation::Address(*address))
            .collect();
        if let Some(prefix) = self.router_prefixes.get(&server) {
            allocations.push(Ipv6Allocation::Router(*prefix));
        }
        allocations
    }

    /// Allocate the next free address for an administrator.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the subnet is exhausted.
    pub fn allocate(&mut self) -> Result<Ipv6Addr, DomainError> {
        let address = self.next_free_address()?;
        self.allocated.insert(address);
        Ok(address)
    }

    /// Allocate an individual public address owned by a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the mode does not allocate
    /// individual addresses, [`DomainError::Conflict`] when the server already
    /// has an address or the subnet is exhausted.
    pub fn allocate_address_for(&mut self, server: ServerId) -> Result<Ipv6Addr, DomainError> {
        if !self.mode.allows_address() {
            return Err(DomainError::validation(
                "mode",
                "this subnet does not allocate individual addresses",
            ));
        }
        if self.address_owners.values().any(|owner| *owner == server) {
            return Err(DomainError::conflict(
                "the server already has an ipv6 address",
            ));
        }
        let address = self.next_free_address()?;
        self.allocated.insert(address);
        self.address_owners.insert(address, server);
        Ok(address)
    }

    /// Allocate a delegated `/64` router prefix owned by a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the mode does not allocate
    /// router prefixes, [`DomainError::Conflict`] when the server already has a
    /// prefix or no `/64` block remains.
    pub fn allocate_router_prefix(&mut self, server: ServerId) -> Result<Ipv6Cidr, DomainError> {
        if !self.mode.allows_router() || self.cidr.prefix() >= ROUTER_PREFIX_LEN {
            return Err(DomainError::validation(
                "mode",
                "this subnet does not allocate router prefixes",
            ));
        }
        if self.router_prefixes.contains_key(&server) {
            return Err(DomainError::conflict(
                "the server already has a router prefix",
            ));
        }
        let blocks = 1_u128 << (ROUTER_PREFIX_LEN - self.cidr.prefix());
        for index in 0..blocks {
            let network = self.cidr.nth(index << 64);
            let prefix = Ipv6Cidr::new(network, ROUTER_PREFIX_LEN)?;
            if prefix.contains(self.gateway)
                || self
                    .allocated
                    .iter()
                    .any(|address| prefix.contains(*address))
                || self
                    .router_prefixes
                    .values()
                    .any(|existing| existing.overlaps(&prefix))
            {
                continue;
            }
            self.router_prefixes.insert(server, prefix);
            return Ok(prefix);
        }
        Err(DomainError::conflict("no free ipv6 router prefix"))
    }

    /// Release a server's address and router prefix back to the subnet.
    pub fn release_server(&mut self, server: ServerId) -> Vec<Ipv6Allocation> {
        let mut released = Vec::new();
        let addresses: Vec<Ipv6Addr> = self
            .address_owners
            .iter()
            .filter(|(_, owner)| **owner == server)
            .map(|(address, _)| *address)
            .collect();
        for address in addresses {
            self.address_owners.remove(&address);
            self.allocated.remove(&address);
            released.push(Ipv6Allocation::Address(address));
        }
        if let Some(prefix) = self.router_prefixes.remove(&server) {
            released.push(Ipv6Allocation::Router(prefix));
        }
        released
    }

    /// Release an address back to the subnet.
    pub fn release(&mut self, address: Ipv6Addr) -> bool {
        self.address_owners.remove(&address);
        self.allocated.remove(&address)
    }

    /// The allocated addresses.
    #[must_use]
    pub fn allocated(&self) -> &BTreeSet<Ipv6Addr> {
        &self.allocated
    }

    fn next_free_address(&self) -> Result<Ipv6Addr, DomainError> {
        let size = self.cidr.size();
        let mut offset: u128 = 2;
        while offset < size {
            let candidate = self.cidr.nth(offset);
            if self
                .router_prefixes
                .values()
                .any(|prefix| prefix.contains(candidate))
            {
                let next_block = (offset >> 64) + 1;
                if next_block >= (size >> 64) {
                    break;
                }
                offset = (next_block << 64) + 2;
                continue;
            }
            if candidate != self.gateway && !self.allocated.contains(&candidate) {
                return Ok(candidate);
            }
            offset += 1;
        }
        Err(DomainError::conflict("the ipv6 subnet is exhausted"))
    }
}

/// An IP allocation, release, or change log entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IpLogEntry {
    id: crate::ids::IpLogId,
    server_id: Option<ServerId>,
    address: IpAddr,
    actor: Option<UserId>,
    action: IpLogAction,
    at: jiff::Timestamp,
}

/// What happened to an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IpLogAction {
    /// The address was assigned to a server.
    Allocate,
    /// The address was returned to the pool.
    Release,
    /// The address or its metadata changed.
    Change,
}

impl IpLogAction {
    /// The wire form of the action.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Allocate => "allocate",
            Self::Release => "release",
            Self::Change => "change",
        }
    }
}

impl IpLogEntry {
    /// Record a log entry.
    #[must_use]
    pub fn new(
        id: crate::ids::IpLogId,
        server_id: Option<ServerId>,
        address: IpAddr,
        actor: Option<UserId>,
        action: IpLogAction,
        at: jiff::Timestamp,
    ) -> Self {
        Self {
            id,
            server_id,
            address,
            actor,
            action,
            at,
        }
    }

    /// The entry identifier.
    #[must_use]
    pub fn id(&self) -> crate::ids::IpLogId {
        self.id
    }

    /// The server the entry concerns, when any.
    #[must_use]
    pub fn server_id(&self) -> Option<ServerId> {
        self.server_id
    }

    /// The address.
    #[must_use]
    pub fn address(&self) -> IpAddr {
        self.address
    }

    /// The actor, when a user performed it.
    #[must_use]
    pub fn actor(&self) -> Option<UserId> {
        self.actor
    }

    /// What happened.
    #[must_use]
    pub fn action(&self) -> IpLogAction {
        self.action
    }

    /// When it happened.
    #[must_use]
    pub fn at(&self) -> jiff::Timestamp {
        self.at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool() -> IpPool {
        IpPool::new(
            IpPoolId::new(),
            "public".to_owned(),
            Ipv4Cidr::parse("10.0.0.0/24").expect("valid"),
            Ipv4Addr::new(10, 0, 0, 1),
        )
        .expect("valid pool")
    }

    #[test]
    fn new_pool_starts_empty_and_gateway_must_be_inside() {
        let pool = pool();
        assert_eq!(pool.addresses(), Vec::new());
        assert_eq!(pool.nodes().len(), 0);

        let error = IpPool::new(
            IpPoolId::new(),
            "bad".to_owned(),
            Ipv4Cidr::parse("10.0.0.0/24").expect("valid"),
            Ipv4Addr::new(10, 0, 1, 1),
        )
        .expect_err("gateway outside the subnet");
        assert!(matches!(error, DomainError::Validation { field, .. } if field == "gateway"));
    }

    #[test]
    fn adding_addresses_lists_them_free_and_rejects_duplicates() {
        let mut pool = pool();
        let address = Ipv4Addr::new(10, 0, 0, 10);
        pool.add_address(PoolIp::new(IpAddressId::new(), address))
            .expect("valid address");

        assert!(pool.addresses()[0].is_free());
        let error = pool
            .add_address(PoolIp::new(IpAddressId::new(), address))
            .expect_err("duplicate");
        assert!(matches!(error, DomainError::Conflict(_)));

        let error = pool
            .add_address(PoolIp::new(
                IpAddressId::new(),
                Ipv4Addr::new(192, 168, 1, 1),
            ))
            .expect_err("outside the subnet");
        assert!(matches!(error, DomainError::Validation { field, .. } if field == "address"));
    }

    #[test]
    fn allocate_takes_the_first_free_and_marks_it_primary() {
        let mut pool = pool();
        pool.add_address(PoolIp::new(IpAddressId::new(), Ipv4Addr::new(10, 0, 0, 10)))
            .expect("valid");
        pool.add_address(PoolIp::new(IpAddressId::new(), Ipv4Addr::new(10, 0, 0, 11)))
            .expect("valid");
        let server = ServerId::new();

        let first = pool.allocate(server).expect("first free");
        assert_eq!(first.address(), Ipv4Addr::new(10, 0, 0, 10));
        assert!(first.is_primary());

        let second = pool.allocate(server).expect("second free");
        assert_eq!(second.address(), Ipv4Addr::new(10, 0, 0, 11));
        assert!(!second.is_primary());

        assert_eq!(pool.addresses_for(server).len(), 2);
    }

    #[test]
    fn allocation_with_no_free_ip_is_refused() {
        let mut pool = pool();
        let error = pool.allocate(ServerId::new()).expect_err("empty pool");
        assert!(matches!(error, DomainError::Conflict(_)));
    }

    #[test]
    fn release_returns_the_address_to_free() {
        let mut pool = pool();
        pool.add_address(PoolIp::new(IpAddressId::new(), Ipv4Addr::new(10, 0, 0, 10)))
            .expect("valid");
        let server = ServerId::new();
        pool.allocate(server).expect("allocate");

        pool.release_server(server);

        assert_eq!(pool.addresses_for(server), Vec::new());
        assert!(pool.addresses()[0].is_free());
    }

    #[test]
    fn assigned_address_cannot_be_removed() {
        let mut pool = pool();
        let id = IpAddressId::new();
        pool.add_address(PoolIp::new(id, Ipv4Addr::new(10, 0, 0, 10)))
            .expect("valid");
        pool.allocate(ServerId::new()).expect("allocate");

        let error = pool.remove_address(id).expect_err("assigned");
        assert!(matches!(error, DomainError::Conflict(_)));
        assert_eq!(pool.addresses().len(), 1);
    }

    #[test]
    fn ipv6_subnet_allocates_distinct_addresses_and_releases() {
        let mut subnet = Ipv6Subnet::new(
            Ipv6SubnetId::new(),
            "public-v6".to_owned(),
            Ipv6Cidr::parse("2001:db8:1::/64").expect("valid"),
            "2001:db8:1::1".parse().expect("valid"),
        )
        .expect("valid subnet");

        let first = subnet.allocate().expect("first");
        let second = subnet.allocate().expect("second");
        assert_ne!(first, second);
        assert!(subnet.cidr().contains(first));
        assert_ne!(first, subnet.gateway());

        assert!(subnet.release(first));
        assert_eq!(subnet.allocate().expect("reused"), first);
    }

    #[test]
    fn ptr_requires_a_name() {
        let mut ip = PoolIp::new(IpAddressId::new(), Ipv4Addr::new(10, 0, 0, 10));
        assert!(ip.set_ptr(" ".to_owned()).is_err());
        ip.set_ptr("host.example.com".to_owned())
            .expect("valid ptr");
        assert_eq!(ip.ptr(), Some("host.example.com"));
    }

    #[test]
    fn ptr_can_be_set_on_an_assigned_address() {
        let mut pool = pool();
        let address = Ipv4Addr::new(10, 0, 0, 10);
        pool.add_address(PoolIp::new(IpAddressId::new(), address))
            .expect("valid");
        pool.allocate(ServerId::new()).expect("allocate");

        pool.set_ptr(address, "web.example.com".to_owned())
            .expect("ptr set on assigned address");
        let stored = pool
            .find_address_by_value(address)
            .expect("address present");
        assert_eq!(stored.ptr(), Some("web.example.com"));

        let missing = pool
            .set_ptr(Ipv4Addr::new(10, 0, 0, 99), "x".to_owned())
            .expect_err("unknown address");
        assert!(matches!(missing, DomainError::NotFound { .. }));
    }

    #[test]
    fn add_address_range_fills_gaps_between_endpoints() {
        let mut pool = pool();
        pool.add_address(PoolIp::new(IpAddressId::new(), Ipv4Addr::new(10, 0, 0, 12)))
            .expect("valid");

        let added = pool
            .add_address_range(
                Ipv4Addr::new(10, 0, 0, 10),
                Ipv4Addr::new(10, 0, 0, 13),
                100,
            )
            .expect("valid range");

        assert_eq!(added, 3);
        assert_eq!(pool.addresses().len(), 4);
        for last in 10..=13 {
            assert!(
                pool.find_address_by_value(Ipv4Addr::new(10, 0, 0, last))
                    .is_some()
            );
        }
    }

    #[test]
    fn add_address_range_skips_existing_addresses_and_is_idempotent() {
        let mut pool = pool();
        for last in 10..=12 {
            pool.add_address(PoolIp::new(
                IpAddressId::new(),
                Ipv4Addr::new(10, 0, 0, last),
            ))
            .expect("valid");
        }

        let added = pool
            .add_address_range(
                Ipv4Addr::new(10, 0, 0, 10),
                Ipv4Addr::new(10, 0, 0, 13),
                100,
            )
            .expect("valid range");
        assert_eq!(added, 1);
        assert_eq!(pool.addresses().len(), 4);

        let repeated = pool
            .add_address_range(
                Ipv4Addr::new(10, 0, 0, 10),
                Ipv4Addr::new(10, 0, 0, 13),
                100,
            )
            .expect("idempotent range");
        assert_eq!(repeated, 0);
        assert_eq!(pool.addresses().len(), 4);
    }

    #[test]
    fn add_address_range_rejects_an_inverted_range() {
        let mut pool = pool();
        let error = pool
            .add_address_range(
                Ipv4Addr::new(10, 0, 0, 13),
                Ipv4Addr::new(10, 0, 0, 10),
                100,
            )
            .expect_err("inverted range");

        assert!(matches!(error, DomainError::Validation { field, .. } if field == "range"));
        assert_eq!(pool.addresses().len(), 0);
    }

    #[test]
    fn add_address_range_rejects_endpoints_outside_the_subnet() {
        let mut pool = pool();
        let outside_first = pool
            .add_address_range(
                Ipv4Addr::new(9, 255, 255, 255),
                Ipv4Addr::new(10, 0, 0, 10),
                100,
            )
            .expect_err("first outside the subnet");
        assert!(matches!(outside_first, DomainError::Validation { field, .. } if field == "first"));

        let outside_last = pool
            .add_address_range(Ipv4Addr::new(10, 0, 0, 10), Ipv4Addr::new(10, 0, 1, 1), 100)
            .expect_err("last outside the subnet");
        assert!(matches!(outside_last, DomainError::Validation { field, .. } if field == "last"));
        assert_eq!(pool.addresses().len(), 0);
    }

    #[test]
    fn add_address_range_rejects_a_span_over_the_cap_without_overflowing() {
        let mut pool = pool();
        let error = pool
            .add_address_range(Ipv4Addr::new(10, 0, 0, 0), Ipv4Addr::new(10, 0, 0, 10), 10)
            .expect_err("eleven addresses over a cap of ten");
        assert!(matches!(error, DomainError::Validation { field, .. } if field == "range"));
        assert_eq!(pool.addresses().len(), 0);

        let mut full = IpPool::new(
            IpPoolId::new(),
            "all".to_owned(),
            Ipv4Cidr::parse("0.0.0.0/0").expect("valid"),
            Ipv4Addr::UNSPECIFIED,
        )
        .expect("valid pool");
        let huge = full
            .add_address_range(Ipv4Addr::UNSPECIFIED, Ipv4Addr::BROADCAST, 5000)
            .expect_err("the whole IPv4 space is over the cap");
        assert!(matches!(huge, DomainError::Validation { field, .. } if field == "range"));
        assert_eq!(full.addresses().len(), 0);
    }

    #[test]
    fn pool_settings_replace_scope_and_rename() {
        let mut pool = pool();
        let node = NodeId::new();
        let group = NodeGroupId::new();

        pool.rename("renamed".to_owned()).expect("valid name");
        pool.set_nodes(vec![node]);
        pool.set_node_groups(vec![group]);

        assert_eq!(pool.name(), "renamed");
        assert!(pool.nodes().contains(&node));
        assert!(pool.node_groups().contains(&group));

        let replacement = NodeGroupId::new();
        pool.set_node_groups(vec![replacement]);
        assert!(!pool.node_groups().contains(&group));
        assert!(pool.node_groups().contains(&replacement));

        let error = pool.rename(" ".to_owned()).expect_err("blank name");
        assert!(matches!(error, DomainError::Validation { field, .. } if field == "name"));
    }

    #[test]
    fn pool_payload_without_node_groups_decodes_empty() {
        let mut pool = pool();
        pool.add_node_group(NodeGroupId::new());
        let mut payload = serde_json::to_value(&pool).expect("serializes");
        payload
            .as_object_mut()
            .expect("an object")
            .remove("node_groups");

        let decoded: IpPool = serde_json::from_value(payload).expect("decodes old payload");
        assert_eq!(decoded.node_groups().len(), 0);
    }

    #[test]
    fn ipv6_subnet_settings_store_nameservers_and_node_groups() {
        let mut subnet = Ipv6Subnet::new(
            Ipv6SubnetId::new(),
            "public-v6".to_owned(),
            Ipv6Cidr::parse("2001:db8:1::/64").expect("valid"),
            "2001:db8:1::1".parse().expect("valid"),
        )
        .expect("valid subnet");
        let node = NodeId::new();
        let group = NodeGroupId::new();
        let dns: Vec<IpAddr> = vec!["2606:4700:4700::1111".parse().expect("dns")];

        subnet.set_dns_servers(dns.clone());
        subnet.set_nodes(vec![node]);
        subnet.set_node_groups(vec![group]);

        assert_eq!(subnet.name(), "public-v6");
        assert_eq!(
            subnet.netmask(),
            "ffff:ffff:ffff:ffff::".parse::<Ipv6Addr>().expect("mask")
        );
        assert_eq!(subnet.dns_servers(), dns.as_slice());
        assert!(subnet.nodes().contains(&node));
        assert!(subnet.node_groups().contains(&group));

        subnet.rename("renamed".to_owned()).expect("valid name");
        assert_eq!(subnet.name(), "renamed");

        let blank = Ipv6Subnet::new(
            Ipv6SubnetId::new(),
            " ".to_owned(),
            Ipv6Cidr::parse("2001:db8:2::/64").expect("valid"),
            "2001:db8:2::1".parse().expect("valid"),
        )
        .expect_err("blank name");
        assert!(matches!(blank, DomainError::Validation { field, .. } if field == "name"));
    }

    #[test]
    fn ipv6_subnet_payload_without_new_fields_decodes_defaults() {
        let subnet = Ipv6Subnet::new(
            Ipv6SubnetId::new(),
            "public-v6".to_owned(),
            Ipv6Cidr::parse("2001:db8:1::/64").expect("valid"),
            "2001:db8:1::1".parse().expect("valid"),
        )
        .expect("valid subnet");
        let mut payload = serde_json::to_value(&subnet).expect("serializes");
        let object = payload.as_object_mut().expect("an object");
        object.remove("name");
        object.remove("dns_servers");
        object.remove("node_groups");

        let decoded: Ipv6Subnet = serde_json::from_value(payload).expect("decodes old payload");
        assert_eq!(decoded.name(), "");
        assert_eq!(decoded.dns_servers().len(), 0);
        assert_eq!(decoded.node_groups().len(), 0);
    }

    fn v6_subnet(cidr: &str, gateway: &str) -> Ipv6Subnet {
        Ipv6Subnet::new(
            Ipv6SubnetId::new(),
            "public-v6".to_owned(),
            Ipv6Cidr::parse(cidr).expect("valid cidr"),
            gateway.parse().expect("valid gateway"),
        )
        .expect("valid subnet")
    }

    #[test]
    fn ipv6_subnet_defaults_to_address_mode_and_validates_router_size() {
        let mut subnet = v6_subnet("2001:db8:1::/64", "2001:db8:1::1");
        assert_eq!(subnet.mode(), Ipv6Mode::Address);
        assert_eq!(Ipv6Mode::parse("router").expect("parse"), Ipv6Mode::Router);
        assert!(Ipv6Mode::parse("bogus").is_err());
        assert!(subnet.set_mode(Ipv6Mode::Router).is_err());
        assert!(subnet.set_mode(Ipv6Mode::Mixed).is_err());
        assert_eq!(subnet.mode(), Ipv6Mode::Address);
        assert!(subnet.set_mode(Ipv6Mode::Address).is_ok());

        let mut larger = v6_subnet("2001:db8:1::/56", "2001:db8:1::1");
        assert!(larger.set_mode(Ipv6Mode::Mixed).is_ok());
        assert_eq!(larger.mode(), Ipv6Mode::Mixed);
    }

    #[test]
    fn ipv6_subnet_allocates_server_owned_addresses_and_releases() {
        let mut subnet = v6_subnet("2001:db8:1::/64", "2001:db8:1::1");
        let first = ServerId::new();
        let second = ServerId::new();

        let address = subnet.allocate_address_for(first).expect("first");
        assert_eq!(address, "2001:db8:1::2".parse::<Ipv6Addr>().expect("v6"));
        let other = subnet.allocate_address_for(second).expect("second");
        assert_ne!(address, other);
        assert_eq!(
            subnet.allocations_for(first),
            vec![Ipv6Allocation::Address(address)]
        );
        assert!(subnet.allocate_address_for(first).is_err());

        let released = subnet.release_server(first);
        assert_eq!(released, vec![Ipv6Allocation::Address(address)]);
        assert!(!subnet.allocated().contains(&address));
        assert_eq!(subnet.allocations_for(first), Vec::new());
        assert_eq!(subnet.allocate_address_for(first).expect("reused"), address);
    }

    #[test]
    fn ipv6_subnet_allocates_router_prefixes_and_refuses_incompatible_mode_changes() {
        let mut subnet = v6_subnet("2001:db8:1::/56", "2001:db8:1::1");
        subnet.set_mode(Ipv6Mode::Router).expect("router mode");
        let first = ServerId::new();
        let second = ServerId::new();

        let prefix = subnet.allocate_router_prefix(first).expect("prefix");
        assert_eq!(prefix, Ipv6Cidr::parse("2001:db8:1:1::/64").expect("cidr"));
        assert_eq!(
            router_address(prefix),
            "2001:db8:1:1::1".parse::<Ipv6Addr>().expect("v6")
        );
        let other = subnet.allocate_router_prefix(second).expect("second");
        assert_ne!(prefix, other);
        assert!(!prefix.overlaps(&other));
        assert_eq!(
            subnet.allocations_for(first),
            vec![Ipv6Allocation::Router(prefix)]
        );
        assert!(subnet.allocate_router_prefix(first).is_err());
        assert!(subnet.allocate_address_for(first).is_err());

        assert!(subnet.set_mode(Ipv6Mode::Address).is_err());
        assert!(subnet.set_mode(Ipv6Mode::Router).is_ok());

        let released = subnet.release_server(first);
        assert_eq!(released, vec![Ipv6Allocation::Router(prefix)]);
        assert_eq!(subnet.router_prefixes().len(), 1);
    }

    #[test]
    fn ipv6_mixed_subnet_serves_addresses_and_prefixes() {
        let mut subnet = v6_subnet("2001:db8:1::/56", "2001:db8:1::1");
        subnet.set_mode(Ipv6Mode::Mixed).expect("mixed mode");
        let server = ServerId::new();

        let address = subnet.allocate_address_for(server).expect("address");
        let prefix = subnet.allocate_router_prefix(server).expect("prefix");
        assert_eq!(
            subnet.allocations_for(server),
            vec![
                Ipv6Allocation::Address(address),
                Ipv6Allocation::Router(prefix)
            ]
        );
        assert!(subnet.set_mode(Ipv6Mode::Address).is_err());
        assert!(subnet.set_mode(Ipv6Mode::Router).is_err());

        let other = ServerId::new();
        let next = subnet.allocate_address_for(other).expect("next address");
        assert!(!prefix.contains(next));
        assert!(subnet.allocate_router_prefix(other).is_ok());
    }

    #[test]
    fn ipv6_admin_allocation_skips_delegated_prefixes() {
        let mut subnet = v6_subnet("2001:db8:1::/63", "2001:db8:1:1::1");
        subnet.set_mode(Ipv6Mode::Mixed).expect("mixed mode");
        let server = ServerId::new();

        let prefix = subnet.allocate_router_prefix(server).expect("prefix");
        assert_eq!(prefix, Ipv6Cidr::parse("2001:db8:1::/64").expect("cidr"));
        let address = subnet.allocate().expect("address");
        assert!(!prefix.contains(address));
        assert!(address.to_string().starts_with("2001:db8:1:1::"));
    }

    #[test]
    fn ipv6_subnet_payload_without_mode_decodes_defaults() {
        let subnet = v6_subnet("2001:db8:1::/56", "2001:db8:1::1");
        let mut payload = serde_json::to_value(&subnet).expect("serializes");
        let object = payload.as_object_mut().expect("an object");
        object.remove("mode");
        object.remove("address_owners");
        object.remove("router_prefixes");

        let decoded: Ipv6Subnet = serde_json::from_value(payload).expect("decodes old payload");
        assert_eq!(decoded.mode(), Ipv6Mode::Address);
        assert!(decoded.router_prefixes().is_empty());
        assert_eq!(decoded.allocations_for(ServerId::new()), Vec::new());
    }
}
