//! Per-instance private networks, firewall rules, and the host firewall port.
//!
//! The node firewall owns every public address an instance exposes. Instances
//! only ever see a dedicated private `/24`; the provider networks and the
//! firewall manager derive the same subnet from the instance kind and provider
//! id, so the panel never has to carry private addressing.

use std::fmt;
use std::net::{Ipv4Addr, Ipv6Addr};
#[cfg(any(test, feature = "mock"))]
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
#[cfg(any(test, feature = "mock"))]
use leaf_kernel::clock::{Clock, SystemClock};
use leaf_kernel::error::DomainError;

use crate::kind::InstanceKind;
use crate::network::FirewallRuleSpec;

/// Second octet of the private range used by VMs.
pub const VM_BASE_OCTET: u8 = 100;
/// Second octet of the private range used by Incus containers.
pub const CONTAINER_BASE_OCTET: u8 = 101;
/// Second octet of the private range used by Pelican game containers.
pub const GAME_BASE_OCTET: u8 = 102;
/// Prefix length of every per-instance subnet.
pub const SUBNET_PREFIX_LEN: u8 = 24;
/// Host address of the gateway on an instance subnet.
pub const GATEWAY_HOST: u8 = 1;
/// Host address assigned to the instance on its subnet.
pub const INSTANCE_HOST: u8 = 2;
/// Upper bound on a dynamic mapping lifetime, in seconds.
pub const MAX_DYNAMIC_TTL_SECONDS: u32 = 86_400;

/// The fixed private `/24` an instance owns on its node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct PrivateNetwork {
    kind: InstanceKind,
    subnet: Ipv4Addr,
}

impl PrivateNetwork {
    /// Derive the network for `provider_id` of `kind`.
    ///
    /// The derivation is deterministic: the same kind and id always produce the
    /// same subnet, so providers and the firewall agree without shared state.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when `provider_id` is blank.
    pub fn for_instance(kind: InstanceKind, provider_id: &str) -> Result<Self, DomainError> {
        if provider_id.trim().is_empty() {
            return Err(DomainError::validation("provider_id", "blank"));
        }

        let base = match kind {
            InstanceKind::Vm => VM_BASE_OCTET,
            InstanceKind::Container => CONTAINER_BASE_OCTET,
            InstanceKind::Game => GAME_BASE_OCTET,
        };
        let octet = 1 + (fnv1a(provider_id.as_bytes()) % 254) as u8;
        Ok(Self {
            kind,
            subnet: Ipv4Addr::new(10, base, octet, 0),
        })
    }

    /// The instance kind this network belongs to.
    #[must_use]
    pub fn kind(&self) -> InstanceKind {
        self.kind
    }

    /// The subnet's network address.
    #[must_use]
    pub fn subnet(&self) -> Ipv4Addr {
        self.subnet
    }

    /// The subnet in CIDR form, for example `10.100.42.0/24`.
    #[must_use]
    pub fn cidr(&self) -> String {
        format!("{}/{}", self.subnet, SUBNET_PREFIX_LEN)
    }

    /// The gateway address, the first usable host.
    #[must_use]
    pub fn gateway(&self) -> Ipv4Addr {
        Ipv4Addr::new(
            self.subnet.octets()[0],
            self.subnet.octets()[1],
            self.subnet.octets()[2],
            GATEWAY_HOST,
        )
    }

    /// The instance's private address, the second usable host.
    #[must_use]
    pub fn address(&self) -> Ipv4Addr {
        Ipv4Addr::new(
            self.subnet.octets()[0],
            self.subnet.octets()[1],
            self.subnet.octets()[2],
            INSTANCE_HOST,
        )
    }

    /// Whether `address` lies in this subnet.
    #[must_use]
    pub fn contains(&self, address: Ipv4Addr) -> bool {
        let subnet = self.subnet.octets();
        let candidate = address.octets();
        subnet[0..3] == candidate[0..3]
    }

    /// Whether two networks overlap.
    #[must_use]
    pub fn overlaps(&self, other: &Self) -> bool {
        self.subnet.octets()[0..3] == other.subnet.octets()[0..3]
    }

    /// The private IPv6 network address: a `/64` derived from the kind and the
    /// same hash octet as the IPv4 subnet.
    #[must_use]
    pub fn v6_subnet(&self) -> Ipv6Addr {
        let group = match self.kind {
            InstanceKind::Vm => 0xfd64,
            InstanceKind::Container => 0xfd65,
            InstanceKind::Game => 0xfd66,
        };
        Ipv6Addr::new(group, u16::from(self.subnet.octets()[2]), 0, 0, 0, 0, 0, 0)
    }

