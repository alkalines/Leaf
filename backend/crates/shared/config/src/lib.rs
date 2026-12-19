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
    /// The panel base URL the agent reports activity to.
    pub panel_url: String,
    /// The node credential the agent authenticates with; empty disables
    /// activity reporting.
    pub credential: String,
    /// Where the Wings fork listens, for the real provider.
    pub wings_url: String,
    /// Where the shim answers Wings' remote calls.
    pub shim_bind: String,
    /// The token id Wings authenticates with, from the node's own config.
    pub wings_token_id: String,
    /// The token Wings authenticates with.
    pub wings_token: String,
    /// The shared secret that signs file transfer tokens, matching the panel.
    pub signed_url_secret: String,
    /// The node's upload size limit in bytes.
    pub upload_limit_bytes: u64,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            bind: "0.0.0.0:7171".to_owned(),
            provider: "mock".to_owned(),
            pki_dir: "./data/pki".to_owned(),
            node_id: "node-1".to_owned(),
            panel_url: "http://127.0.0.1:8080".to_owned(),
            credential: String::new(),
            wings_url: "http://127.0.0.1:8080".to_owned(),
            shim_bind: "127.0.0.1:8081".to_owned(),
            wings_token_id: "leaf-dev-node".to_owned(),
            wings_token: "leaf-dev-token".to_owned(),
            signed_url_secret: "leaf-dev-signed-url-secret".to_owned(),
            upload_limit_bytes: 64 * 1024 * 1024,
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
    }
}
