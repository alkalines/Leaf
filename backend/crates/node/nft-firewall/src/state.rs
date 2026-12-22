//! Validated firewall state shared by the renderer and the manager.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, Ipv6Addr};

use agent_core::firewall::{
    DynamicMapping, DynamicMappingRequest, InstanceFirewallState, InstanceFirewallTarget,
    Ipv6Prefix, PrivateNetwork, PublicPort, ValidatedRule, validate_mapping,
};
use agent_core::kind::InstanceKind;
use agent_core::network::FirewallRuleSpec;
use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// One instance's firewall entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceEntry {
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
    /// The private network derived for this instance.
    pub network: PrivateNetwork,
    /// Whether filtering is enforced; false means bypass.
    pub enabled: bool,
    /// The configured rules.
    pub rules: Vec<FirewallRuleSpec>,
    /// Active dynamic mappings.
    pub mappings: Vec<DynamicMapping>,
    /// The forwarded public ports.
    #[serde(default)]
    pub public_ports: Vec<PublicPort>,
}

impl InstanceEntry {
    /// Convert to the port-level state the agent reports.
    #[must_use]
    pub fn to_state(&self) -> InstanceFirewallState {
        InstanceFirewallState {
            provider_id: self.provider_id.clone(),
            kind: self.kind,
            public_ip: self.public_ip,
            public_ipv6: self.public_ipv6,
            public_ipv6_prefix: self.public_ipv6_prefix,
            network: self.network,
            enabled: self.enabled,
            rules: self.rules.clone(),
            mappings: self.mappings.clone(),
            public_ports: self.public_ports.clone(),
        }
    }
}

/// The complete firewall state of one node.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirewallState {
    /// Instances keyed by provider id.
    pub instances: BTreeMap<String, InstanceEntry>,
}

impl FirewallState {
    /// Build an empty state.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Validate an instance target and its rules, returning the entry to store.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the public address is unusable,
    /// a rule is invalid, or the derived subnet collides with another instance.
    pub fn entry_for(
        &self,
        target: &InstanceFirewallTarget,
        rules: &[FirewallRuleSpec],
    ) -> Result<InstanceEntry, DomainError> {
        let network = PrivateNetwork::for_instance(target.kind, &target.provider_id)?;
        if let Some(public_ip) = target.public_ip {
            validate_public_ip(public_ip, &network)?;
        }
        if let Some(public_ipv6) = target.public_ipv6 {
            validate_public_ipv6(public_ipv6, &network)?;
        }
        if let Some(prefix) = target.public_ipv6_prefix {
            validate_public_prefix(&prefix, &network)?;
        }
        for rule in rules {
            ValidatedRule::parse(rule)?;
        }
        let public_ports = validated_public_ports(&target.public_ports)?;
        if let Some(other) = self.instances.values().find(|entry| {
            entry.provider_id != target.provider_id && entry.network.overlaps(&network)
        }) {
            return Err(DomainError::validation(
                "provider_id",
                format!(
                    "the private subnet {} collides with instance `{}`",
                    network.cidr(),
                    other.provider_id
                ),
            ));
        }
        Ok(InstanceEntry {
            provider_id: target.provider_id.clone(),
            kind: target.kind,
            public_ip: target.public_ip,
            public_ipv6: target.public_ipv6,
            public_ipv6_prefix: target.public_ipv6_prefix,
            network,
            enabled: true,
            rules: rules.to_vec(),
            mappings: Vec::new(),
            public_ports,
        })
    }

    /// Replace an instance entry with an enabled, rule-bearing entry.
    ///
    /// Existing dynamic mappings are preserved across a rule replacement.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the entry or rules are invalid.
    pub fn set_rules(
        &mut self,
        target: &InstanceFirewallTarget,
        rules: &[FirewallRuleSpec],
    ) -> Result<(), DomainError> {
        let mut entry = self.entry_for(target, rules)?;
        if let Some(existing) = self.instances.get(&target.provider_id) {
            entry.mappings.clone_from(&existing.mappings);
        }
        self.instances.insert(target.provider_id.clone(), entry);
        Ok(())
    }

    /// Put an instance in bypass mode and clear its rules and mappings.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the instance is unknown.
    pub fn bypass(&mut self, provider_id: &str) -> Result<(), DomainError> {
        let entry = self
            .instances
            .get_mut(provider_id)
            .ok_or_else(|| DomainError::not_found("instance firewall"))?;
        entry.enabled = false;
        entry.rules.clear();
        entry.mappings.clear();
        Ok(())
    }