    /// The private IPv6 subnet in CIDR form.
    #[must_use]
    pub fn v6_cidr(&self) -> String {
        format!("{}/64", self.v6_subnet())
    }

    /// The gateway address on the private IPv6 subnet.
    #[must_use]
    pub fn v6_gateway(&self) -> Ipv6Addr {
        let subnet = self.v6_subnet().segments();
        Ipv6Addr::new(
            subnet[0], subnet[1], subnet[2], subnet[3], subnet[4], subnet[5], subnet[6], 1,
        )
    }

    /// The instance's private IPv6 address.
    #[must_use]
    pub fn v6_address(&self) -> Ipv6Addr {
        let subnet = self.v6_subnet().segments();
        Ipv6Addr::new(
            subnet[0], subnet[1], subnet[2], subnet[3], subnet[4], subnet[5], subnet[6], 2,
        )
    }

    /// Whether `address` lies in the private IPv6 subnet.
    #[must_use]
    pub fn v6_contains(&self, address: Ipv6Addr) -> bool {
        self.v6_subnet().segments()[0..4] == address.segments()[0..4]
    }
}

/// The provider-side name of an instance's dedicated network.
///
/// The name depends only on the provider id, so create and delete can agree
/// without remembering the kind, and stays below Linux's 15-character interface
/// limit.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when `provider_id` is blank.
pub fn instance_network_name(provider_id: &str) -> Result<String, DomainError> {
    if provider_id.trim().is_empty() {
        return Err(DomainError::validation("provider_id", "blank"));
    }
    Ok(format!("leaf-{:08x}", fnv1a32(provider_id.as_bytes())))
}

impl fmt::Display for PrivateNetwork {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.cidr())
    }
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn fnv1a32(bytes: &[u8]) -> u32 {
    let mut hash = 0x811c_9dc5_u32;
    for byte in bytes {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

/// Whether a rule allows or denies matching traffic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FirewallAction {
    /// Permit the traffic.
    Allow,
    /// Drop the traffic.
    Deny,
}

impl FirewallAction {
    /// Parse the wire form.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unknown action.
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        match text.trim() {
            "allow" => Ok(Self::Allow),
            "deny" => Ok(Self::Deny),
            other => Err(DomainError::validation(
                "action",
                format!("unknown action `{other}`"),
            )),
        }
    }

    /// The lowercase wire form.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Deny => "deny",
        }
    }
}

/// The transport protocol a rule matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FirewallProtocol {
    /// TCP.
    Tcp,
    /// UDP.
    Udp,
    /// ICMP echo traffic.
    Icmp,
    /// Any protocol.
    Any,
}

impl FirewallProtocol {
    /// Parse the wire form.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unknown protocol.
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        match text.trim() {
            "tcp" => Ok(Self::Tcp),
            "udp" => Ok(Self::Udp),
            "icmp" => Ok(Self::Icmp),
            "any" => Ok(Self::Any),
            other => Err(DomainError::validation(
                "protocol",
                format!("unknown protocol `{other}`"),
            )),
        }
    }

    /// The lowercase wire form.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Tcp => "tcp",
            Self::Udp => "udp",
            Self::Icmp => "icmp",
            Self::Any => "any",
        }
    }
}

/// An inclusive port range, or all ports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FirewallPorts {
    /// Every port.
    Any,
    /// One port.
    Single(u16),
    /// An inclusive range.
    Range {
        /// First port.
        start: u16,
        /// Last port.
        end: u16,
    },
}

impl FirewallPorts {
    /// Parse `any`, empty, `22`, or `8000-8100`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a zero, non-numeric, inverted,
    /// or out-of-range value.
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        let trimmed = text.trim();
        if trimmed.is_empty() || trimmed == "any" {
            return Ok(Self::Any);
        }
        if let Some((start, end)) = trimmed.split_once('-') {
            let start = parse_port(start)?;
            let end = parse_port(end)?;
            if start > end {
                return Err(DomainError::validation(
                    "ports",
                    "the range start is greater than the end",
                ));
            }
            return Ok(Self::Range { start, end });
        }
        Ok(Self::Single(parse_port(trimmed)?))
    }

    /// The nftables port expression, when ports are constrained.
    #[must_use]
    pub fn nft_expr(&self) -> Option<String> {
        match self {
            Self::Any => None,
            Self::Single(port) => Some(port.to_string()),
            Self::Range { start, end } => Some(format!("{start}-{end}")),
        }
    }

    /// The wire form.
    #[must_use]
    pub fn wire(&self) -> String {
        match self {
            Self::Any => "any".to_owned(),
            Self::Single(port) => port.to_string(),
            Self::Range { start, end } => format!("{start}-{end}"),
        }
    }
}

