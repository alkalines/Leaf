//! Render the firewall state as one atomic nftables script.

use std::fmt::Write as _;
use std::net::{Ipv4Addr, Ipv6Addr};

use agent_core::firewall::{
    AddressMatch, FirewallAction, FirewallPorts, FirewallProtocol, ValidatedRule,
};

use crate::state::{FirewallState, InstanceEntry};

/// The table name the firewall owns.
pub const TABLE: &str = "inet leaf";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Family {
    V4,
    V6,
}

/// Render `state` as an nftables script that replaces the owned table.
///
/// # Errors
///
/// Returns [`leaf_kernel::error::DomainError::Validation`] when an instance
/// carries an invalid interface name or a rule fails validation.
pub fn render(
    state: &FirewallState,
    uplink: &str,
) -> Result<String, leaf_kernel::error::DomainError> {
    validate_uplink(uplink)?;
    let mut script = String::new();
    writeln!(script, "table {TABLE}").expect("writing to a string");
    writeln!(script, "delete table {TABLE}").expect("writing to a string");
    writeln!(script, "table {TABLE} {{").expect("writing to a string");
    writeln!(script, "  chain prerouting {{").expect("writing to a string");
    writeln!(
        script,
        "    type nat hook prerouting priority dstnat; policy accept;"
    )
    .expect("writing to a string");
    for entry in state.instances.values() {
        render_prerouting(&mut script, entry);
        render_prerouting_v6(&mut script, entry);
    }
    writeln!(script, "  }}").expect("writing to a string");
    writeln!(script, "  chain postrouting {{").expect("writing to a string");
    writeln!(
        script,
        "    type nat hook postrouting priority srcnat; policy accept;"
    )
    .expect("writing to a string");
    for entry in state.instances.values() {
        render_postrouting(&mut script, entry, uplink);
        render_postrouting_v6(&mut script, entry, uplink);
    }
    writeln!(script, "  }}").expect("writing to a string");
    writeln!(script, "  chain forward {{").expect("writing to a string");
    writeln!(
        script,
        "    type filter hook forward priority filter; policy accept;"
    )
    .expect("writing to a string");
    if let Some(subnets) = instance_subnet_set(state) {
        writeln!(script, "    ip saddr {subnets} ip daddr {subnets} drop")
            .expect("writing to a string");
    }
    if let Some(subnets) = instance_subnet_set_v6(state) {
        writeln!(script, "    ip6 saddr {subnets} ip6 daddr {subnets} drop")
            .expect("writing to a string");
    }
    writeln!(script, "    ct state established,related accept").expect("writing to a string");
    for entry in state.instances.values() {
        render_forward(&mut script, entry);
        render_forward_v6(&mut script, entry);
    }
    writeln!(script, "  }}").expect("writing to a string");
    writeln!(script, "  chain input {{").expect("writing to a string");
    writeln!(
        script,
        "    type filter hook input priority filter; policy accept;"
    )
    .expect("writing to a string");
    writeln!(script, "    ct state established,related accept").expect("writing to a string");
    writeln!(script, "    iif lo accept").expect("writing to a string");
    for entry in state.instances.values() {
        render_input_gateway(&mut script, entry);
        render_input_gateway_v6(&mut script, entry);
    }
    if let Some(subnets) = instance_subnet_set(state) {
        writeln!(script, "    ip saddr {subnets} ct state new drop").expect("writing to a string");
    }
    if let Some(subnets) = instance_subnet_set_v6(state) {
        writeln!(script, "    ip6 saddr {subnets} ct state new drop").expect("writing to a string");
    }
    for entry in state.instances.values() {
        if let Some(public_ip) = entry.public_ip {
            writeln!(script, "    ip daddr {public_ip} ct state new drop")
                .expect("writing to a string");
        }
        if let Some(public_ipv6) = entry.public_ipv6 {
            writeln!(script, "    ip6 daddr {public_ipv6} ct state new drop")
                .expect("writing to a string");
        }
        if let Some(prefix) = entry.public_ipv6_prefix {
            writeln!(script, "    ip6 daddr {} ct state new drop", prefix.cidr())
                .expect("writing to a string");
        }
    }
    writeln!(script, "  }}").expect("writing to a string");
    writeln!(script, "}}").expect("writing to a string");
    Ok(script)
}

