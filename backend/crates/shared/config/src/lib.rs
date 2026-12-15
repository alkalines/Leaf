//! Configuration structs loaded with figment.
use figment::Figment;
use figment::providers::{Env, Format, Serialized, Yaml};
use serde::{Deserialize, Serialize};

pub mod panel;

pub use panel::{ApiConfig, WorkerConfig};

/// Everything the node agent needs to run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentConfig {
    /// Where the gRPC listener binds.
    pub bind: String,
    /// `mock` runs the mock provider; `real` (later phases) runs the real ones.
    pub provider: String,
    /// Directory holding the CA and this node's certificates.
    pub pki_dir: String,
    /// The node's identity in the panel.
    pub node_id: String,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            bind: "0.0.0.0:7171".to_owned(),
            provider: "mock".to_owned(),
            pki_dir: "./data/pki".to_owned(),
            node_id: "node-1".to_owned(),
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