fn parse_port(text: &str) -> Result<u16, DomainError> {
    let port = text.trim().parse::<u16>().map_err(|_| {
        DomainError::validation("ports", format!("`{}` is not a port", text.trim()))
    })?;
    if port == 0 {
        return Err(DomainError::validation("ports", "port zero is not valid"));
    }
    Ok(port)
}

/// A validated source or destination match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddressMatch {
    /// An IPv4 address or CIDR.
    Ipv4(String),
    /// An IPv6 address or CIDR.
    Ipv6(String),
}

impl AddressMatch {
    /// The address or CIDR text.
    #[must_use]
    pub fn text(&self) -> &str {
        match self {
            Self::Ipv4(text) | Self::Ipv6(text) => text,
        }
    }
}

/// A validated firewall rule ready to render.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedRule {
    /// Allow or deny.
    pub action: FirewallAction,
    /// Transport protocol.
    pub protocol: FirewallProtocol,
    /// Source match, or `None` for any source.
    pub source: Option<AddressMatch>,
    /// Destination match, or `None` for any destination.
    pub destination: Option<AddressMatch>,
    /// Port constraint.
    pub ports: FirewallPorts,
}

impl ValidatedRule {
    /// Validate a wire rule.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unknown action or protocol,
    /// an invalid address, or ports on an ICMP rule.
    pub fn parse(rule: &FirewallRuleSpec) -> Result<Self, DomainError> {
        let action = FirewallAction::parse(&rule.action)?;
        let protocol = FirewallProtocol::parse(&rule.protocol)?;
        let source = parse_address_or_any(&rule.source, "source")?;
        let destination = parse_address_or_any(&rule.destination, "destination")?;
        let ports = FirewallPorts::parse(&rule.ports)?;
        if protocol == FirewallProtocol::Icmp && ports != FirewallPorts::Any {
            return Err(DomainError::validation(
                "ports",
                "an ICMP rule cannot name a port",
            ));
        }
        Ok(Self {
            action,
            protocol,
            source,
            destination,
            ports,
        })
    }
}

fn parse_address_or_any(
    text: &str,
    field: &'static str,
) -> Result<Option<AddressMatch>, DomainError> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed == "any" || trimmed == "0.0.0.0/0" {
        return Ok(None);
    }
    let (address, prefix) = match trimmed.split_once('/') {
        Some((address, prefix)) => (address, Some(prefix)),
        None => (trimmed, None),
    };
    if address.parse::<Ipv4Addr>().is_ok() {
        validate_prefix(prefix, 32, trimmed, field)?;
        return Ok(Some(AddressMatch::Ipv4(trimmed.to_owned())));
    }
    if address.parse::<Ipv6Addr>().is_ok() {
        validate_prefix(prefix, 128, trimmed, field)?;
        return Ok(Some(AddressMatch::Ipv6(trimmed.to_owned())));
    }
    Err(DomainError::validation(
        field,
        format!("`{trimmed}` is not an IP address or CIDR"),
    ))
}

fn validate_prefix(
    prefix: Option<&str>,
    maximum: u8,
    text: &str,
    field: &'static str,
) -> Result<(), DomainError> {
    let Some(prefix) = prefix else {
        return Ok(());
    };
    let prefix = prefix.parse::<u8>().map_err(|_| {
        DomainError::validation(field, format!("`{text}` has an invalid prefix length"))
    })?;
    if prefix > maximum {
        return Err(DomainError::validation(
            field,
            format!("`{text}` has a prefix length above {maximum}"),
        ));
    }
    Ok(())
}

/// A validated delegated IPv6 prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Ipv6Prefix {
    network: Ipv6Addr,
    length: u8,
}

