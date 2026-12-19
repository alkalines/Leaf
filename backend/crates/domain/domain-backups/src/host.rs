//! Backup hosts: storage schema, encrypted configuration, node associations,
//! host selection, and the backup settings that drive it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use serde::{Deserialize, Serialize};

use crate::destination::BackupHostId;

/// The storage schema a backup host serves.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum BackupHostSchema {
    /// The node's own filesystem.
    NodeLocal,
    /// An S3-compatible bucket.
    S3,
    /// A schema registered by an extension.
    Extension(String),
}

impl BackupHostSchema {
    /// Parse a wire schema name.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the schema is blank.
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(DomainError::validation("schema", "must not be blank"));
        }
        Ok(match trimmed {
            "node_local" => Self::NodeLocal,
            "s3" => Self::S3,
            other => Self::Extension(other.to_owned()),
        })
    }

    /// The wire form of the schema.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::NodeLocal => "node_local",
            Self::S3 => "s3",
            Self::Extension(name) => name,
        }
    }
}

impl fmt::Display for BackupHostSchema {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for BackupHostSchema {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

impl Serialize for BackupHostSchema {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for BackupHostSchema {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// A backup host: where archives live and which nodes may use it.
///
/// The configuration is stored as ciphertext. The adapter that owns the
/// cipher decrypts it, and no read model ever exposes the secret keys.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupHost {
    id: BackupHostId,
    name: String,
    schema: BackupHostSchema,
    configuration_ciphertext: String,
    #[serde(default)]
    nodes: BTreeSet<NodeId>,
}

impl BackupHost {
    /// Register a backup host.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name or the encrypted
    /// configuration is blank.
    pub fn new(
        id: BackupHostId,
        name: String,
        schema: BackupHostSchema,
        configuration_ciphertext: String,
        nodes: impl IntoIterator<Item = NodeId>,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        if configuration_ciphertext.trim().is_empty() {
            return Err(DomainError::validation("configuration", "blank"));
        }
        Ok(Self {
            id,
            name,
            schema,
            configuration_ciphertext,
            nodes: nodes.into_iter().collect(),
        })
    }

    /// The host identifier.
    #[must_use]
    pub fn id(&self) -> BackupHostId {
        self.id
    }

    /// The display name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The storage schema.
    #[must_use]
    pub fn schema(&self) -> &BackupHostSchema {
        &self.schema
    }

    /// The encrypted configuration, for the adapter that decrypts it.
    #[must_use]
    pub fn configuration_ciphertext(&self) -> &str {
        &self.configuration_ciphertext
    }

    /// The nodes allowed to use the host; empty means every node.
    #[must_use]
    pub fn nodes(&self) -> &BTreeSet<NodeId> {
        &self.nodes
    }

    /// Whether the host is global: it names no node and serves as a fallback.
    #[must_use]
    pub fn is_global(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Whether the host is associated with `node`.
    #[must_use]
    pub fn associates_node(&self, node: NodeId) -> bool {
        self.nodes.contains(&node)
    }

    /// Associate one more node.
    pub fn add_node(&mut self, node: NodeId) {
        self.nodes.insert(node);
    }

    /// Replace the node associations.
    pub fn set_nodes(&mut self, nodes: impl IntoIterator<Item = NodeId>) {
        self.nodes = nodes.into_iter().collect();
    }

    /// Rename the host.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn rename(&mut self, name: String) -> Result<(), DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        self.name = name;
        Ok(())
    }

    /// Replace the storage schema.
    pub fn set_schema(&mut self, schema: BackupHostSchema) {
        self.schema = schema;
    }

