//! Configuration structs loaded with figment.
use figment::Figment;
use figment::providers::{Env, Format, Serialized, Yaml};
use pq_envelope::IdentityPublic;
use serde::{Deserialize, Serialize};

pub mod panel;

pub use panel::{ApiConfig, MailConfig, WorkerConfig};

/// The node configuration file the panel generates.
///
/// The operator copies this file to the node. The node uses its token pair to
/// enroll a certificate with the panel and fetch its desired configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeConfigFile {
    /// The node id in the panel.
    pub uuid: String,
    /// The token id, which names the node in bearer credentials.
    pub token_id: String,
    /// The long-lived node token secret.
    pub token: String,
    /// The panel base URL.
    pub remote: String,
    /// The panel CA certificate, PEM encoded.
    pub ca_certificate: String,
    /// The panel's pinned hybrid public identity and fingerprint.
    pub panel_identity: IdentityPublic,
    /// The node agent's local control settings.
    #[serde(default)]
    pub api: NodeConfigFileApi,
    /// The node agent's local filesystem settings.
    #[serde(default)]
    pub system: NodeConfigFileSystem,
}

/// The `api` section of a node configuration file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeConfigFileApi {
    /// The control listener bind address.
    #[serde(default = "default_bind")]
    pub bind: String,
}

impl Default for NodeConfigFileApi {
    fn default() -> Self {
        Self {
            bind: default_bind(),
        }
    }
}

/// The `system` section of a node configuration file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeConfigFileSystem {
    /// Where the node keeps its certificate, key, and CA.
    #[serde(default = "default_pki_dir")]
    pub pki_dir: String,
}

impl Default for NodeConfigFileSystem {
    fn default() -> Self {
        Self {
            pki_dir: default_pki_dir(),
        }
    }
}

impl NodeConfigFile {
    /// Load and parse a node configuration file.
    ///
    /// # Errors
    ///
    /// Returns a figment error when the file cannot be read or is not valid
    /// YAML.
    pub fn load(path: &str) -> Result<Self, Box<figment::Error>> {
        let text = std::fs::read_to_string(path).map_err(|error| {
            Box::new(figment::Error::from(format!(
                "reading node config {path}: {error}"
            )))
        })?;
        Figment::from(Yaml::string(&text))
            .extract()
            .map_err(|error| {
                Box::new(figment::Error::from(format!(
                    "parsing node config {path}: {error}"
                )))
            })
    }
}

/// Everything the node agent needs to run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentConfig {
    /// Where the control listener binds.
    pub bind: String,
    /// `mock` runs the mock provider; `real` runs Incus and Wings.
    pub provider: String,
    /// Directory holding the CA and this node's certificates.
    pub pki_dir: String,
    /// The node's identity in the panel.
    pub node_id: String,
    /// The node token id from the node's `config.yml`.
    pub token_id: String,
    /// The node token secret from the node's `config.yml`.
    pub token: String,
    /// The panel CA certificate from the node's `config.yml`.
    pub ca_certificate: String,
    /// The panel identity public keys pinned in the node's `config.yml`.
    pub panel_identity: Option<IdentityPublic>,
    /// Where the agent reads its node configuration file.
    pub config_path: String,
    /// The panel base URL the agent reports activity to.
    pub panel_url: String,
    /// Where the Wings fork listens, for the real provider.
    pub wings_url: String,
    /// Where the shim answers Wings' remote calls.
    pub shim_bind: String,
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

fn default_bind() -> String {
    "0.0.0.0:7171".to_owned()
}