fn instance_subnet_set(state: &FirewallState) -> Option<String> {
    let subnets: Vec<String> = state
        .instances
        .values()
        .map(|entry| entry.network.cidr())
        .collect();
    if subnets.is_empty() {
        return None;
    }
    Some(format!("{{ {} }}", subnets.join(", ")))
}

fn instance_subnet_set_v6(state: &FirewallState) -> Option<String> {
    let subnets: Vec<String> = state
        .instances
        .values()
        .map(|entry| entry.network.v6_cidr())
        .collect();
    if subnets.is_empty() {
        return None;
    }
    Some(format!("{{ {} }}", subnets.join(", ")))
}

fn validate_uplink(uplink: &str) -> Result<(), leaf_kernel::error::DomainError> {
    let valid = !uplink.is_empty()
        && uplink.len() <= 15
        && uplink.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_' | '@')
        });
    if valid {
        Ok(())
    } else {
        Err(leaf_kernel::error::DomainError::validation(
            "uplink",
            format!("`{uplink}` is not a valid interface name"),
        ))
    }
}

fn render_input_gateway(script: &mut String, entry: &InstanceEntry) {
    let subnet = entry.network.cidr();
    let gateway = entry.network.gateway();
    writeln!(
        script,
        "    ip saddr {subnet} ip daddr {gateway} udp dport 67 accept"
    )
    .expect("writing to a string");
    writeln!(
        script,
        "    ip saddr {subnet} ip daddr {gateway} udp dport 53 accept"
    )
    .expect("writing to a string");
    writeln!(
        script,
        "    ip saddr {subnet} ip daddr {gateway} tcp dport 53 accept"
    )
    .expect("writing to a string");
}

fn render_input_gateway_v6(script: &mut String, entry: &InstanceEntry) {
    let subnet = entry.network.v6_cidr();
    let gateway = entry.network.v6_gateway();
    writeln!(
        script,
        "    ip6 saddr {subnet} ip6 daddr {gateway} udp dport 547 accept"
    )
    .expect("writing to a string");
    writeln!(
        script,
        "    ip6 saddr {subnet} ip6 daddr {gateway} udp dport 53 accept"
    )
    .expect("writing to a string");
    writeln!(
        script,
        "    ip6 saddr {subnet} ip6 daddr {gateway} tcp dport 53 accept"
    )
    .expect("writing to a string");
    writeln!(
        script,
        "    ip6 saddr {subnet} icmpv6 type {{ nd-neighbor-solicit, nd-neighbor-advert, nd-router-solicit, nd-router-advert }} accept"
    )
    .expect("writing to a string");
}

fn render_prerouting(script: &mut String, entry: &InstanceEntry) {
    let Some(public_ip) = entry.public_ip else {
        return;
    };
    let private_ip = entry.network.address();
    if !entry.enabled {
        writeln!(script, "    ip daddr {public_ip} dnat ip to {private_ip}")
            .expect("writing to a string");
        return;
    }
    for rule in &entry.rules {
        let Ok(validated) = ValidatedRule::parse(rule) else {
            continue;
        };
        if validated.action != FirewallAction::Allow || !rule_matches(&validated, Family::V4) {
            continue;
        }
        render_dnat(script, public_ip, private_ip, &validated);
    }
    for port in &entry.public_ports {
        writeln!(
            script,
            "    ip daddr {public_ip} meta l4proto {} th dport {} dnat ip to {private_ip}:{}",
            port.protocol, port.port, port.port
        )
        .expect("writing to a string");
    }
    for mapping in &entry.mappings {
        let protocol = mapping.protocol.as_str();
        let public_port = mapping.public_port;
        let private_port = mapping.private_port;
        writeln!(
            script,
            "    ip daddr {public_ip} meta l4proto {protocol} th dport {public_port} dnat ip to {private_ip}:{private_port}"
        )
        .expect("writing to a string");
    }
}