impl Ipv6Prefix {
    /// Parse a delegated prefix no longer than `/64`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a malformed address, a missing
    /// prefix, or a prefix length above 64.
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        let (address, length) = text
            .trim()
            .split_once('/')
            .ok_or_else(|| DomainError::validation("prefix", "missing prefix length"))?;
        let address: Ipv6Addr = address
            .parse()
            .map_err(|_| DomainError::validation("prefix", "not an ipv6 address"))?;
        let length: u8 = length
            .parse()
            .map_err(|_| DomainError::validation("prefix", "invalid prefix length"))?;
        if length > 64 {
            return Err(DomainError::validation(
                "prefix",
                "a delegated prefix cannot be longer than /64",
            ));
        }
        let mask = if length == 0 {
            0
        } else {
            u128::MAX << (128 - u32::from(length))
        };
        Ok(Self {
            network: Ipv6Addr::from(u128::from(address) & mask),
            length,
        })
    }

    /// The masked network address.
    #[must_use]
    pub fn network(&self) -> Ipv6Addr {
        self.network
    }

    /// The prefix length.
    #[must_use]
    pub fn length(&self) -> u8 {
        self.length
    }

    /// The router address: the first host of the prefix.
    #[must_use]
    pub fn router(&self) -> Ipv6Addr {
        Ipv6Addr::from(u128::from(self.network) + 1)
    }

    /// Whether `address` lies inside the prefix.
    #[must_use]
    pub fn contains(&self, address: Ipv6Addr) -> bool {
        let mask = if self.length == 0 {
            0
        } else {
            u128::MAX << (128 - u32::from(self.length))
        };
        (u128::from(address) & mask) == u128::from(self.network)
    }

    /// Whether two prefixes share any address.
    #[must_use]
    pub fn overlaps(&self, other: &Self) -> bool {
        let length = self.length.min(other.length);
        let mask = if length == 0 {
            0
        } else {
            u128::MAX << (128 - u32::from(length))
        };
        (u128::from(self.network) & mask) == (u128::from(other.network) & mask)
    }

    /// The prefix in CIDR form.
    #[must_use]
    pub fn cidr(&self) -> String {
        format!("{}/{}", self.network, self.length)
    }
}

impl fmt::Display for Ipv6Prefix {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.cidr())
    }
}

/// A temporary port mapping requested for an instance.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DynamicMappingRequest {
    /// `tcp` or `udp`.
    pub protocol: String,
    /// Port exposed on the public address.
    pub public_port: u16,
    /// Port on the instance's private address.
    pub private_port: u16,
    /// Requested lifetime in seconds.
    pub ttl_seconds: u32,
    /// Optional human-readable description.
    pub description: String,
}

/// A dynamic port mapping active in the firewall.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DynamicMapping {
    /// `tcp` or `udp`.
    pub protocol: String,
    /// Port exposed on the public address.
    pub public_port: u16,
    /// Port on the instance's private address.
    pub private_port: u16,
    /// Human-readable description.
    pub description: String,
    /// Expiry in milliseconds since the Unix epoch.
    pub expires_at_unix_ms: u64,
}

/// One public port an instance's allocation opens through the node firewall.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct PublicPort {
    /// `tcp` or `udp`.
    pub protocol: String,
    /// The public port.
    pub port: u16,
}

impl PublicPort {
    /// Validate a public port's protocol and port number.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the protocol is not `tcp` or
    /// `udp`, or the port is zero.
    pub fn validate(&self) -> Result<(), DomainError> {
        match self.protocol.trim() {
            "tcp" | "udp" => {}
            other => {
                return Err(DomainError::validation(
                    "protocol",
                    format!("a public port is tcp or udp, not `{other}`"),
                ));
            }
        }
        if self.port == 0 {
            return Err(DomainError::validation(
                "port",
                "a public port must be between 1 and 65535",
            ));
        }
        Ok(())
    }
}
/// What the panel asks the node firewall to enforce for one instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceFirewallTarget {
    /// The provider's instance identifier.
    pub provider_id: String,
    /// The instance kind.
    pub kind: InstanceKind,
    /// The assigned public IPv4 address, when the instance has one.
    pub public_ip: Option<Ipv4Addr>,
    /// The assigned individual public IPv6 address, when the instance has one.
    pub public_ipv6: Option<Ipv6Addr>,
    /// The delegated public IPv6 router prefix, when the instance has one.
    pub public_ipv6_prefix: Option<Ipv6Prefix>,
    /// The instance's public ports (its allocations).
    pub public_ports: Vec<PublicPort>,
}

/// The firewall state of one instance as the agent reports it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct InstanceFirewallState {
    /// The provider's instance identifier.
    pub provider_id: String,
    /// The instance kind.
    pub kind: InstanceKind,
    /// The assigned public IPv4 address, when any.
    pub public_ip: Option<Ipv4Addr>,
    /// The assigned individual public IPv6 address, when any.
    pub public_ipv6: Option<Ipv6Addr>,
    /// The delegated public IPv6 router prefix, when any.
    pub public_ipv6_prefix: Option<Ipv6Prefix>,
    /// The instance's private network.
    pub network: PrivateNetwork,
    /// Whether filtering is enforced; false means bypass mode.
    pub enabled: bool,
    /// The configured rules.
    pub rules: Vec<FirewallRuleSpec>,
    /// Active dynamic mappings.
    pub mappings: Vec<DynamicMapping>,
    /// The forwarded public ports.
    pub public_ports: Vec<PublicPort>,
}

