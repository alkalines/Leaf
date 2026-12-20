//! Render the firewall state as one atomic nftables script.

use std::fmt::Write as _;

use agent_core::firewall::{FirewallAction, FirewallPorts, FirewallProtocol, ValidatedRule};

use crate::state::{FirewallState, InstanceEntry};

/// The table name the firewall owns.
pub const TABLE: &str = "inet leaf";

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
    writeln!(script, "    ct state established,related accept").expect("writing to a string");
    for entry in state.instances.values() {
        render_forward(&mut script, entry);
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
    if let Some(subnets) = instance_subnet_set(state) {
        writeln!(script, "    ip saddr {subnets} ct state new drop").expect("writing to a string");
    }
    for entry in state.instances.values() {
        if let Some(public_ip) = entry.public_ip {
            writeln!(script, "    ip daddr {public_ip} ct state new drop")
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
        if validated.action != FirewallAction::Allow {
            continue;
        }
        render_dnat(script, public_ip, private_ip, &validated);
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

fn render_dnat(
    script: &mut String,
    public_ip: std::net::Ipv4Addr,
    private_ip: std::net::Ipv4Addr,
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
        if let Ok(rule) = ValidatedRule::parse(rule) {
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
    writeln!(script, "    ip daddr {subnet} drop").expect("writing to a string");
}

fn render_forward_rule(script: &mut String, private_ip: std::net::Ipv4Addr, rule: &ValidatedRule) {
    let mut line = String::from("    ");
    if let Some(source) = &rule.source {
        write!(line, "ip saddr {source} ").expect("writing to a string");
    }
    match &rule.destination {
        Some(destination) if destination != "0.0.0.0/0" => {
            write!(line, "ip daddr {destination}").expect("writing to a string");
        }
        _ => write!(line, "ip daddr {private_ip}").expect("writing to a string"),
    }
    line.push_str(&protocol_clause(rule.protocol, rule.ports));
    if let Some(ports) = rule.ports.nft_expr() {
        write!(line, " th dport {ports}").expect("writing to a string");
    }
    let verdict = match rule.action {
        FirewallAction::Allow => "accept",
        FirewallAction::Deny => "drop",
    };
    line.push(' ');
    line.push_str(verdict);
    writeln!(script, "{line}").expect("writing to a string");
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
}