fn render_prerouting_v6(script: &mut String, entry: &InstanceEntry) {
    let private_ip = entry.network.v6_address();
    if let Some(public_ipv6) = entry.public_ipv6 {
        if entry.enabled {
            for rule in &entry.rules {
                let Ok(validated) = ValidatedRule::parse(rule) else {
                    continue;
                };
                if validated.action != FirewallAction::Allow
                    || !rule_matches(&validated, Family::V6)
                {
                    continue;
                }
                render_dnat_v6(script, public_ipv6, private_ip, &validated);
            }
        } else {
            writeln!(
                script,
                "    ip6 daddr {public_ipv6} dnat ip6 to {private_ip}"
            )
            .expect("writing to a string");
        }
    }
    if let Some(prefix) = entry.public_ipv6_prefix {
        writeln!(
            script,
            "    ip6 daddr {} dnat ip6 to {private_ip}",
            prefix.cidr()
        )
        .expect("writing to a string");
    }
}

fn rule_matches(rule: &ValidatedRule, family: Family) -> bool {
    let source_matches = match &rule.source {
        None => true,
        Some(AddressMatch::Ipv4(_)) => family == Family::V4,
        Some(AddressMatch::Ipv6(_)) => family == Family::V6,
    };
    let destination_matches = match &rule.destination {
        None => true,
        Some(AddressMatch::Ipv4(_)) => family == Family::V4,
        Some(AddressMatch::Ipv6(_)) => family == Family::V6,
    };
    source_matches && destination_matches
}

fn protocol_clause(protocol: FirewallProtocol, ports: FirewallPorts) -> String {
    match protocol {
        FirewallProtocol::Any if ports != FirewallPorts::Any => {
            " meta l4proto { tcp, udp }".to_owned()
        }
        FirewallProtocol::Any => String::new(),
        FirewallProtocol::Icmp => " meta l4proto icmp".to_owned(),
        FirewallProtocol::Tcp => " meta l4proto tcp".to_owned(),
        FirewallProtocol::Udp => " meta l4proto udp".to_owned(),
    }
}

fn protocol_clause_v6(protocol: FirewallProtocol, ports: FirewallPorts) -> String {
    match protocol {
        FirewallProtocol::Any if ports != FirewallPorts::Any => {
            " meta l4proto { tcp, udp }".to_owned()
        }
        FirewallProtocol::Any => String::new(),
        FirewallProtocol::Icmp => " meta l4proto icmpv6".to_owned(),
        FirewallProtocol::Tcp => " meta l4proto tcp".to_owned(),
        FirewallProtocol::Udp => " meta l4proto udp".to_owned(),
    }
}

fn render_dnat(
    script: &mut String,
    public_ip: Ipv4Addr,
    private_ip: Ipv4Addr,
    rule: &ValidatedRule,
) {
    let mut line = format!("    ip daddr {public_ip}");
    line.push_str(&protocol_clause(rule.protocol, rule.ports));
    if let Some(ports) = rule.ports.nft_expr() {
        write!(line, " th dport {ports}").expect("writing to a string");
    }
    write!(line, " dnat ip to {private_ip}").expect("writing to a string");
    if let Some(ports) = rule.ports.nft_expr() {
        write!(line, ":{ports}").expect("writing to a string");
    }
    writeln!(script, "{line}").expect("writing to a string");
}

fn render_dnat_v6(
    script: &mut String,
    public_ipv6: Ipv6Addr,
    private_ip: Ipv6Addr,
    rule: &ValidatedRule,
) {
    let mut line = format!("    ip6 daddr {public_ipv6}");
    line.push_str(&protocol_clause_v6(rule.protocol, rule.ports));
    if let Some(ports) = rule.ports.nft_expr() {
        write!(line, " th dport {ports}").expect("writing to a string");
        write!(line, " dnat ip6 to [{private_ip}]:{ports}").expect("writing to a string");
    } else {
        write!(line, " dnat ip6 to {private_ip}").expect("writing to a string");
    }
    writeln!(script, "{line}").expect("writing to a string");
}