/// The node-level instance firewall port.
#[async_trait]
pub trait InstanceFirewallProvider: Send + Sync {
    /// Enable filtering for an instance and replace its rules.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for invalid rules or a conflicting
    /// subnet, and [`DomainError::Unavailable`] when nftables cannot be used.
    async fn apply_rules(
        &self,
        target: &InstanceFirewallTarget,
        rules: &[FirewallRuleSpec],
    ) -> Result<(), DomainError>;

    /// Put an instance in bypass mode and clear its rules and mappings.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown instance and
    /// [`DomainError::Unavailable`] when nftables cannot be used.
    async fn bypass(&self, provider_id: &str) -> Result<(), DomainError>;

    /// Read one instance's firewall state.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown instance.
    async fn state(&self, provider_id: &str) -> Result<InstanceFirewallState, DomainError>;

    /// Add or replace a dynamic mapping for an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an invalid protocol, port, or
    /// TTL, and [`DomainError::NotFound`] for an unknown instance.
    async fn add_mapping(
        &self,
        provider_id: &str,
        request: &DynamicMappingRequest,
    ) -> Result<DynamicMapping, DomainError>;

    /// Remove a dynamic mapping by protocol and public port.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the instance or mapping is absent.
    async fn remove_mapping(
        &self,
        provider_id: &str,
        protocol: &str,
        public_port: u16,
    ) -> Result<(), DomainError>;

    /// Remove an instance's firewall state when the instance is deleted.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when nftables cannot be used.
    async fn remove_instance(&self, provider_id: &str) -> Result<(), DomainError>;

    /// Find the instance whose private address is `private_ip`.
    ///
    /// # Errors
    ///
    /// Propagates firewall storage or nftables failures.
    async fn find_instance(
        &self,
        private_ip: Ipv4Addr,
    ) -> Result<Option<InstanceFirewallState>, DomainError>;
}

/// Validate a dynamic mapping request and clamp its TTL.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] for a protocol other than tcp or udp,
/// a zero port, or a zero TTL.
pub fn validate_mapping(
    request: &DynamicMappingRequest,
    now_unix_ms: u64,
) -> Result<DynamicMapping, DomainError> {
    let protocol = match request.protocol.trim() {
        "tcp" => "tcp",
        "udp" => "udp",
        other => {
            return Err(DomainError::validation(
                "protocol",
                format!("dynamic mappings are tcp or udp, not `{other}`"),
            ));
        }
    };
    if request.public_port == 0 || request.private_port == 0 {
        return Err(DomainError::validation(
            "port",
            "dynamic mapping ports must be between 1 and 65535",
        ));
    }
    if request.ttl_seconds == 0 {
        return Err(DomainError::validation("ttl", "ttl must be positive"));
    }
    let ttl = request.ttl_seconds.min(MAX_DYNAMIC_TTL_SECONDS);
    Ok(DynamicMapping {
        protocol: protocol.to_owned(),
        public_port: request.public_port,
        private_port: request.private_port,
        description: request.description.clone(),
        expires_at_unix_ms: now_unix_ms.saturating_add(u64::from(ttl) * 1_000),
    })
}

/// An in-memory deterministic firewall used by the mock agent and tests.
#[cfg(any(test, feature = "mock"))]
#[derive(Clone)]
pub struct MockInstanceFirewall {
    instances: Arc<Mutex<std::collections::BTreeMap<String, InstanceFirewallState>>>,
    clock: Arc<dyn Clock>,
}

#[cfg(any(test, feature = "mock"))]
impl Default for MockInstanceFirewall {
    fn default() -> Self {
        Self::new(Arc::new(SystemClock))
    }
}

#[cfg(any(test, feature = "mock"))]
impl MockInstanceFirewall {
    /// Build a mock firewall driven by `clock`.
    #[must_use]
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            instances: Arc::new(Mutex::new(std::collections::BTreeMap::new())),
            clock,
        }
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.clock.now().as_millisecond()).unwrap_or(0)
    }

    fn lock(
        &self,
    ) -> std::sync::MutexGuard<'_, std::collections::BTreeMap<String, InstanceFirewallState>> {
        self.instances
            .lock()
            .expect("no test panics while holding the mock firewall")
    }

    fn prune(map: &mut std::collections::BTreeMap<String, InstanceFirewallState>, now: u64) {
        for state in map.values_mut() {
            state
                .mappings
                .retain(|mapping| mapping.expires_at_unix_ms > now);
        }
    }
}

