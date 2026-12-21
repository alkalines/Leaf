//! `UPnP` IGD action handling over the node firewall.

use std::net::Ipv4Addr;
use std::sync::Arc;

use agent_core::firewall::{
    DynamicMappingRequest, InstanceFirewallProvider, InstanceFirewallState, MAX_DYNAMIC_TTL_SECONDS,
};
use leaf_kernel::error::DomainError;
use node_config::{BootstrapConfig, ConfigHandle, ConfigSnapshot};

use crate::protocol::{soap_fault, soap_ok, tag_value};

/// One SOAP reply: the HTTP status and the XML body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoapReply {
    /// The HTTP status code.
    pub http_status: u16,
    /// The SOAP XML body.
    pub body: String,
}

impl SoapReply {
    fn ok(action: &str, fields: &str) -> Self {
        Self {
            http_status: 200,
            body: soap_ok(action, fields),
        }
    }

    fn fault(code: u16, description: &str) -> Self {
        Self {
            http_status: 500,
            body: soap_fault(code, description),
        }
    }
}

/// The `UPnP` IGD responder scoped to one node firewall.
pub struct UpnpGateway {
    firewall: Arc<dyn InstanceFirewallProvider>,
    config: ConfigHandle,
    fallback_enabled: bool,
    fallback_max_ttl_seconds: u32,
}

impl UpnpGateway {
    /// Build a responder over `firewall`, clamping leases to `max_ttl_seconds`
    /// until a configuration snapshot provides its own feature settings.
    #[must_use]
    pub fn new(firewall: Arc<dyn InstanceFirewallProvider>, max_ttl_seconds: u32) -> Self {
        Self {
            firewall,
            config: ConfigHandle::new(ConfigSnapshot::from_bootstrap(BootstrapConfig::default())),
            fallback_enabled: true,
            fallback_max_ttl_seconds: max_ttl_seconds.clamp(1, MAX_DYNAMIC_TTL_SECONDS),
        }
    }

    /// Read the `UPnP` feature toggle and lease bound from `config` on every
    /// request.
    #[must_use]
    pub fn with_config(mut self, config: ConfigHandle) -> Self {
        self.config = config;
        self
    }

    /// Whether the responder grants mappings and its lease bound.
    fn current_upnp(&self) -> (bool, u32) {
        let snapshot = self.config.current();
        match snapshot.desired() {
            Some(desired) => {
                let upnp = desired.features().upnp();
                (
                    upnp.enabled(),
                    upnp.max_ttl_seconds().clamp(1, MAX_DYNAMIC_TTL_SECONDS),
                )
            }
            None => (self.fallback_enabled, self.fallback_max_ttl_seconds),
        }
    }

    /// The largest lease the responder grants.
    #[must_use]
    pub fn max_ttl_seconds(&self) -> u32 {
        let (enabled, max_ttl_seconds) = self.current_upnp();
        if enabled { max_ttl_seconds } else { 0 }
    }

    /// Handle one SOAP action from `source`.
    pub async fn handle_soap(&self, source: Ipv4Addr, action: &str, body: &str) -> SoapReply {
        let instance = match self.firewall.find_instance(source).await {
            Ok(Some(instance)) => instance,
            Ok(None) => return SoapReply::fault(606, "Action not authorized"),
            Err(_) => return SoapReply::fault(501, "Action Failed"),
        };
        match action {
            "GetExternalIPAddress" => Self::get_external_ip(&instance),
            "AddPortMapping" => self.add_port_mapping(&instance, body).await,
            "DeletePortMapping" => self.delete_port_mapping(&instance, body).await,
            _ => SoapReply::fault(401, "Invalid Action"),
        }
    }

    fn get_external_ip(instance: &InstanceFirewallState) -> SoapReply {
        let Some(public_ip) = instance.public_ip else {
            return SoapReply::fault(501, "Action Failed");
        };
        SoapReply::ok(
            "GetExternalIPAddress",
            &format!("<NewExternalIPAddress>{public_ip}</NewExternalIPAddress>"),
        )
    }