fn render_postrouting(script: &mut String, entry: &InstanceEntry, uplink: &str) {
    let Some(public_ip) = entry.public_ip else {
        return;
    };
    writeln!(
        script,
        "    ip saddr {} oifname \"{uplink}\" snat ip to {public_ip}",
        entry.network.cidr()
    )
    .expect("writing to a string");
}

fn render_postrouting_v6(script: &mut String, entry: &InstanceEntry, uplink: &str) {
    let public = entry
        .public_ipv6
        .or_else(|| entry.public_ipv6_prefix.map(|prefix| prefix.router()));
    if let Some(public) = public {
        writeln!(
            script,
            "    ip6 saddr {} oifname \"{uplink}\" snat ip6 to {public}",
            entry.network.v6_cidr()
        )
        .expect("writing to a string");
    }
    if let Some(prefix) = entry.public_ipv6_prefix {
        writeln!(
            script,
            "    ip6 saddr {} oifname \"{uplink}\" accept",
            prefix.cidr()
        )
        .expect("writing to a string");
    }
}

fn render_forward(script: &mut String, entry: &InstanceEntry) {
    let subnet = entry.network.cidr();
    let private_ip = entry.network.address();
    if !entry.enabled {
        writeln!(script, "    ip saddr {subnet} accept").expect("writing to a string");
        writeln!(script, "    ip daddr {subnet} accept").expect("writing to a string");
        return;
    }
    writeln!(script, "    ip saddr {subnet} accept").expect("writing to a string");
    let mut validated = Vec::new();
    for rule in &entry.rules {
        if let Ok(rule) = ValidatedRule::parse(rule)
            && rule_matches(&rule, Family::V4)
        {
            validated.push(rule);
        }
    }
    // Deny rules are emitted before allow rules so a deny always wins.
    validated.sort_by_key(|rule| match rule.action {
        FirewallAction::Deny => 0_u8,
        FirewallAction::Allow => 1_u8,
    });
    for rule in &validated {
        render_forward_rule(script, private_ip, rule);
    }
    for mapping in &entry.mappings {
        writeln!(
            script,
            "    ip daddr {private_ip} meta l4proto {} th dport {} accept",
            mapping.protocol, mapping.public_port
        )
        .expect("writing to a string");
    }
    for port in &entry.public_ports {
        writeln!(
            script,
            "    ip daddr {private_ip} meta l4proto {} th dport {} accept",
            port.protocol, port.port
        )
        .expect("writing to a string");
    }
    writeln!(script, "    ip daddr {subnet} drop").expect("writing to a string");
}

fn render_forward_v6(script: &mut String, entry: &InstanceEntry) {
    let subnet = entry.network.v6_cidr();
    let private_ip = entry.network.v6_address();
    let prefix = entry.public_ipv6_prefix.map(|prefix| prefix.cidr());
    if !entry.enabled {
        writeln!(script, "    ip6 saddr {subnet} accept").expect("writing to a string");
        writeln!(script, "    ip6 daddr {subnet} accept").expect("writing to a string");
        if let Some(prefix) = &prefix {
            writeln!(script, "    ip6 saddr {prefix} accept").expect("writing to a string");
        }
        return;
    }
    writeln!(script, "    ip6 saddr {subnet} accept").expect("writing to a string");
    if let Some(prefix) = &prefix {
        writeln!(script, "    ip6 saddr {prefix} accept").expect("writing to a string");
        writeln!(script, "    ct original ip6 daddr {prefix} accept").expect("writing to a string");
    }
    let mut validated = Vec::new();
    for rule in &entry.rules {
        if let Ok(rule) = ValidatedRule::parse(rule)
            && rule_matches(&rule, Family::V6)
        {
            validated.push(rule);
        }
    }
    validated.sort_by_key(|rule| match rule.action {
        FirewallAction::Deny => 0_u8,
        FirewallAction::Allow => 1_u8,
    });
    for rule in &validated {
        render_forward_rule_v6(script, private_ip, rule);
    }
    writeln!(script, "    ip6 daddr {subnet} drop").expect("writing to a string");
}