#[cfg(any(test, feature = "mock"))]
#[async_trait]
impl InstanceFirewallProvider for MockInstanceFirewall {
    async fn apply_rules(
        &self,
        target: &InstanceFirewallTarget,
        rules: &[FirewallRuleSpec],
    ) -> Result<(), DomainError> {
        let network = PrivateNetwork::for_instance(target.kind, &target.provider_id)?;
        for rule in rules {
            ValidatedRule::parse(rule)?;
        }
        for port in &target.public_ports {
            port.validate()?;
        }
        let mut map = self.lock();
        let now = self.now_ms();
        Self::prune(&mut map, now);
        if let Some(other) = map.values().find(|state| {
            state.provider_id != target.provider_id && state.network.overlaps(&network)
        }) {
            return Err(DomainError::validation(
                "provider_id",
                format!(
                    "the private subnet collides with instance `{}`",
                    other.provider_id
                ),
            ));
        }
        let existing = map.get(&target.provider_id);
        let mappings = existing.map_or_default(|state| state.mappings.clone());
        map.insert(
            target.provider_id.clone(),
            InstanceFirewallState {
                provider_id: target.provider_id.clone(),
                kind: target.kind,
                public_ip: target.public_ip,
                public_ipv6: target.public_ipv6,
                public_ipv6_prefix: target.public_ipv6_prefix,
                network,
                enabled: true,
                rules: rules.to_vec(),
                mappings,
                public_ports: target.public_ports.clone(),
            },
        );
        Ok(())
    }

    async fn bypass(&self, provider_id: &str) -> Result<(), DomainError> {
        let mut map = self.lock();
        let state = map
            .get_mut(provider_id)
            .ok_or_else(|| DomainError::not_found("instance firewall"))?;
        state.enabled = false;
        state.rules.clear();
        state.mappings.clear();
        Ok(())
    }

    async fn state(&self, provider_id: &str) -> Result<InstanceFirewallState, DomainError> {
        let mut map = self.lock();
        Self::prune(&mut map, self.now_ms());
        map.get(provider_id)
            .cloned()
            .ok_or_else(|| DomainError::not_found("instance firewall"))
    }

    async fn find_instance(
        &self,
        private_ip: Ipv4Addr,
    ) -> Result<Option<InstanceFirewallState>, DomainError> {
        let mut map = self.lock();
        Self::prune(&mut map, self.now_ms());
        Ok(map
            .values()
            .find(|state| state.network.address() == private_ip)
            .cloned())
    }

    async fn add_mapping(
        &self,
        provider_id: &str,
        request: &DynamicMappingRequest,
    ) -> Result<DynamicMapping, DomainError> {
        let now = self.now_ms();
        let mapping = validate_mapping(request, now)?;
        let mut map = self.lock();
        Self::prune(&mut map, now);
        let state = map
            .get_mut(provider_id)
            .ok_or_else(|| DomainError::not_found("instance firewall"))?;
        if !state.enabled {
            return Err(DomainError::conflict(
                "the firewall is disabled; dynamic mappings are not applied",
            ));
        }
        state.mappings.retain(|existing| {
            !(existing.protocol == mapping.protocol && existing.public_port == mapping.public_port)
        });
        state.mappings.push(mapping.clone());
        Ok(mapping)
    }

    async fn remove_mapping(
        &self,
        provider_id: &str,
        protocol: &str,
        public_port: u16,
    ) -> Result<(), DomainError> {
        let mut map = self.lock();
        let state = map
            .get_mut(provider_id)
            .ok_or_else(|| DomainError::not_found("instance firewall"))?;
        let before = state.mappings.len();
        state.mappings.retain(|mapping| {
            !(mapping.protocol == protocol && mapping.public_port == public_port)
        });
        if state.mappings.len() == before {
            return Err(DomainError::not_found("dynamic mapping"));
        }
        Ok(())
    }