    /// Add or replace a dynamic mapping.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown instance,
    /// [`DomainError::Conflict`] when the firewall is bypassed, and
    /// [`DomainError::Validation`] for an invalid mapping or missing public IP.
    pub fn add_mapping(
        &mut self,
        provider_id: &str,
        request: &DynamicMappingRequest,
        now_unix_ms: u64,
    ) -> Result<DynamicMapping, DomainError> {
        let mapping = validate_mapping(request, now_unix_ms)?;
        let entry = self
            .instances
            .get_mut(provider_id)
            .ok_or_else(|| DomainError::not_found("instance firewall"))?;
        if !entry.enabled {
            return Err(DomainError::conflict(
                "the firewall is disabled; dynamic mappings are not applied",
            ));
        }
        if entry.public_ip.is_none() {
            return Err(DomainError::validation(
                "public_ip",
                "the instance has no public address for a dynamic mapping",
            ));
        }
        entry.mappings.retain(|existing| {
            !(existing.protocol == mapping.protocol && existing.public_port == mapping.public_port)
        });
        entry.mappings.push(mapping.clone());
        Ok(mapping)
    }

    /// Remove a dynamic mapping by protocol and public port.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the instance or mapping is absent.
    pub fn remove_mapping(
        &mut self,
        provider_id: &str,
        protocol: &str,
        public_port: u16,
    ) -> Result<(), DomainError> {
        let entry = self
            .instances
            .get_mut(provider_id)
            .ok_or_else(|| DomainError::not_found("instance firewall"))?;
        let before = entry.mappings.len();
        entry.mappings.retain(|mapping| {
            !(mapping.protocol == protocol && mapping.public_port == public_port)
        });
        if entry.mappings.len() == before {
            return Err(DomainError::not_found("dynamic mapping"));
        }
        Ok(())
    }

    /// Remove expired mappings from every instance.
    ///
    /// Returns whether anything changed.
    pub fn prune_expired(&mut self, now_unix_ms: u64) -> bool {
        let mut changed = false;
        for entry in self.instances.values_mut() {
            let before = entry.mappings.len();
            entry
                .mappings
                .retain(|mapping| mapping.expires_at_unix_ms > now_unix_ms);
            changed |= entry.mappings.len() != before;
        }
        changed
    }

    /// Remove an instance entry.
    pub fn remove_instance(&mut self, provider_id: &str) -> bool {
        self.instances.remove(provider_id).is_some()
    }

    /// Find the instance that owns a private address.
    #[must_use]
    pub fn instance_for_private_address(&self, address: Ipv4Addr) -> Option<&InstanceEntry> {
        self.instances
            .values()
            .find(|entry| entry.network.address() == address)
    }
}

/// Validate public ports, normalize their protocol and drop duplicates.
fn validated_public_ports(ports: &[PublicPort]) -> Result<Vec<PublicPort>, DomainError> {
    let mut normalized: Vec<PublicPort> = Vec::with_capacity(ports.len());
    for port in ports {
        port.validate()?;
        let candidate = PublicPort {
            protocol: port.protocol.trim().to_lowercase(),
            port: port.port,
        };
        if !normalized.iter().any(|existing| {
            existing.protocol == candidate.protocol && existing.port == candidate.port
        }) {
            normalized.push(candidate);
        }
    }
    Ok(normalized)
}

/// Reject addresses that cannot act as a public mapping target.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] for an unspecified, loopback,
/// multicast, or instance-private address.
pub fn validate_public_ip(
    public_ip: Ipv4Addr,
    network: &PrivateNetwork,
) -> Result<(), DomainError> {
    if public_ip.is_unspecified() || public_ip.is_loopback() || public_ip.is_multicast() {
        return Err(DomainError::validation(
            "public_ip",
            format!("{public_ip} cannot be used as a public address"),
        ));
    }
    if network.contains(public_ip) {
        return Err(DomainError::validation(
            "public_ip",
            format!(
                "{public_ip} lies inside the instance private subnet {}",
                network.cidr()
            ),
        ));
    }
    if is_instance_private_range(public_ip) {
        return Err(DomainError::validation(
            "public_ip",
            format!("{public_ip} lies inside an instance private range"),
        ));
    }
    Ok(())
}