fn render_forward_rule(script: &mut String, private_ip: Ipv4Addr, rule: &ValidatedRule) {
    let mut line = String::from("    ");
    if let Some(source) = &rule.source {
        write!(line, "ip saddr {} ", source.text()).expect("writing to a string");
    }
    match &rule.destination {
        Some(destination) => {
            write!(line, "ip daddr {}", destination.text()).expect("writing to a string");
        }
        None => write!(line, "ip daddr {private_ip}").expect("writing to a string"),
    }
    line.push_str(&protocol_clause(rule.protocol, rule.ports));
    if let Some(ports) = rule.ports.nft_expr() {
        write!(line, " th dport {ports}").expect("writing to a string");
    }
    line.push(' ');
    line.push_str(verdict(rule.action));
    writeln!(script, "{line}").expect("writing to a string");
}

fn render_forward_rule_v6(script: &mut String, private_ip: Ipv6Addr, rule: &ValidatedRule) {
    let mut line = String::from("    ");
    if let Some(source) = &rule.source {
        write!(line, "ip6 saddr {} ", source.text()).expect("writing to a string");
    }
    match &rule.destination {
        Some(destination) => {
            write!(line, "ip6 daddr {}", destination.text()).expect("writing to a string");
        }
        None => write!(line, "ip6 daddr {private_ip}").expect("writing to a string"),
    }
    line.push_str(&protocol_clause_v6(rule.protocol, rule.ports));
    if let Some(ports) = rule.ports.nft_expr() {
        write!(line, " th dport {ports}").expect("writing to a string");
    }
    line.push(' ');
    line.push_str(verdict(rule.action));
    writeln!(script, "{line}").expect("writing to a string");
}

fn verdict(action: FirewallAction) -> &'static str {
    match action {
        FirewallAction::Allow => "accept",
        FirewallAction::Deny => "drop",
    }
}

