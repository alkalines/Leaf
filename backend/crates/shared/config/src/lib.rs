//! Configuration structs loaded with figment.
use figment::Figment;
use figment::providers::{Env, Format, Serialized, Yaml};
use serde::{Deserialize, Serialize};

pub mod panel;

pub use panel::{ApiConfig, MailConfig, WorkerConfig};

/// Everything the node agent needs to run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentConfig {
    /// Where the gRPC listener binds.
    pub bind: String,
    /// `mock` runs the mock provider; `real` runs Incus and Wings.
    pub provider: String,
    /// Directory holding the CA and this node's certificates.
    pub pki_dir: String,
    /// The node's identity in the panel.
    pub node_id: String,
    /// The panel base URL the node connects to.
    pub panel_url: String,
    /// The panel node credential, used only to refuse a node-local credential
    /// that matches it; reports travel over the node channel, not HTTP.
    pub credential: String,
    /// Where the Wings fork listens, for the real provider.
    pub wings_url: String,
    /// Where the shim answers Wings' remote calls.
    pub shim_bind: String,
    /// Where the node's authenticated VNC endpoint listens.
    pub vnc_bind: String,
    /// Host the panel returns as the node's authenticated VNC endpoint.
    pub vnc_endpoint_host: String,
    /// Path to the node-local credential file Wings uses to reach the shim.
    /// Empty derives `<state_dir>/wings-credential`; the composition root
    /// honours `LEAF_WINGS_CREDENTIAL_FILE` first.
    pub wings_credential_file: String,
    /// Legacy shared secret kept for configuration compatibility. The node
    /// verifies file and transfer grants with the panel's public key only and
    /// never reads this value; the panel keeps it for the backup archive URL
    /// signer until the object-store grant migration finishes.
    pub signed_url_secret: String,
    /// The node's upload size limit in bytes.
    pub upload_limit_bytes: u64,
    /// The egress interface the node firewall source-NATs through.
    pub firewall_uplink: String,
    /// Where the node firewall persists its instance state.
    pub firewall_state_path: String,
    /// Whether the `UPnP` IGD responder listens for instance mappings.
    pub upnp_enabled: bool,
    /// The SSDP discovery bind address.
    pub upnp_ssdp_bind: String,
    /// The `UPnP` HTTP control bind address.
    pub upnp_http_bind: String,
    /// The host or address advertised in the `UPnP` device description.
    pub upnp_location_host: String,
    /// The largest dynamic mapping lease the responder grants.
    pub upnp_max_ttl_seconds: u32,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            bind: "0.0.0.0:7171".to_owned(),
            provider: "mock".to_owned(),
            pki_dir: "./data/pki".to_owned(),
            node_id: "node-1".to_owned(),
            panel_url: "http://127.0.0.1:8080".to_owned(),
            shim_bind: "127.0.0.1:8081".to_owned(),
            vnc_bind: "127.0.0.1:7180".to_owned(),
            vnc_endpoint_host: "127.0.0.1".to_owned(),
            credential: String::new(),
            wings_url: "http://127.0.0.1:8082".to_owned(),
            wings_credential_file: String::new(),
            signed_url_secret: "leaf-dev-signed-url-secret".to_owned(),
            upload_limit_bytes: 64 * 1024 * 1024,
            firewall_uplink: "eth0".to_owned(),
            firewall_state_path: "./data/firewall-state.json".to_owned(),
            upnp_enabled: false,
            upnp_ssdp_bind: "0.0.0.0:1900".to_owned(),
            upnp_http_bind: "0.0.0.0:8089".to_owned(),
            upnp_location_host: "127.0.0.1".to_owned(),
            upnp_max_ttl_seconds: 3600,
        }
    }
}

impl AgentConfig {
    /// Load the config from `AGENT_` environment variables, `agent.yml`, or the
    /// defaults, in that order of priority.
    ///
    /// # Errors
    /// Returns the figment error when a source is unreadable or a value does not
    /// fit.
    pub fn load() -> Result<Self, Box<figment::Error>> {
        Figment::from(Serialized::defaults(AgentConfig::default()))
            .merge(Yaml::file("agent.yml"))
            .merge(Env::prefixed("AGENT_").split("__"))
            .extract()
            .map_err(Box::new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_complete() {
        let config = AgentConfig::default();

        assert_eq!(config.provider, "mock");
        assert!(config.pki_dir.contains("pki"));
        assert!(!config.upnp_enabled);
        assert_eq!(config.upnp_max_ttl_seconds, 3600);
    }

    #[test]
    fn the_wings_endpoint_is_the_fork_port_not_the_panel() {
        let config = AgentConfig::default();

        assert_eq!(config.wings_url, "http://127.0.0.1:8082");
        assert_ne!(config.wings_url, config.panel_url);
    }

    #[test]
    fn the_agent_config_carries_no_hardcoded_wings_token() {
        let value = serde_json::to_value(AgentConfig::default()).expect("the config serializes");

        assert!(value.get("wings_token").is_none());
        assert!(value.get("wings_token_id").is_none());
        assert_eq!(
            value
                .get("wings_credential_file")
                .and_then(serde_json::Value::as_str),
            Some("")
        );
    }
}