/// Reject IPv6 addresses that cannot act as a public mapping target.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] for an unspecified, loopback,
/// multicast, link-local, or unique-local address, or one inside the instance
/// private IPv6 subnet.
pub fn validate_public_ipv6(
    public_ipv6: Ipv6Addr,
    network: &PrivateNetwork,
) -> Result<(), DomainError> {
    let segments = public_ipv6.segments();
    let invalid = public_ipv6.is_unspecified()
        || public_ipv6.is_loopback()
        || public_ipv6.is_multicast()
        || (segments[0] & 0xffc0) == 0xfe80
        || (segments[0] & 0xfe00) == 0xfc00
        || network.v6_contains(public_ipv6);
    if invalid {
        return Err(DomainError::validation(
            "public_ipv6",
            format!("{public_ipv6} cannot be used as a public ipv6 address"),
        ));
    }
    Ok(())
}

/// Reject IPv6 prefixes that cannot act as a delegated public prefix.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] for an unspecified, loopback,
/// multicast, link-local, or unique-local prefix, or one overlapping the
/// instance private IPv6 subnet.
pub fn validate_public_prefix(
    prefix: &Ipv6Prefix,
    network: &PrivateNetwork,
) -> Result<(), DomainError> {
    let private_prefix = Ipv6Prefix::parse(&network.v6_cidr())?;
    let segments = prefix.network().segments();
    let invalid = prefix.network().is_unspecified()
        || prefix.network().is_loopback()
        || prefix.network().is_multicast()
        || (segments[0] & 0xffc0) == 0xfe80
        || (segments[0] & 0xfe00) == 0xfc00
        || prefix.overlaps(&private_prefix);
    if invalid {
        return Err(DomainError::validation(
            "public_ipv6_prefix",
            format!("{prefix} cannot be used as a public ipv6 prefix"),
        ));
    }
    Ok(())
}