/// Render a script that restores a previously captured table listing.
#[must_use]
pub fn restore_script(snapshot: &str) -> String {
    let mut script = String::new();
    writeln!(script, "table {TABLE}").expect("writing to a string");
    writeln!(script, "delete table {TABLE}").expect("writing to a string");
    if !snapshot.trim().is_empty() {
        script.push_str(snapshot);
        if !snapshot.ends_with('\n') {
            script.push('\n');
        }
    }
    script
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_core::network::FirewallRuleSpec;
    use std::net::Ipv4Addr;

    use agent_core::firewall::{DynamicMappingRequest, InstanceFirewallTarget};
    use agent_core::kind::InstanceKind;

    use crate::state::FirewallState;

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
        public_ip: Ipv4Addr,
    ) -> InstanceFirewallTarget {
        InstanceFirewallTarget {
            provider_id: provider_id.to_owned(),
            kind,
            public_ip: Some(public_ip),
            public_ipv6: None,
            public_ipv6_prefix: None,
            public_ports: Vec::new(),
        }
    }

    fn target_v6(
        provider_id: &str,
        kind: InstanceKind,
        public_ipv6: Option<std::net::Ipv6Addr>,
        public_ipv6_prefix: Option<agent_core::firewall::Ipv6Prefix>,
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
    fn enabled_instance_renders_dnat_snat_and_default_deny() {
        let mut state = FirewallState::new();
        state
            .set_rules(
                &target("vm-1", InstanceKind::Vm, Ipv4Addr::new(203, 0, 113, 10)),
                &[rule("allow", "tcp", "3389")],
            )
            .expect("entry");
        let script = render(&state, "eth0").expect("a script");
        assert!(script.contains("table inet leaf"));
        assert!(script.contains("delete table inet leaf"));
        assert!(script.contains("ip daddr 203.0.113.10 meta l4proto tcp th dport 3389 dnat ip to"));
        assert!(script.contains("snat ip to 203.0.113.10"));
        assert!(script.contains("meta l4proto tcp th dport 3389 accept"));
        assert!(script.contains("ip daddr 10.100."));
        assert!(script.contains("drop"));
        assert!(script.contains("ct state established,related accept"));
    }

    #[test]
    fn deny_rules_are_emitted_before_allow_rules() {
        let mut state = FirewallState::new();
        state
            .set_rules(
                &target("vm-1", InstanceKind::Vm, Ipv4Addr::new(203, 0, 113, 10)),
                &[rule("allow", "tcp", "3389"), rule("deny", "tcp", "3389")],
            )
            .expect("entry");
        let script = render(&state, "eth0").expect("a script");
        let deny = script.find("th dport 3389 drop").expect("deny rule");
        let allow = script.find("th dport 3389 accept").expect("allow rule");
        assert!(deny < allow, "deny must be emitted before allow:\n{script}");
    }

    #[test]
    fn bypass_accepts_all_ports_and_dnats_everything() {
        let mut state = FirewallState::new();
        let vm = target("vm-1", InstanceKind::Vm, Ipv4Addr::new(203, 0, 113, 10));
        state
            .set_rules(&vm, &[rule("allow", "tcp", "22")])
            .expect("entry");
        state.bypass("vm-1").expect("bypass");
        let script = render(&state, "eth0").expect("a script");
        assert!(script.contains("ip daddr 203.0.113.10 dnat ip to 10.100."));
        assert!(!script.contains("th dport 22 accept"));
        assert!(script.contains("ip daddr 10.100."));
        assert!(script.contains("accept"));
    }

    #[test]
    fn mappings_render_only_for_enabled_instances() {
        let mut state = FirewallState::new();
        let game = target("game-1", InstanceKind::Game, Ipv4Addr::new(203, 0, 113, 20));
        state.set_rules(&game, &[]).expect("entry");
        state
            .add_mapping(
                "game-1",
                &DynamicMappingRequest {
                    protocol: "tcp".to_owned(),
                    public_port: 25565,
                    private_port: 25566,
                    ttl_seconds: 60,
                    description: "minecraft".to_owned(),
                },
                0,
            )
            .expect("mapping");
        let script = render(&state, "eth0").expect("a script");
        assert!(
            script.contains(
                "ip daddr 203.0.113.20 meta l4proto tcp th dport 25565 dnat ip to 10.102."
            )
        );
        assert!(script.contains(":25566"));
        assert!(script.contains("meta l4proto tcp th dport 25565 accept"));
    }

    #[test]
    fn instances_cannot_reach_each_other() {
        let mut state = FirewallState::new();
        let vm = target("vm-1", InstanceKind::Vm, Ipv4Addr::new(203, 0, 113, 10));
        let container = target(
            "ct-1",
            InstanceKind::Container,
            Ipv4Addr::new(203, 0, 113, 11),
        );
        state.set_rules(&vm, &[]).expect("vm");
        state.set_rules(&container, &[]).expect("container");
        let script = render(&state, "eth0").expect("a script");
        let isolation = script.find("ip saddr {").expect("instance source set");
        let established = script
            .find("ct state established,related accept")
            .expect("established rule");
        assert!(
            script[isolation..established].contains("ip daddr {")
                && script[isolation..established].contains("drop"),
            "inter-instance traffic must be dropped before any accept:\n{script}"
        );
    }

    #[test]
    fn bypassed_instances_are_still_isolated_from_each_other() {
        let mut state = FirewallState::new();
        let vm = target("vm-1", InstanceKind::Vm, Ipv4Addr::new(203, 0, 113, 10));
        let game = target("game-1", InstanceKind::Game, Ipv4Addr::new(203, 0, 113, 20));
        state.set_rules(&vm, &[]).expect("vm");
        state.set_rules(&game, &[]).expect("game");
        state.bypass("game-1").expect("bypass");
        let script = render(&state, "eth0").expect("a script");
        let isolation = script.find("ip saddr {").expect("instance source set");
        let established = script
            .find("ct state established,related accept")
            .expect("established rule");
        assert!(
            script[isolation..established].contains("drop"),
            "bypass must not open instance-to-instance traffic:\n{script}"
        );
    }

    #[test]
    fn instances_cannot_reach_host_services() {
        let mut state = FirewallState::new();
        let vm = target("vm-1", InstanceKind::Vm, Ipv4Addr::new(203, 0, 113, 10));
        state.set_rules(&vm, &[]).expect("vm");
        let script = render(&state, "eth0").expect("a script");
        let input = script.find("chain input").expect("input chain");
        let body = &script[input..];
        assert!(
            body.contains("ip saddr {") && body.contains("ct state new drop"),
            "new traffic from instances to host services must be dropped:\n{script}"
        );
    }
    #[test]
    fn invalid_uplink_is_rejected() {
        let state = FirewallState::new();
        assert!(render(&state, "eth0; flush ruleset").is_err());
    }

    #[test]
    fn enabled_instance_renders_ipv6_dnat_snat_and_isolation() {
        let mut state = FirewallState::new();
        let vm = target_v6(
            "vm-1",
            InstanceKind::Vm,
            Some("2001:db8::10".parse().expect("v6")),
            None,
        );
        state
            .set_rules(&vm, &[rule("allow", "tcp", "3389")])
            .expect("entry");
        let script = render(&state, "eth0").expect("a script");
        assert!(
            script.contains(
                "ip6 daddr 2001:db8::10 meta l4proto tcp th dport 3389 dnat ip6 to [fd64:"
            ),
            "{script}"
        );
        assert!(script.contains("]:3389"), "{script}");
        assert!(script.contains("snat ip6 to 2001:db8::10"), "{script}");
        assert!(script.contains("ip6 saddr { fd64:"), "{script}");
        assert!(
            script.contains("ip6 saddr { fd64:") && script.contains("ip6 daddr { fd64:"),
            "{script}"
        );
        assert!(script.contains("udp dport 547 accept"), "{script}");
        assert!(script.contains("icmpv6"), "{script}");
        assert!(
            script.contains("ip6 daddr 2001:db8::10 ct state new drop"),
            "{script}"
        );
        let forward = script.find("chain forward").expect("forward chain");
        let established = script
            .find("ct state established,related accept")
            .expect("established");
        assert!(
            script[forward..established].contains("ip6 saddr {"),
            "ipv6 isolation must precede established acceptance:\n{script}"
        );
    }

    #[test]
    fn ipv6_router_prefix_is_forwarded_and_egress_keeps_client_addresses() {
        let mut state = FirewallState::new();
        let vm = target_v6(
            "vm-1",
            InstanceKind::Vm,
            None,
            Some(agent_core::firewall::Ipv6Prefix::parse("2001:db8:1:2::/64").expect("prefix")),
        );
        state.set_rules(&vm, &[]).expect("entry");
        let script = render(&state, "eth0").expect("a script");
        assert!(
            script.contains("ip6 daddr 2001:db8:1:2::/64 dnat ip6 to fd64:"),
            "{script}"
        );
        assert!(
            script.contains("ip6 saddr 2001:db8:1:2::/64 oifname \"eth0\" accept"),
            "{script}"
        );
        assert!(script.contains("snat ip6 to 2001:db8:1:2::1"), "{script}");
        assert!(
            script.contains("ct original ip6 daddr 2001:db8:1:2::/64 accept"),
            "{script}"
        );
        assert!(
            script.contains("ip6 daddr 2001:db8:1:2::/64 ct state new drop"),
            "{script}"
        );
    }

    #[test]
    fn ipv6_rules_apply_only_to_their_address_family() {
        let mut state = FirewallState::new();
        let vm = target_v6(
            "vm-1",
            InstanceKind::Vm,
            Some("2001:db8::10".parse().expect("v6")),
            None,
        );
        let mut v6_rule = rule("allow", "tcp", "443");
        v6_rule.source = "2001:db8:abcd::/48".to_owned();
        let mut v4_rule = rule("allow", "tcp", "80");
        v4_rule.source = "198.51.100.0/24".to_owned();
        let icmp = rule("allow", "icmp", "any");
        state
            .set_rules(&vm, &[v6_rule, v4_rule, icmp])
            .expect("entry");
        let script = render(&state, "eth0").expect("a script");
        assert!(script.contains("ip6 saddr 2001:db8:abcd::/48"), "{script}");
        assert!(!script.contains("ip saddr 2001:db8:abcd::/48"), "{script}");
        assert!(script.contains("ip saddr 198.51.100.0/24"), "{script}");
        assert!(!script.contains("ip6 saddr 198.51.100.0/24"), "{script}");
        assert!(script.contains("meta l4proto icmp accept"), "{script}");
        assert!(script.contains("meta l4proto icmpv6 accept"), "{script}");
    }

    fn target_with_ports(
        provider_id: &str,
        kind: InstanceKind,
        public_ip: Ipv4Addr,
        ports: Vec<agent_core::firewall::PublicPort>,
    ) -> InstanceFirewallTarget {
        InstanceFirewallTarget {
            provider_id: provider_id.to_owned(),
            kind,
            public_ip: Some(public_ip),
            public_ipv6: None,
            public_ipv6_prefix: None,
            public_ports: ports,
        }
    }

    fn port(protocol: &str, port: u16) -> agent_core::firewall::PublicPort {
        agent_core::firewall::PublicPort {
            protocol: protocol.to_owned(),
            port,
        }
    }

    #[test]
    fn a_public_port_is_forwarded_and_egress_is_source_natted() {
        let mut state = FirewallState::new();
        let game = target_with_ports(
            "game-1",
            InstanceKind::Game,
            Ipv4Addr::new(203, 0, 113, 20),
            vec![port("tcp", 25565)],
        );
        state.set_rules(&game, &[]).expect("entry");
        let script = render(&state, "eth0").expect("a script");

        assert!(
            script.contains(
                "ip daddr 203.0.113.20 meta l4proto tcp th dport 25565 dnat ip to 10.102."
            ),
            "{script}"
        );
        assert!(script.contains(":25565"), "{script}");
        assert!(
            script.contains("ip daddr 10.102.")
                && script.contains("meta l4proto tcp th dport 25565 accept"),
            "the forward chain allows the allocation: {script}"
        );
        assert!(script.contains("snat ip to 203.0.113.20"), "{script}");
    }

    #[test]
    fn an_unlisted_port_stays_denied() {
        let mut state = FirewallState::new();
        let game = target_with_ports(
            "game-1",
            InstanceKind::Game,
            Ipv4Addr::new(203, 0, 113, 20),
            vec![port("tcp", 25565)],
        );
        state.set_rules(&game, &[]).expect("entry");
        let script = render(&state, "eth0").expect("a script");

        assert!(!script.contains("th dport 25566 accept"), "{script}");
        assert!(!script.contains("th dport 25566 dnat"), "{script}");
        assert!(script.contains("ip daddr 10.102."), "{script}");
        assert!(script.contains("drop"), "{script}");
    }

    #[test]
    fn removing_an_allocation_removes_its_forwarding() {
        let mut state = FirewallState::new();
        let game = target_with_ports(
            "game-1",
            InstanceKind::Game,
            Ipv4Addr::new(203, 0, 113, 20),
            vec![port("tcp", 25565)],
        );
        state.set_rules(&game, &[]).expect("entry");
        let before = render(&state, "eth0").expect("a script");
        assert!(before.contains("th dport 25565 dnat"), "{before}");

        let removed = target_with_ports(
            "game-1",
            InstanceKind::Game,
            Ipv4Addr::new(203, 0, 113, 20),
            Vec::new(),
        );
        state.set_rules(&removed, &[]).expect("entry");
        let after = render(&state, "eth0").expect("a script");

        assert!(!after.contains("th dport 25565 dnat"), "{after}");
        assert!(!after.contains("th dport 25565 accept"), "{after}");
        assert!(
            state.instances["game-1"].to_state().public_ports.is_empty(),
            "the state reports no forwarded ports"
        );
    }
}