    /// Replace the encrypted configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the ciphertext is blank.
    pub fn set_configuration_ciphertext(&mut self, ciphertext: String) -> Result<(), DomainError> {
        if ciphertext.trim().is_empty() {
            return Err(DomainError::validation("configuration", "blank"));
        }
        self.configuration_ciphertext = ciphertext;
        Ok(())
    }
}

/// Whether a configuration key names a credential that must never be returned.
#[must_use]
pub fn is_secret_configuration_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    [
        "secret",
        "password",
        "token",
        "credential",
        "private_key",
        "access_key",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// Remove every secret key from a configuration map.
#[must_use]
pub fn redact_configuration(configuration: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    configuration
        .iter()
        .filter(|(key, _)| !is_secret_configuration_key(key))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

/// The hosts a node may use, in deterministic order.
///
/// A node prefers the hosts associated with it. When it has none and random
/// host selection is enabled, a global host with no associations is the
/// fallback; with random selection disabled the node has no usable host.
///
/// # Errors
///
/// Returns [`DomainError::Conflict`] when no host is available for the node.
pub fn eligible_hosts(
    hosts: &[BackupHost],
    node: NodeId,
    random_host_selection: bool,
) -> Result<Vec<&BackupHost>, DomainError> {
    let mut associated: Vec<&BackupHost> = hosts
        .iter()
        .filter(|host| host.associates_node(node))
        .collect();
    associated.sort_by_key(|host| (host.name().to_owned(), host.id()));
    if !associated.is_empty() {
        return Ok(associated);
    }

    if random_host_selection {
        let mut global: Vec<&BackupHost> = hosts.iter().filter(|host| host.is_global()).collect();
        global.sort_by_key(|host| (host.name().to_owned(), host.id()));
        if !global.is_empty() {
            return Ok(global);
        }
    }

    Err(DomainError::conflict(
        "no backup host is available for the server's node",
    ))
}

/// How many backup creations a server may start in one period.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupThrottle {
    limit: u32,
    period_seconds: u64,
}

impl BackupThrottle {
    /// Build a throttle with a positive limit and period.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the limit or period is zero.
    pub fn new(limit: u32, period_seconds: u64) -> Result<Self, DomainError> {
        if limit == 0 {
            return Err(DomainError::validation(
                "backup_throttle_limit",
                "must be positive",
            ));
        }
        if period_seconds == 0 {
            return Err(DomainError::validation(
                "backup_throttle_period",
                "must be positive",
            ));
        }
        Ok(Self {
            limit,
            period_seconds,
        })
    }

    /// The number of creations allowed in the period.
    #[must_use]
    pub fn limit(&self) -> u32 {
        self.limit
    }

    /// The length of the period, in seconds.
    #[must_use]
    pub fn period_seconds(&self) -> u64 {
        self.period_seconds
    }
}

/// The default age, in seconds, after which an in-progress backup is pruned.
pub const DEFAULT_PRUNE_AGE_SECONDS: u64 = 86_400;

fn default_prune_age_seconds() -> u64 {
    DEFAULT_PRUNE_AGE_SECONDS
}

/// The panel's backup host selection, creation throttle, and stale backup
/// pruning settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupSettings {
    #[serde(default)]
    random_host_selection: bool,
    #[serde(default)]
    throttle: Option<BackupThrottle>,
    #[serde(default = "default_prune_age_seconds")]
    prune_age_seconds: u64,
}

impl Default for BackupSettings {
    fn default() -> Self {
        Self {
            random_host_selection: false,
            throttle: None,
            prune_age_seconds: DEFAULT_PRUNE_AGE_SECONDS,
        }
    }
}

impl BackupSettings {
    /// Build settings from their independent parts, using the default prune
    /// age.
    #[must_use]
    pub fn new(random_host_selection: bool, throttle: Option<BackupThrottle>) -> Self {
        Self {
            random_host_selection,
            throttle,
            prune_age_seconds: DEFAULT_PRUNE_AGE_SECONDS,
        }
    }

    /// Whether a node without an associated host may use a global host.
    #[must_use]
    pub fn random_host_selection(&self) -> bool {
        self.random_host_selection
    }

    /// The creation throttle, when configured.
    #[must_use]
    pub fn throttle(&self) -> Option<BackupThrottle> {
        self.throttle
    }