fn is_instance_private_range(address: Ipv4Addr) -> bool {
    let octets = address.octets();
    octets[0] == 10 && (100..=102).contains(&octets[1])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(action: &str, protocol: &str, ports: &str) -> FirewallRuleSpec {
        FirewallRuleSpec {
            action: action.to_owned(),
            protocol: protocol.to_owned(),
            source: "0.0.0.0/0".to_owned(),
            destination: "0.0.0.0/0".to_owned(),
            ports: ports.to_owned(),
        }
    }

    fn target(
        provider_id: &str,
        kind: InstanceKind,
        public_ip: Option<Ipv4Addr>,
    ) -> InstanceFirewallTarget {
        InstanceFirewallTarget {
            provider_id: provider_id.to_owned(),
            kind,
            public_ip,
            public_ipv6: None,
            public_ipv6_prefix: None,
            public_ports: Vec::new(),
        }
    }

    fn target_v6(
        provider_id: &str,
        kind: InstanceKind,
        public_ipv6: Option<Ipv6Addr>,
        public_ipv6_prefix: Option<Ipv6Prefix>,
    ) -> InstanceFirewallTarget {
        InstanceFirewallTarget {
            provider_id: provider_id.to_owned(),
            kind,
            public_ip: None,
            public_ipv6,
            public_ipv6_prefix,
            public_ports: Vec::new(),
        }
    }

    #[test]
    fn entries_validate_addresses_and_rules() {
        let mut state = FirewallState::new();
        let vm = target(
            "vm-1",
            InstanceKind::Vm,
            Some(Ipv4Addr::new(203, 0, 113, 10)),
        );
        state
            .set_rules(&vm, &[rule("allow", "tcp", "3389")])
            .expect("a valid entry");
        assert_eq!(state.instances.len(), 1);
        assert!(
            state
                .set_rules(
                    &target("vm-2", InstanceKind::Vm, Some(Ipv4Addr::LOCALHOST)),
                    &[]
                )
                .is_err()
        );
        assert!(
            state
                .set_rules(
                    &target("vm-3", InstanceKind::Vm, Some(Ipv4Addr::new(10, 100, 1, 2))),
                    &[]
                )
                .is_err()
        );
        assert!(
            state
                .set_rules(
                    &target("vm-4", InstanceKind::Vm, None),
                    &[rule("allow", "icmp", "22")]
                )
                .is_err()
        );
    }

    #[test]
    fn colliding_subnets_are_refused() {
        let mut state = FirewallState::new();
        let first = target("server-a", InstanceKind::Vm, None);
        let network =
            PrivateNetwork::for_instance(InstanceKind::Vm, "server-a").expect("a network");
        state.set_rules(&first, &[]).expect("first");
        // Find an id that hashes to the same third octet.
        let colliding = (0..10_000)
            .map(|index| format!("server-{index}"))
            .find(|id| {
                PrivateNetwork::for_instance(InstanceKind::Vm, id)
                    .is_ok_and(|candidate| candidate == network)
            })
            .expect("a colliding id");
        let error = state
            .set_rules(&target(&colliding, InstanceKind::Vm, None), &[])
            .expect_err("collision refused");
        assert!(error.to_string().contains("collides"), "{error}");
    }

    #[test]
    fn mappings_require_an_enabled_firewall_and_a_public_address() {
        let mut state = FirewallState::new();
        let request = DynamicMappingRequest {
            protocol: "tcp".to_owned(),
            public_port: 25565,
            private_port: 25565,
            ttl_seconds: 60,
            description: "minecraft".to_owned(),
        };
        let no_public = target("game-1", InstanceKind::Game, None);
        state.set_rules(&no_public, &[]).expect("entry");
        assert!(state.add_mapping("game-1", &request, 0).is_err());

        let with_public = target(
            "game-2",
            InstanceKind::Game,
            Some(Ipv4Addr::new(203, 0, 113, 20)),
        );
        state.set_rules(&with_public, &[]).expect("entry");
        state
            .add_mapping("game-2", &request, 1_000)
            .expect("mapping");
        assert!(state.prune_expired(61_001));
        assert_eq!(state.instances["game-2"].mappings, Vec::new());
        state
            .add_mapping("game-2", &request, 2_000)
            .expect("mapping");
        state.bypass("game-2").expect("bypass");
        assert!(state.add_mapping("game-2", &request, 3_000).is_err());
    }

    #[test]
    fn ipv6_public_addresses_and_prefixes_are_validated() {
        let mut state = FirewallState::new();
        let vm = target_v6(
            "vm-1",
            InstanceKind::Vm,
            Some("2001:db8::10".parse().expect("v6")),
            Some(Ipv6Prefix::parse("2001:db8:1:2::/64").expect("prefix")),
        );
        state.set_rules(&vm, &[]).expect("a valid entry");
        let reported = state.instances["vm-1"].to_state();
        assert_eq!(reported.public_ipv6, vm.public_ipv6);
        assert_eq!(reported.public_ipv6_prefix, vm.public_ipv6_prefix);

        let network = PrivateNetwork::for_instance(InstanceKind::Vm, "vm-2").expect("network");
        for public in [
            "::1".parse().expect("loopback"),
            "fe80::1".parse().expect("link-local"),
            "fd00::5".parse().expect("unique local"),
            network.v6_address(),
        ] {
            let error = state
                .set_rules(
                    &target_v6("vm-2", InstanceKind::Vm, Some(public), None),
                    &[],
                )
                .expect_err("refused public ipv6");
            assert!(error.to_string().contains("public_ipv6"), "{error}");
        }
        let overlapping = Ipv6Prefix::parse(&network.v6_cidr()).expect("prefix");
        assert!(
            state
                .set_rules(
                    &target_v6("vm-2", InstanceKind::Vm, None, Some(overlapping)),
                    &[],
                )
                .is_err()
        );
        assert!(
            state
                .set_rules(
                    &target_v6(
                        "vm-2",
                        InstanceKind::Vm,
                        None,
                        Some(Ipv6Prefix::parse("fd00::/64").expect("prefix"))
                    ),
                    &[],
                )
                .is_err()
        );
    }

    #[test]
    fn public_ports_are_validated_and_reported_in_the_state() {
        let mut state = FirewallState::new();
        let mut game = target(
            "game-1",
            InstanceKind::Game,
            Some(Ipv4Addr::new(203, 0, 113, 20)),
        );
        game.public_ports = vec![agent_core::firewall::PublicPort {
            protocol: "tcp".to_owned(),
            port: 25565,
        }];
        state.set_rules(&game, &[]).expect("entry");
        assert_eq!(
            state.instances["game-1"].to_state().public_ports,
            game.public_ports
        );

        game.public_ports = vec![agent_core::firewall::PublicPort {
            protocol: "icmp".to_owned(),
            port: 25565,
        }];
        assert!(state.set_rules(&game, &[]).is_err());
    }
}