fn default_pki_dir() -> String {
    "/etc/leaf/pki".to_owned()
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            bind: default_bind(),
            provider: "mock".to_owned(),
            pki_dir: default_pki_dir(),
            node_id: "node-1".to_owned(),
            token_id: String::new(),
            token: String::new(),
            ca_certificate: String::new(),
            panel_identity: None,
            config_path: "/etc/leaf/config.yml".to_owned(),
            panel_url: "http://127.0.0.1:8080".to_owned(),
            wings_url: "http://127.0.0.1:8082".to_owned(),
            shim_bind: "127.0.0.1:8081".to_owned(),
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

#[derive(Serialize)]
struct NodeConfigOverrides {
    node_id: String,
    token_id: String,
    token: String,
    panel_url: String,
    ca_certificate: String,
    panel_identity: IdentityPublic,
    bind: String,
    pki_dir: String,
}

impl AgentConfig {
    /// Load the config from `AGENT_` environment variables, `agent.yml`, the
    /// node's `config.yml`, and the defaults, in that order of priority.
    ///
    /// The node configuration file is required: a node has no identity until
    /// an administrator creates it in the panel and saves its configuration.
    ///
    /// # Errors
    ///
    /// Returns a figment error when the node configuration file is missing or
    /// invalid, or when another source cannot be read or does not fit.
    pub fn load() -> Result<Self, Box<figment::Error>> {
        let config_path = std::env::var("AGENT_CONFIG_PATH")
            .ok()
            .filter(|path| !path.trim().is_empty())
            .unwrap_or_else(|| AgentConfig::default().config_path);
        Self::load_file(&config_path)
    }

    /// Load the config from a specific node configuration file.
    ///
    /// # Errors
    ///
    /// Returns a figment error when the node configuration file is missing or
    /// invalid, or when another source cannot be read or does not fit.
    pub fn load_file(config_path: &str) -> Result<Self, Box<figment::Error>> {
        let file = NodeConfigFile::load(config_path)?;
        let overrides = NodeConfigOverrides {
            node_id: file.uuid,
            token_id: file.token_id,
            token: file.token,
            panel_url: file.remote.trim_end_matches('/').to_owned(),
            ca_certificate: file.ca_certificate,
            panel_identity: file.panel_identity,
            bind: file.api.bind,
            pki_dir: file.system.pki_dir,
        };
        Figment::from(Serialized::defaults(AgentConfig::default()))
            .merge(Yaml::file("agent.yml"))
            .merge(Serialized::defaults(overrides))
            .merge(Env::prefixed("AGENT_").split("__"))
            .extract()
            .map_err(Box::new)
    }

    /// The bearer token the node sends to the panel and Wings.
    #[must_use]
    pub fn bearer(&self) -> String {
        format!("{}.{}", self.token_id, self.token)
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
        assert!(config.config_path.ends_with("config.yml"));
    }

    #[test]
    fn the_wings_endpoint_is_the_fork_port_not_the_panel() {
        let config = AgentConfig::default();

        assert_eq!(config.wings_url, "http://127.0.0.1:8082");
        assert_ne!(config.wings_url, config.panel_url);
    }

    #[test]
    fn a_node_config_file_populates_identity_and_local_settings() {
        let path = std::env::temp_dir().join(format!(
            "leaf-config-{}-{}.yml",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("a clock")
                .as_nanos()
        ));
        let panel_identity = pq_envelope::IdentityKeypair::generate()
            .expect("panel identity")
            .public();
        let file = NodeConfigFile {
            uuid: "01a29f05-9a48-75b9-8d9f-a6b1d280c2aa".to_owned(),
            token_id: "01a29f05-9a48-75b9-8d9f-a6b1d280c2aa".to_owned(),
            token: "leafnode_secret".to_owned(),
            remote: "https://panel.example.com/".to_owned(),
            ca_certificate: "-----BEGIN CERTIFICATE-----\nfake\n-----END CERTIFICATE-----\n"
                .to_owned(),
            panel_identity: panel_identity.clone(),
            api: NodeConfigFileApi {
                bind: "0.0.0.0:7171".to_owned(),
            },
            system: NodeConfigFileSystem {
                pki_dir: "/var/lib/leaf/pki".to_owned(),
            },
        };
        std::fs::write(
            &path,
            serde_yaml::to_string(&file).expect("serialized node config"),
        )
        .expect("the config file");

        let config = AgentConfig::load_file(path.to_str().expect("a path")).expect("loaded");
        std::fs::remove_file(&path).ok();

        assert_eq!(config.node_id, "01a29f05-9a48-75b9-8d9f-a6b1d280c2aa");
        assert_eq!(config.token_id, "01a29f05-9a48-75b9-8d9f-a6b1d280c2aa");
        assert_eq!(config.token, "leafnode_secret");
        assert_eq!(config.panel_url, "https://panel.example.com");
        assert_eq!(config.bind, "0.0.0.0:7171");
        assert_eq!(config.pki_dir, "/var/lib/leaf/pki");
        assert_eq!(config.panel_identity, Some(panel_identity));
        assert!(
            config
                .bearer()
                .starts_with("01a29f05-9a48-75b9-8d9f-a6b1d280c2aa.")
        );
    }

    #[test]
    fn a_node_config_file_without_panel_identity_is_refused() {
        let path = std::env::temp_dir().join(format!(
            "leaf-config-missing-identity-{}.yml",
            std::process::id()
        ));
        std::fs::write(
            &path,
            "uuid: 01a29f05-9a48-75b9-8d9f-a6b1d280c2aa\n\
             token_id: 01a29f05-9a48-75b9-8d9f-a6b1d280c2aa\n\
             token: leafnode_secret\n\
             remote: https://panel.example.com/\n\
             ca_certificate: fake\n",
        )
        .expect("the config file");

        let error = AgentConfig::load_file(path.to_str().expect("a path"))
            .expect_err("panel_identity is required");
        std::fs::remove_file(&path).ok();
        assert!(error.to_string().contains("panel_identity"), "{error}");
    }

    #[test]
    fn a_missing_node_config_file_is_an_error() {
        let error = AgentConfig::load_file("/nonexistent/leaf/config.yml")
            .expect_err("the file is missing");
        assert!(error.to_string().contains("nonexistent"), "{error}");
    }
}