    async fn add_port_mapping(&self, instance: &InstanceFirewallState, body: &str) -> SoapReply {
        let (enabled, max_ttl_seconds) = self.current_upnp();
        if !enabled {
            return SoapReply::fault(501, "Action Failed");
        }
        if tag_value(body, "NewEnabled").as_deref() == Some("0") {
            return SoapReply::ok("AddPortMapping", "");
        }
        let Some(protocol) = parse_protocol(body) else {
            return SoapReply::invalid();
        };
        let Some(public_port) = parse_port(body, "NewExternalPort") else {
            return SoapReply::invalid();
        };
        let Some(private_port) = parse_port(body, "NewInternalPort") else {
            return SoapReply::invalid();
        };
        let internal_client =
            tag_value(body, "NewInternalClient").and_then(|text| text.parse::<Ipv4Addr>().ok());
        if internal_client != Some(instance.network.address()) {
            return SoapReply::fault(606, "Action not authorized");
        }
        let lease = tag_value(body, "NewLeaseDuration")
            .and_then(|text| text.parse::<u32>().ok())
            .unwrap_or(0);
        let ttl = if lease == 0 {
            max_ttl_seconds
        } else {
            lease.min(max_ttl_seconds)
        };
        let description =
            tag_value(body, "NewPortMappingDescription").unwrap_or_else(|| "UPnP".to_owned());
        let request = DynamicMappingRequest {
            protocol,
            public_port,
            private_port,
            ttl_seconds: ttl,
            description,
        };
        match self
            .firewall
            .add_mapping(&instance.provider_id, &request)
            .await
        {
            Ok(_) => SoapReply::ok("AddPortMapping", ""),
            Err(DomainError::Validation { .. }) => SoapReply::invalid(),
            Err(DomainError::NotFound { .. }) => SoapReply::fault(714, "NoSuchEntryInArray"),
            Err(_) => SoapReply::fault(501, "Action Failed"),
        }
    }

    async fn delete_port_mapping(&self, instance: &InstanceFirewallState, body: &str) -> SoapReply {
        let Some(protocol) = parse_protocol(body) else {
            return SoapReply::invalid();
        };
        let Some(public_port) = parse_port(body, "NewExternalPort") else {
            return SoapReply::invalid();
        };
        match self
            .firewall
            .remove_mapping(&instance.provider_id, &protocol, public_port)
            .await
        {
            Ok(()) => SoapReply::ok("DeletePortMapping", ""),
            Err(DomainError::NotFound { .. }) => SoapReply::fault(714, "NoSuchEntryInArray"),
            Err(_) => SoapReply::fault(501, "Action Failed"),
        }
    }
}

impl SoapReply {
    fn invalid() -> Self {
        Self::fault(402, "Invalid Args")
    }
}

fn parse_protocol(body: &str) -> Option<String> {
    match tag_value(body, "NewProtocol")?
        .to_ascii_lowercase()
        .as_str()
    {
        "tcp" => Some("tcp".to_owned()),
        "udp" => Some("udp".to_owned()),
        _ => None,
    }
}

