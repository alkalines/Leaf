//! Firewall and network payloads: rules, public ports, dynamic mappings, state
//! and VPC/bandwidth operations.

use serde::{Deserialize, Serialize};

use crate::instance::InstanceKind;

/// One firewall rule as the panel sends it to the node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirewallRuleSpec {
    /// `allow` or `deny`.
    pub action: String,
    /// `tcp`, `udp`, `icmp`, or `any`.
    pub protocol: String,
    /// Source address or CIDR.
    pub source: String,
    /// Destination address or CIDR.
    pub destination: String,
    /// Port or port range (`22`, `8000-8100`, `any`).
    pub ports: String,
}

/// One public port an instance's allocation opens through the node firewall.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PublicPort {
    /// `tcp` or `udp`.
    pub protocol: String,
    /// The public port.
    pub port: u16,
}

/// Request to apply an instance's firewall rules and public ports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyFirewallRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The instance kind.
    pub kind: InstanceKind,
    /// The assigned public IPv4 address, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_ip: Option<String>,
    /// The assigned individual public IPv6 address, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_ipv6: Option<String>,
    /// The delegated public IPv6 router prefix, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_ipv6_prefix: Option<String>,
    /// The instance's public ports (its allocations).
    #[serde(default)]
    pub public_ports: Vec<PublicPort>,
    /// The rules to enforce.
    #[serde(default)]
    pub rules: Vec<FirewallRuleSpec>,
}

/// Request to put an instance firewall in bypass mode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveFirewallRequest {
    /// The provider's instance id.
    pub provider_id: String,
}

/// Request to read one instance's firewall state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GetInstanceFirewallRequest {
    /// The provider's instance id.
    pub provider_id: String,
}

/// A dynamic port mapping active in the firewall.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DynamicPortMapping {
    /// `tcp` or `udp`.
    pub protocol: String,
    /// Port exposed on the public address.
    pub public_port: u16,
    /// Port on the instance's private address.
    pub private_port: u16,
    /// Human-readable description.
    #[serde(default)]
    pub description: String,
    /// Expiry in milliseconds since the Unix epoch.
    pub expires_at_unix_ms: u64,
}

/// The firewall state of one instance as the node reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceFirewallState {
    /// The provider's instance id.
    pub provider_id: String,
    /// The instance kind.
    pub kind: InstanceKind,
    /// The assigned public IPv4 address, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_ip: Option<String>,
    /// The assigned individual public IPv6 address, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_ipv6: Option<String>,
    /// The delegated public IPv6 router prefix, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_ipv6_prefix: Option<String>,
    /// The instance's private IPv4 subnet in CIDR form.
    pub private_cidr: String,
    /// The instance's private IPv4 address.
    pub private_ip: String,
    /// The instance's private IPv6 subnet in CIDR form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub private_cidr_v6: Option<String>,
    /// The instance's private IPv6 address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub private_ip_v6: Option<String>,
    /// Whether filtering is enforced; false means bypass mode.
    pub enabled: bool,
    /// The forwarded public ports.
    #[serde(default)]
    pub public_ports: Vec<PublicPort>,
    /// The configured rules.
    #[serde(default)]
    pub rules: Vec<FirewallRuleSpec>,
    /// Active dynamic mappings.
    #[serde(default)]
    pub mappings: Vec<DynamicPortMapping>,
}

/// Request to add or replace a dynamic mapping.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddDynamicMappingRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// `tcp` or `udp`.
    pub protocol: String,
    /// Port exposed on the public address.
    pub public_port: u16,
    /// Port on the instance's private address.
    pub private_port: u16,
    /// Requested lifetime in seconds.
    pub ttl_seconds: u32,
    /// Optional description.
    #[serde(default)]
    pub description: String,
}

/// The mapping that was added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddDynamicMappingResponse {
    /// The active mapping.
    pub mapping: DynamicPortMapping,
}

/// Request to remove a dynamic mapping.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveDynamicMappingRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// `tcp` or `udp`.
    pub protocol: String,
    /// The public port.
    pub public_port: u16,
}

/// A VPC subnet configuration pushed to a node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigureVpcSubnetRequest {
    /// The subnet id.
    pub subnet_id: String,
    /// The subnet CIDR.
    pub cidr: String,
    /// The gateway address.
    pub gateway: String,
    /// Whether DHCP is enabled.
    #[serde(default)]
    pub dhcp: bool,
}

/// A VPC tunnel configuration pushed to a node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigureVpcTunnelRequest {
    /// The peering id.
    pub peering_id: String,
    /// The local VPC.
    pub local_vpc: String,
    /// The remote VPC.
    pub remote_vpc: String,
    /// The tunnel endpoint.
    pub endpoint: String,
}