    /// How long an in-progress backup may run before it is pruned.
    #[must_use]
    pub fn prune_age_seconds(&self) -> u64 {
        self.prune_age_seconds
    }

    /// Enable or disable random host selection.
    pub fn set_random_host_selection(&mut self, enabled: bool) {
        self.random_host_selection = enabled;
    }

    /// Replace the creation throttle.
    pub fn set_throttle(&mut self, throttle: Option<BackupThrottle>) {
        self.throttle = throttle;
    }

    /// Replace the prune age.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the age is zero.
    pub fn set_prune_age_seconds(&mut self, seconds: u64) -> Result<(), DomainError> {
        if seconds == 0 {
            return Err(DomainError::validation(
                "prune_age_seconds",
                "must be positive",
            ));
        }
        self.prune_age_seconds = seconds;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(name: &str, schema: BackupHostSchema, nodes: &[NodeId]) -> BackupHost {
        BackupHost::new(
            BackupHostId::new(),
            name.to_owned(),
            schema,
            "ciphertext".to_owned(),
            nodes.iter().copied(),
        )
        .expect("a valid host")
    }

    #[test]
    fn schemas_parse_known_and_extension_names() {
        assert_eq!(
            BackupHostSchema::parse("node_local").expect("known"),
            BackupHostSchema::NodeLocal
        );
        assert_eq!(
            BackupHostSchema::parse("s3").expect("known"),
            BackupHostSchema::S3
        );
        assert_eq!(
            BackupHostSchema::parse("custom").expect("extension"),
            BackupHostSchema::Extension("custom".to_owned())
        );
        assert!(BackupHostSchema::parse("  ").is_err());
    }

    #[test]
    fn associated_host_wins_over_global_fallback() {
        let node = NodeId::new();
        let global = host("global", BackupHostSchema::S3, &[]);
        let associated = host("associated", BackupHostSchema::NodeLocal, &[node]);
        let hosts = vec![global, associated.clone()];

        let eligible = eligible_hosts(&hosts, node, true).expect("a host");
        assert_eq!(eligible.len(), 1);
        assert_eq!(eligible[0].id(), associated.id());
    }

    #[test]
    fn global_host_requires_random_selection() {
        let node = NodeId::new();
        let global = host("global", BackupHostSchema::S3, &[]);
        let hosts = vec![global];

        assert!(eligible_hosts(&hosts, node, false).is_err());
        let eligible = eligible_hosts(&hosts, node, true).expect("the fallback host");
        assert_eq!(eligible.len(), 1);
    }

    #[test]
    fn secret_configuration_keys_are_redacted() {
        let mut configuration = BTreeMap::new();
        configuration.insert("bucket".to_owned(), "leaf".to_owned());
        configuration.insert("secret_key".to_owned(), "shh".to_owned());
        configuration.insert("access_key".to_owned(), "id".to_owned());

        let visible = redact_configuration(&configuration);
        assert_eq!(visible.get("bucket").map(String::as_str), Some("leaf"));
        assert!(!visible.contains_key("secret_key"));
        assert!(!visible.contains_key("access_key"));
    }

    #[test]
    fn throttle_requires_positive_limit_and_period() {
        assert!(BackupThrottle::new(0, 60).is_err());
        assert!(BackupThrottle::new(1, 0).is_err());
        let throttle = BackupThrottle::new(2, 60).expect("valid");
        assert_eq!(throttle.limit(), 2);
        assert_eq!(throttle.period_seconds(), 60);
    }

    #[test]
    fn settings_default_and_validate_the_prune_age() {
        let settings = BackupSettings::default();
        assert_eq!(settings.prune_age_seconds(), DEFAULT_PRUNE_AGE_SECONDS);
        let mut settings = BackupSettings::new(false, None);
        assert!(settings.set_prune_age_seconds(0).is_err());
        settings.set_prune_age_seconds(60).expect("a positive age");
        assert_eq!(settings.prune_age_seconds(), 60);
    }
}