    async fn remove_instance(&self, provider_id: &str) -> Result<(), DomainError> {
        self.lock().remove(provider_id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use leaf_kernel::fakes::FixedClock;

    fn rule(action: &str, protocol: &str, ports: &str) -> FirewallRuleSpec {
        FirewallRuleSpec {
            action: action.to_owned(),
            protocol: protocol.to_owned(),
            source: "0.0.0.0/0".to_owned(),
            destination: "0.0.0.0/0".to_owned(),
            ports: ports.to_owned(),
        }
    }

    #[test]
    fn each_kind_gets_its_own_base_range() {
        let vm = PrivateNetwork::for_instance(InstanceKind::Vm, "vm-1").expect("a network");
        let container =
            PrivateNetwork::for_instance(InstanceKind::Container, "ct-1").expect("a network");
        let game = PrivateNetwork::for_instance(InstanceKind::Game, "game-1").expect("a network");

        assert_eq!(vm.subnet().octets()[1], VM_BASE_OCTET);
        assert_eq!(container.subnet().octets()[1], CONTAINER_BASE_OCTET);
        assert_eq!(game.subnet().octets()[1], GAME_BASE_OCTET);
        for network in [vm, container, game] {
            assert_eq!(network.gateway().octets()[3], GATEWAY_HOST);
            assert_eq!(network.address().octets()[3], INSTANCE_HOST);
            assert!(network.cidr().ends_with("/24"));
            assert!(network.contains(network.address()));
        }
    }

    #[test]
    fn network_names_are_short_and_deterministic() {
        let first = instance_network_name("vm-1").expect("a name");
        let second = instance_network_name("vm-1").expect("a name");
        assert_eq!(first, second);
        assert!(first.starts_with("leaf-"));
        assert!(first.len() <= 15, "{first}");
        assert!(instance_network_name(" ").is_err());
    }

    #[test]
    fn derivation_is_stable_and_ids_must_not_be_blank() {
        let first = PrivateNetwork::for_instance(InstanceKind::Vm, "server-a").expect("a network");
        let second = PrivateNetwork::for_instance(InstanceKind::Vm, "server-a").expect("a network");
        assert_eq!(first, second);
        assert!(PrivateNetwork::for_instance(InstanceKind::Vm, "  ").is_err());
    }

    #[test]
    fn private_ipv6_is_derived_alongside_ipv4() {
        let vm = PrivateNetwork::for_instance(InstanceKind::Vm, "vm-1").expect("a network");
        let container =
            PrivateNetwork::for_instance(InstanceKind::Container, "ct-1").expect("a network");
        let game = PrivateNetwork::for_instance(InstanceKind::Game, "game-1").expect("a network");

        assert_eq!(vm.v6_subnet().segments()[0], 0xfd64);
        assert_eq!(container.v6_subnet().segments()[0], 0xfd65);
        assert_eq!(game.v6_subnet().segments()[0], 0xfd66);
        for network in [vm, container, game] {
            assert_eq!(
                network.v6_subnet().segments()[1],
                u16::from(network.subnet().octets()[2])
            );
            assert!(network.v6_cidr().ends_with("/64"));
            assert_eq!(network.v6_gateway().segments()[7], 1);
            assert_eq!(network.v6_address().segments()[7], 2);
            assert!(network.v6_contains(network.v6_address()));
            assert!(network.v6_contains(network.v6_gateway()));
        }
        assert!(!vm.v6_contains(container.v6_address()));
        assert!(!vm.v6_contains(game.v6_address()));
    }

    #[test]
    fn rules_are_validated_before_they_reach_nftables() {
        assert!(ValidatedRule::parse(&rule("allow", "tcp", "3389")).is_ok());
        assert!(ValidatedRule::parse(&rule("allow", "tcp", "8000-8100")).is_ok());
        assert!(ValidatedRule::parse(&rule("deny", "any", "any")).is_ok());
        assert!(ValidatedRule::parse(&rule("allow", "icmp", "22")).is_err());
        assert!(ValidatedRule::parse(&rule("allow", "tcp", "0")).is_err());
        assert!(ValidatedRule::parse(&rule("allow", "tcp", "9000-8000")).is_err());
        assert!(ValidatedRule::parse(&rule("permit", "tcp", "22")).is_err());
        assert!(ValidatedRule::parse(&rule("allow", "sctp", "22")).is_err());
        let mut bad_source = rule("allow", "tcp", "22");
        bad_source.source = "not-an-address".to_owned();
        assert!(ValidatedRule::parse(&bad_source).is_err());
    }

    #[test]
    fn rules_accept_ipv6_addresses_and_classify_the_family() {
        let mut v6 = rule("allow", "tcp", "443");
        v6.source = "2001:db8::/32".to_owned();
        let validated = ValidatedRule::parse(&v6).expect("ipv6 rule");
        assert_eq!(
            validated.source,
            Some(AddressMatch::Ipv6("2001:db8::/32".to_owned()))
        );

        let mut v4 = rule("allow", "tcp", "443");
        v4.source = "198.51.100.0/24".to_owned();
        let validated = ValidatedRule::parse(&v4).expect("ipv4 rule");
        assert_eq!(
            validated.source,
            Some(AddressMatch::Ipv4("198.51.100.0/24".to_owned()))
        );

        let mut too_long = rule("allow", "tcp", "443");
        too_long.source = "2001:db8::/129".to_owned();
        assert!(ValidatedRule::parse(&too_long).is_err());
    }

    #[test]
    fn ipv6_prefix_parses_masks_and_validates() {
        let prefix = Ipv6Prefix::parse("2001:db8:1:2::1/64").expect("prefix");
        assert_eq!(
            prefix.network(),
            "2001:db8:1:2::".parse::<Ipv6Addr>().expect("v6")
        );
        assert_eq!(prefix.length(), 64);
        assert_eq!(
            prefix.router(),
            "2001:db8:1:2::1".parse::<Ipv6Addr>().expect("v6")
        );
        assert!(prefix.contains("2001:db8:1:2::99".parse().expect("v6")));
        assert!(!prefix.contains("2001:db8:1:3::1".parse().expect("v6")));
        assert!(Ipv6Prefix::parse("2001:db8::/65").is_err());
        assert!(Ipv6Prefix::parse("not-a-prefix").is_err());
        assert!(Ipv6Prefix::parse("2001:db8::").is_err());
    }

    #[test]
    fn dynamic_mapping_ttl_is_clamped() {
        let mapping = validate_mapping(
            &DynamicMappingRequest {
                protocol: "tcp".to_owned(),
                public_port: 25565,
                private_port: 25565,
                ttl_seconds: MAX_DYNAMIC_TTL_SECONDS + 100,
                description: "minecraft".to_owned(),
            },
            1_000,
        )
        .expect("a valid mapping");
        assert_eq!(
            mapping.expires_at_unix_ms,
            1_000 + u64::from(MAX_DYNAMIC_TTL_SECONDS) * 1_000
        );
        assert!(
            validate_mapping(
                &DynamicMappingRequest {
                    protocol: "icmp".to_owned(),
                    public_port: 1,
                    private_port: 1,
                    ttl_seconds: 10,
                    description: String::new(),
                },
                0
            )
            .is_err()
        );
    }

    #[tokio::test]
    async fn mock_applies_rules_bypasses_and_expires_mappings() {
        let clock = Arc::new(FixedClock::new(
            "2026-12-20T10:00:00Z".parse().expect("a timestamp"),
        ));
        let firewall = MockInstanceFirewall::new(clock.clone());
        let target = InstanceFirewallTarget {
            provider_id: "vm-1".to_owned(),
            kind: InstanceKind::Vm,
            public_ip: Some(Ipv4Addr::new(203, 0, 113, 10)),
            public_ipv6: Some("2001:db8::10".parse().expect("v6")),
            public_ipv6_prefix: Some(Ipv6Prefix::parse("2001:db8:1:2::/64").expect("prefix")),
            public_ports: Vec::new(),
        };
        firewall
            .apply_rules(&target, &[rule("allow", "tcp", "3389")])
            .await
            .expect("rules apply");

        let mapping = firewall
            .add_mapping(
                "vm-1",
                &DynamicMappingRequest {
                    protocol: "udp".to_owned(),
                    public_port: 51820,
                    private_port: 51820,
                    ttl_seconds: 10,
                    description: String::new(),
                },
            )
            .await
            .expect("a mapping");
        assert_eq!(mapping.public_port, 51820);

        let state = firewall.state("vm-1").await.expect("state");
        assert!(state.enabled);
        assert_eq!(state.rules.len(), 1);
        assert_eq!(state.mappings.len(), 1);
        assert_eq!(state.public_ipv6, target.public_ipv6);
        assert_eq!(state.public_ipv6_prefix, target.public_ipv6_prefix);

        firewall.bypass("vm-1").await.expect("bypass");
        let state = firewall.state("vm-1").await.expect("state");
        assert!(!state.enabled);
        assert_eq!(state.rules, Vec::new());
        assert_eq!(state.mappings, Vec::new());
    }

    #[tokio::test]
    async fn mock_firewall_reports_public_ports_and_refuses_an_invalid_one() {
        let firewall = MockInstanceFirewall::default();
        let target = InstanceFirewallTarget {
            provider_id: "game-1".to_owned(),
            kind: InstanceKind::Game,
            public_ip: Some(Ipv4Addr::new(203, 0, 113, 20)),
            public_ipv6: None,
            public_ipv6_prefix: None,
            public_ports: vec![PublicPort {
                protocol: "tcp".to_owned(),
                port: 25565,
            }],
        };
        firewall
            .apply_rules(&target, &[])
            .await
            .expect("rules apply");
        let state = firewall.state("game-1").await.expect("state");
        assert_eq!(state.public_ports, target.public_ports);

        let invalid = InstanceFirewallTarget {
            public_ports: vec![PublicPort {
                protocol: "sctp".to_owned(),
                port: 25565,
            }],
            ..target
        };
        assert!(firewall.apply_rules(&invalid, &[]).await.is_err());
    }
}