/// Request to rebuild DHCP state for a network.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RebuildDhcpRequest {
    /// The network name.
    pub network: String,
}

/// Bandwidth counters for one instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BandwidthUsage {
    /// Bytes received.
    pub rx_bytes: u64,
    /// Bytes transmitted.
    pub tx_bytes: u64,
}

/// Request to apply upload and download speed caps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplySpeedCapsRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// Upload cap in kilobits per second; zero means unlimited.
    pub upload_kbps: u64,
    /// Download cap in kilobits per second; zero means unlimited.
    pub download_kbps: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rule() -> FirewallRuleSpec {
        FirewallRuleSpec {
            action: "allow".to_owned(),
            protocol: "tcp".to_owned(),
            source: "0.0.0.0/0".to_owned(),
            destination: "0.0.0.0/0".to_owned(),
            ports: "25565".to_owned(),
        }
    }

    #[test]
    fn an_apply_request_carries_rules_and_public_ports() {
        let request = ApplyFirewallRequest {
            provider_id: "game-1".to_owned(),
            kind: InstanceKind::Game,
            public_ip: Some("203.0.113.10".to_owned()),
            public_ipv6: None,
            public_ipv6_prefix: None,
            public_ports: vec![PublicPort {
                protocol: "tcp".to_owned(),
                port: 25565,
            }],
            rules: vec![rule()],
        };
        let encoded = serde_json::to_value(&request).expect("encoded");
        assert_eq!(encoded["kind"], "game");
        assert_eq!(encoded["public_ports"][0]["port"], 25565);
        assert!(encoded.get("public_ipv6").is_none());
        let decoded: ApplyFirewallRequest = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, request);
    }

    #[test]
    fn an_instance_firewall_state_round_trips_with_mappings() {
        let state = InstanceFirewallState {
            provider_id: "game-1".to_owned(),
            kind: InstanceKind::Game,
            public_ip: Some("203.0.113.10".to_owned()),
            public_ipv6: Some("2001:db8::10".to_owned()),
            public_ipv6_prefix: Some("2001:db8:1:2::/64".to_owned()),
            private_cidr: "10.102.42.0/24".to_owned(),
            private_ip: "10.102.42.2".to_owned(),
            private_cidr_v6: Some("fd66:42::/64".to_owned()),
            private_ip_v6: Some("fd66:42::2".to_owned()),
            enabled: true,
            public_ports: vec![PublicPort {
                protocol: "tcp".to_owned(),
                port: 25565,
            }],
            rules: vec![rule()],
            mappings: vec![DynamicPortMapping {
                protocol: "udp".to_owned(),
                public_port: 51820,
                private_port: 51820,
                description: "wireguard".to_owned(),
                expires_at_unix_ms: 1_700_000_000_000,
            }],
        };
        let decoded: InstanceFirewallState =
            serde_json::from_value(serde_json::to_value(&state).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, state);
    }

    #[test]
    fn dynamic_mapping_requests_and_answers_round_trip() {
        let request = AddDynamicMappingRequest {
            provider_id: "game-1".to_owned(),
            protocol: "tcp".to_owned(),
            public_port: 8080,
            private_port: 80,
            ttl_seconds: 60,
            description: String::new(),
        };
        let decoded: AddDynamicMappingRequest =
            serde_json::from_value(serde_json::to_value(&request).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, request);

        let response = AddDynamicMappingResponse {
            mapping: DynamicPortMapping {
                protocol: "tcp".to_owned(),
                public_port: 8080,
                private_port: 80,
                description: String::new(),
                expires_at_unix_ms: 1_000,
            },
        };
        let decoded: AddDynamicMappingResponse =
            serde_json::from_value(serde_json::to_value(&response).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, response);
    }

    #[test]
    fn network_requests_round_trip() {
        let subnet = ConfigureVpcSubnetRequest {
            subnet_id: "vpc-1".to_owned(),
            cidr: "10.20.0.0/24".to_owned(),
            gateway: "10.20.0.1".to_owned(),
            dhcp: true,
        };
        let decoded: ConfigureVpcSubnetRequest =
            serde_json::from_value(serde_json::to_value(&subnet).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, subnet);

        let usage = BandwidthUsage {
            rx_bytes: 10,
            tx_bytes: 20,
        };
        assert_eq!(
            serde_json::to_value(usage).expect("encoded"),
            json!({ "rx_bytes": 10, "tx_bytes": 20 })
        );
    }
}