fn parse_port(body: &str, tag: &str) -> Option<u16> {
    tag_value(body, tag)?
        .parse::<u16>()
        .ok()
        .filter(|port| *port != 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_core::MockInstanceFirewall;
    use agent_core::firewall::InstanceFirewallTarget;
    use agent_core::kind::InstanceKind;
    use agent_core::network::FirewallRuleSpec;
    use leaf_kernel::clock::Clock;
    use leaf_kernel::fakes::FixedClock;

    fn body(protocol: &str, external: u16, internal: u16, client: Ipv4Addr, lease: u32) -> String {
        format!(
            "<s:Body><u:AddPortMapping>\
             <NewRemoteHost></NewRemoteHost>\
             <NewExternalPort>{external}</NewExternalPort>\
             <NewProtocol>{protocol}</NewProtocol>\
             <NewInternalPort>{internal}</NewInternalPort>\
             <NewInternalClient>{client}</NewInternalClient>\
             <NewEnabled>1</NewEnabled>\
             <NewPortMappingDescription>game</NewPortMappingDescription>\
             <NewLeaseDuration>{lease}</NewLeaseDuration>\
             </u:AddPortMapping></s:Body>"
        )
    }

    async fn setup() -> (UpnpGateway, Arc<MockInstanceFirewall>, FixedClock, Ipv4Addr) {
        let clock = FixedClock::new("2026-12-20T10:00:00Z".parse().expect("a timestamp"));
        let firewall = Arc::new(MockInstanceFirewall::new(Arc::new(clock.clone())));
        let target = InstanceFirewallTarget {
            provider_id: "game-1".to_owned(),
            kind: InstanceKind::Game,
            public_ip: Some(Ipv4Addr::new(203, 0, 113, 20)),
            public_ipv6: None,
            public_ipv6_prefix: None,
        };
        firewall
            .apply_rules(
                &target,
                &[FirewallRuleSpec {
                    action: "allow".to_owned(),
                    protocol: "tcp".to_owned(),
                    source: "0.0.0.0/0".to_owned(),
                    destination: "0.0.0.0/0".to_owned(),
                    ports: "22".to_owned(),
                }],
            )
            .await
            .expect("entry");
        let state = firewall.state("game-1").await.expect("state");
        let private = state.network.address();
        let gateway = UpnpGateway::new(firewall.clone(), 120);
        (gateway, firewall, clock, private)
    }

    #[tokio::test]
    async fn mapping_is_scoped_to_the_source_instance_and_clamped() {
        let (gateway, firewall, clock, private) = setup().await;
        let reply = gateway
            .handle_soap(
                private,
                "AddPortMapping",
                &body("TCP", 25565, 25565, private, 9_999),
            )
            .await;
        assert_eq!(reply.http_status, 200, "{}", reply.body);
        let state = firewall.state("game-1").await.expect("state");
        assert_eq!(state.mappings.len(), 1);
        let mapping = &state.mappings[0];
        assert_eq!(mapping.public_port, 25565);
        assert_eq!(
            mapping.expires_at_unix_ms,
            u64::try_from(clock.now().as_millisecond()).expect("millis") + 120_000
        );

        let foreign = gateway
            .handle_soap(
                Ipv4Addr::new(198, 51, 100, 99),
                "AddPortMapping",
                &body("TCP", 25565, 25565, private, 60),
            )
            .await;
        assert_eq!(foreign.http_status, 500);
        assert!(foreign.body.contains("<errorCode>606</errorCode>"));

        let mismatch = gateway
            .handle_soap(
                private,
                "AddPortMapping",
                &body("TCP", 25565, 25565, Ipv4Addr::new(10, 0, 0, 99), 60),
            )
            .await;
        assert!(mismatch.body.contains("<errorCode>606</errorCode>"));

        clock.advance(121);
        let state = firewall.state("game-1").await.expect("state");
        assert_eq!(state.mappings, Vec::new());
    }

    #[tokio::test]
    async fn external_address_and_delete_round_trip() {
        let (gateway, _firewall, _clock, private) = setup().await;
        let external = gateway
            .handle_soap(private, "GetExternalIPAddress", "")
            .await;
        assert_eq!(external.http_status, 200);
        assert!(external.body.contains("203.0.113.20"));

        let add = gateway
            .handle_soap(
                private,
                "AddPortMapping",
                &body("UDP", 51820, 51820, private, 60),
            )
            .await;
        assert_eq!(add.http_status, 200, "{}", add.body);
        let delete_body = "<NewExternalPort>51820</NewExternalPort><NewProtocol>UDP</NewProtocol>";
        let deleted = gateway
            .handle_soap(private, "DeletePortMapping", delete_body)
            .await;
        assert_eq!(deleted.http_status, 200, "{}", deleted.body);
        let again = gateway
            .handle_soap(private, "DeletePortMapping", delete_body)
            .await;
        assert!(again.body.contains("<errorCode>714</errorCode>"));
    }

    #[tokio::test]
    async fn disabled_firewall_refuses_mappings() {
        let (gateway, firewall, _clock, private) = setup().await;
        firewall.bypass("game-1").await.expect("bypass");
        let reply = gateway
            .handle_soap(
                private,
                "AddPortMapping",
                &body("TCP", 25565, 25565, private, 60),
            )
            .await;
        assert_eq!(reply.http_status, 500);
        assert!(reply.body.contains("<errorCode>501</errorCode>"));
        let state = firewall.state("game-1").await.expect("state");
        assert_eq!(state.mappings, Vec::new());
    }

    fn snapshot_with_upnp(
        revision: u64,
        enabled: bool,
        max_ttl_seconds: u32,
    ) -> node_config::ConfigSnapshot {
        use node_config::{
            BootstrapConfig, ConfigSnapshot, DesiredConfig, FeaturesConfig, FirewallConfig,
            FirewallToggles, UpnpConfig,
        };

        let desired = DesiredConfig::new(
            revision,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            FirewallConfig::new("eth0", false, FirewallToggles::new(false, false))
                .expect("valid firewall"),
            FeaturesConfig::new(
                UpnpConfig::new(enabled, max_ttl_seconds).expect("valid upnp config"),
            ),
        )
        .expect("valid desired");
        ConfigSnapshot::from_bootstrap(BootstrapConfig::default()).with_desired(desired)
    }

    #[tokio::test]
    async fn feature_toggles_follow_the_config_handle_per_request() {
        let clock = FixedClock::new("2026-12-20T10:00:00Z".parse().expect("a timestamp"));
        let firewall = Arc::new(MockInstanceFirewall::new(Arc::new(clock.clone())));
        let target = InstanceFirewallTarget {
            provider_id: "game-1".to_owned(),
            kind: InstanceKind::Game,
            public_ip: Some(Ipv4Addr::new(203, 0, 113, 20)),
            public_ipv6: None,
            public_ipv6_prefix: None,
        };
        firewall
            .apply_rules(
                &target,
                &[FirewallRuleSpec {
                    action: "allow".to_owned(),
                    protocol: "tcp".to_owned(),
                    source: "0.0.0.0/0".to_owned(),
                    destination: "0.0.0.0/0".to_owned(),
                    ports: "22".to_owned(),
                }],
            )
            .await
            .expect("entry");
        let private = firewall
            .state("game-1")
            .await
            .expect("state")
            .network
            .address();
        let now_ms = u64::try_from(clock.now().as_millisecond()).expect("millis");
        let handle = node_config::ConfigHandle::new(snapshot_with_upnp(1, true, 60));
        let gateway = UpnpGateway::new(firewall.clone(), 120).with_config(handle.clone());

        let reply = gateway
            .handle_soap(
                private,
                "AddPortMapping",
                &body("TCP", 25565, 25565, private, 9_999),
            )
            .await;
        assert_eq!(reply.http_status, 200, "{}", reply.body);
        let state = firewall.state("game-1").await.expect("state");
        assert_eq!(state.mappings[0].expires_at_unix_ms, now_ms + 60_000);

        assert!(handle.replace(snapshot_with_upnp(2, false, 60)));
        let refused = gateway
            .handle_soap(
                private,
                "AddPortMapping",
                &body("TCP", 25566, 25566, private, 60),
            )
            .await;
        assert_eq!(refused.http_status, 500);
        assert!(refused.body.contains("<errorCode>501</errorCode>"));
        assert_eq!(
            firewall
                .state("game-1")
                .await
                .expect("state")
                .mappings
                .len(),
            1
        );

        assert!(handle.replace(snapshot_with_upnp(3, true, 30)));
        let accepted = gateway
            .handle_soap(
                private,
                "AddPortMapping",
                &body("TCP", 25567, 25567, private, 9_999),
            )
            .await;
        assert_eq!(accepted.http_status, 200, "{}", accepted.body);
        let state = firewall.state("game-1").await.expect("state");
        let mapping = state
            .mappings
            .iter()
            .find(|mapping| mapping.public_port == 25567)
            .expect("new mapping");
        assert_eq!(mapping.expires_at_unix_ms, now_ms + 30_000);
        assert_eq!(gateway.max_ttl_seconds(), 30);
    }
}
