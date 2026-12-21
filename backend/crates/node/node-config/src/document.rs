//! Panel-owned desired configuration document: schema, validation, and digest.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fmt::Write as _;
use std::net::IpAddr;
use std::path::{Path, PathBuf};

use ipnet::IpNet;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::error::FieldError;
use crate::secret::{contains_secret_value, redacted};

/// The purposes a named data root can serve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataRootPurpose {
    /// Game and machine volumes.
    Volumes,
    /// Backups.
    Backups,
    /// Archives.
    Archives,
    /// Temporary working data.
    Temp,
    /// Media files.
    Media,
}

impl DataRootPurpose {
    /// Returns the snake-case name used in configuration documents.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Volumes => "volumes",
            Self::Backups => "backups",
            Self::Archives => "archives",
            Self::Temp => "temp",
            Self::Media => "media",
        }
    }
}

/// A named, purpose-scoped directory on the node.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataRoot {
    name: String,
    path: PathBuf,
    purposes: Vec<DataRootPurpose>,
    #[serde(default)]
    reserve_bytes: Option<u64>,
}

impl fmt::Debug for DataRoot {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path = self.path.to_string_lossy();
        formatter
            .debug_struct("DataRoot")
            .field("name", &redacted(&self.name))
            .field("path", &redacted(&path))
            .field("purposes", &self.purposes)
            .field("reserve_bytes", &self.reserve_bytes)
            .finish()
    }
}

impl DataRoot {
    /// Creates a data root after validating its fields.
    ///
    /// # Errors
    /// Returns field errors when the name or path is blank, the purposes list
    /// is empty or repeats a purpose, or a string contains a secret value.
    pub fn new(
        name: impl Into<String>,
        path: impl Into<PathBuf>,
        purposes: Vec<DataRootPurpose>,
        reserve_bytes: Option<u64>,
    ) -> Result<Self, Vec<FieldError>> {
        let root = Self {
            name: name.into(),
            path: path.into(),
            purposes,
            reserve_bytes,
        };
        let errors = root.validate_fields();
        if errors.is_empty() {
            Ok(root)
        } else {
            Err(errors)
        }
    }

    /// The root name referenced by pools and placement.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The directory backing this root.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The purposes this root serves.
    #[must_use]
    pub fn purposes(&self) -> &[DataRootPurpose] {
        &self.purposes
    }

    /// The capacity reserved on this root, when set.
    #[must_use]
    pub fn reserve_bytes(&self) -> Option<u64> {
        self.reserve_bytes
    }

    /// Validates the root's own fields with unprefixed field paths.
    pub(crate) fn validate_fields(&self) -> Vec<FieldError> {
        let mut errors = Vec::new();
        validate_non_blank(&mut errors, "name", &self.name);
        validate_path(&mut errors, "path", &self.path);
        if self.purposes.is_empty() {
            errors.push(FieldError::invalid(
                "purposes",
                "at least one purpose is required",
            ));
        }
        let mut seen = HashSet::new();
        for purpose in &self.purposes {
            if !seen.insert(*purpose) {
                errors.push(FieldError::invalid(
                    "purposes",
                    format!("duplicate purpose `{}`", purpose.as_str()),
                ));
            }
        }
        errors
    }
}

/// A storage pool bound to a data root.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoolSpec {
    name: String,
    data_root: String,
    driver: String,
}

impl fmt::Debug for PoolSpec {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PoolSpec")
            .field("name", &redacted(&self.name))
            .field("data_root", &redacted(&self.data_root))
            .field("driver", &redacted(&self.driver))
            .finish()
    }
}

impl PoolSpec {
    /// Creates a pool binding after validating its fields.
    ///
    /// # Errors
    /// Returns field errors when a field is blank or contains a secret value.
    pub fn new(
        name: impl Into<String>,
        data_root: impl Into<String>,
        driver: impl Into<String>,
    ) -> Result<Self, Vec<FieldError>> {
        let pool = Self {
            name: name.into(),
            data_root: data_root.into(),
            driver: driver.into(),
        };
        let errors = pool.validate_fields();
        if errors.is_empty() {
            Ok(pool)
        } else {
            Err(errors)
        }
    }

    /// The pool name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The name of the data root the pool is bound to.
    #[must_use]
    pub fn data_root(&self) -> &str {
        &self.data_root
    }

    /// The Incus storage driver.
    #[must_use]
    pub fn driver(&self) -> &str {
        &self.driver
    }

    /// Validates the pool's own fields with unprefixed field paths.
    pub(crate) fn validate_fields(&self) -> Vec<FieldError> {
        let mut errors = Vec::new();
        validate_non_blank(&mut errors, "name", &self.name);
        validate_non_blank(&mut errors, "data_root", &self.data_root);
        validate_non_blank(&mut errors, "driver", &self.driver);
        errors
    }
}

/// A subnet the node allocates instance addresses from.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkSpec {
    name: String,
    #[serde(with = "cidr_serde")]
    cidr: IpNet,
    #[serde(default)]
    gateway: Option<IpAddr>,
}

impl fmt::Debug for NetworkSpec {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NetworkSpec")
            .field("name", &redacted(&self.name))
            .field("cidr", &self.cidr)
            .field("gateway", &self.gateway)
            .finish()
    }
}

impl NetworkSpec {
    /// Creates a network after validating its fields.
    ///
    /// # Errors
    /// Returns field errors when the name is blank, contains a secret value,
    /// or the gateway lies outside the subnet.
    pub fn new(
        name: impl Into<String>,
        cidr: IpNet,
        gateway: Option<IpAddr>,
    ) -> Result<Self, Vec<FieldError>> {
        let network = Self {
            name: name.into(),
            cidr,
            gateway,
        };
        let errors = network.validate_fields();
        if errors.is_empty() {
            Ok(network)
        } else {
            Err(errors)
        }
    }

    /// The network name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The subnet in CIDR notation.
    #[must_use]
    pub fn cidr(&self) -> IpNet {
        self.cidr
    }

    /// The gateway address inside the subnet, when set.
    #[must_use]
    pub fn gateway(&self) -> Option<IpAddr> {
        self.gateway
    }

    /// Validates the network's own fields with unprefixed field paths.
    pub(crate) fn validate_fields(&self) -> Vec<FieldError> {
        let mut errors = Vec::new();
        validate_non_blank(&mut errors, "name", &self.name);
        if let Some(gateway) = self.gateway
            && !self.cidr.contains(&gateway)
        {
            errors.push(FieldError::invalid(
                "gateway",
                format!("gateway {gateway} is outside subnet {}", self.cidr),
            ));
        }
        errors
    }
}

/// Named feature toggles for the node firewall.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirewallToggles {
    nat: bool,
    forwarding: bool,
}

impl FirewallToggles {
    /// Builds the firewall feature toggles.
    #[must_use]
    pub fn new(nat: bool, forwarding: bool) -> Self {
        Self { nat, forwarding }
    }

    /// Whether source NAT through the uplink is enabled.
    #[must_use]
    pub fn nat(self) -> bool {
        self.nat
    }

    /// Whether forwarding to instances is enabled.
    #[must_use]
    pub fn forwarding(self) -> bool {
        self.forwarding
    }
}

/// Firewall settings taken from the desired document.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirewallConfig {
    uplink: String,
    enabled: bool,
    toggles: FirewallToggles,
}

impl fmt::Debug for FirewallConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FirewallConfig")
            .field("uplink", &redacted(&self.uplink))
            .field("enabled", &self.enabled)
            .field("toggles", &self.toggles)
            .finish()
    }
}

impl FirewallConfig {
    /// Creates firewall settings after validating them.
    ///
    /// # Errors
    /// Returns field errors when the uplink is blank, not a valid interface
    /// name, or contains a secret value.
    pub fn new(
        uplink: impl Into<String>,
        enabled: bool,
        toggles: FirewallToggles,
    ) -> Result<Self, Vec<FieldError>> {
        let firewall = Self {
            uplink: uplink.into(),
            enabled,
            toggles,
        };
        let errors = firewall.validate_fields();
        if errors.is_empty() {
            Ok(firewall)
        } else {
            Err(errors)
        }
    }

    /// The egress interface the firewall source-NATs through.
    #[must_use]
    pub fn uplink(&self) -> &str {
        &self.uplink
    }

    /// Whether firewall enforcement is enabled.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// The firewall feature toggles.
    #[must_use]
    pub fn toggles(&self) -> FirewallToggles {
        self.toggles
    }

    /// Validates the firewall settings with unprefixed field paths.
    pub(crate) fn validate_fields(&self) -> Vec<FieldError> {
        let mut errors = Vec::new();
        if self.uplink.trim().is_empty() {
            errors.push(FieldError::invalid("uplink", "must not be blank"));
        } else if contains_secret_value(&self.uplink) {
            errors.push(FieldError::invalid(
                "uplink",
                "must not contain a secret value",
            ));
        } else if !is_valid_interface_name(&self.uplink) {
            errors.push(FieldError::invalid(
                "uplink",
                format!("`{}` is not a valid interface name", self.uplink),
            ));
        }
        errors
    }
}

/// `UPnP` IGD responder settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpnpConfig {
    enabled: bool,
    max_ttl_seconds: u32,
}

impl UpnpConfig {
    /// Creates `UPnP` settings after validating them.
    ///
    /// # Errors
    /// Returns a field error when `UPnP` is enabled with a zero TTL.
    pub fn new(enabled: bool, max_ttl_seconds: u32) -> Result<Self, Vec<FieldError>> {
        let upnp = Self {
            enabled,
            max_ttl_seconds,
        };
        let errors = upnp.validate_fields();
        if errors.is_empty() {
            Ok(upnp)
        } else {
            Err(errors)
        }
    }

    /// Whether the `UPnP` responder is enabled.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// The longest dynamic mapping lease the responder grants.
    #[must_use]
    pub fn max_ttl_seconds(&self) -> u32 {
        self.max_ttl_seconds
    }

    /// Validates the `UPnP` settings with unprefixed field paths.
    pub(crate) fn validate_fields(&self) -> Vec<FieldError> {
        let mut errors = Vec::new();
        if self.enabled && self.max_ttl_seconds == 0 {
            errors.push(FieldError::invalid(
                "max_ttl_seconds",
                "must be greater than zero when UPnP is enabled",
            ));
        }
        errors
    }
}

/// Typed feature settings owned by the panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeaturesConfig {
    upnp: UpnpConfig,
}

impl FeaturesConfig {
    /// Builds feature settings from their sections.
    #[must_use]
    pub fn new(upnp: UpnpConfig) -> Self {
        Self { upnp }
    }

    /// The `UPnP` settings.
    #[must_use]
    pub fn upnp(&self) -> &UpnpConfig {
        &self.upnp
    }

    /// Validates the feature settings with unprefixed field paths.
    pub(crate) fn validate_fields(&self) -> Vec<FieldError> {
        self.upnp
            .validate_fields()
            .into_iter()
            .map(|error| error.with_prefix("upnp"))
            .collect()
    }
}

/// The last desired configuration document accepted by the node.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesiredConfig {
    revision: u64,
    #[serde(default)]
    digest: String,
    data_roots: Vec<DataRoot>,
    pools: Vec<PoolSpec>,
    networks: Vec<NetworkSpec>,
    firewall: FirewallConfig,
    features: FeaturesConfig,
}

impl fmt::Debug for DesiredConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DesiredConfig")
            .field("revision", &self.revision)
            .field("digest", &redacted(&self.digest))
            .field("data_roots", &self.data_roots)
            .field("pools", &self.pools)
            .field("networks", &self.networks)
            .field("firewall", &self.firewall)
            .field("features", &self.features)
            .finish()
    }
}

impl DesiredConfig {
    /// Builds a desired document and validates it without a previous revision.
    ///
    /// # Errors
    /// Returns the structured field errors reported by [`Self::validate`].
    pub fn new(
        revision: u64,
        data_roots: Vec<DataRoot>,
        pools: Vec<PoolSpec>,
        networks: Vec<NetworkSpec>,
        firewall: FirewallConfig,
        features: FeaturesConfig,
    ) -> Result<Self, Vec<FieldError>> {
        let document = Self {
            revision,
            digest: String::new(),
            data_roots,
            pools,
            networks,
            firewall,
            features,
        };
        document.validate(None)?;
        Ok(document)
    }

    /// The panel-owned revision number.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The digest stored with the accepted document.
    ///
    /// Incoming documents may leave this empty; the store fills it with
    /// [`Self::digest`] when the document is accepted.
    #[must_use]
    pub fn stored_digest(&self) -> &str {
        &self.digest
    }

    /// The named data roots.
    #[must_use]
    pub fn data_roots(&self) -> &[DataRoot] {
        &self.data_roots
    }

    /// The storage pools.
    #[must_use]
    pub fn pools(&self) -> &[PoolSpec] {
        &self.pools
    }

    /// The network subnets.
    #[must_use]
    pub fn networks(&self) -> &[NetworkSpec] {
        &self.networks
    }

    /// The firewall settings.
    #[must_use]
    pub fn firewall(&self) -> &FirewallConfig {
        &self.firewall
    }

    /// The feature settings.
    #[must_use]
    pub fn features(&self) -> &FeaturesConfig {
        &self.features
    }

    /// Records the computed digest on the document.
    pub(crate) fn set_digest(&mut self, digest: String) {
        self.digest = digest;
    }

    /// Computes the canonical SHA-256 digest of this desired document.
    ///
    /// The digest covers every desired field except `digest` itself. It is
    /// derived from the parsed document, so input YAML key order and
    /// whitespace do not affect it.
    #[must_use]
    pub fn digest(&self) -> String {
        let canonical = self.canonical_bytes();
        hex::encode(Sha256::digest(&canonical))
    }

    /// Validates the document against the schema and an optional previous
    /// accepted document.
    ///
    /// # Errors
    /// Returns one [`FieldError`] per rejected field. A pool whose driver
    /// differs from `previous` is reported with
    /// [`crate::FieldErrorKind::RestartRequired`].
    pub fn validate(&self, previous: Option<&Self>) -> Result<(), Vec<FieldError>> {
        let mut errors = Vec::new();
        self.validate_data_roots(&mut errors);
        self.validate_pools(previous, &mut errors);
        self.validate_networks(&mut errors);
        errors.extend(
            self.firewall
                .validate_fields()
                .into_iter()
                .map(|error| error.with_prefix("firewall")),
        );
        errors.extend(
            self.features
                .validate_fields()
                .into_iter()
                .map(|error| error.with_prefix("features")),
        );
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    fn validate_data_roots(&self, errors: &mut Vec<FieldError>) {
        let mut names = HashSet::new();
        for (index, root) in self.data_roots.iter().enumerate() {
            let prefix = format!("data_roots[{index}]");
            errors.extend(
                root.validate_fields()
                    .into_iter()
                    .map(|error| error.with_prefix(&prefix)),
            );
            if !names.insert(root.name.as_str()) {
                errors.push(FieldError::invalid(
                    format!("{prefix}.name"),
                    format!("duplicate data root name `{}`", root.name),
                ));
            }
        }
    }

    fn validate_pools(&self, previous: Option<&Self>, errors: &mut Vec<FieldError>) {
        let roots: HashSet<&str> = self
            .data_roots
            .iter()
            .map(|root| root.name.as_str())
            .collect();
        let previous_drivers: HashMap<&str, &str> = match previous {
            Some(document) => document
                .pools
                .iter()
                .map(|pool| (pool.name.as_str(), pool.driver.as_str()))
                .collect(),
            None => HashMap::new(),
        };
        let mut names = HashSet::new();
        for (index, pool) in self.pools.iter().enumerate() {
            let prefix = format!("pools[{index}]");
            errors.extend(
                pool.validate_fields()
                    .into_iter()
                    .map(|error| error.with_prefix(&prefix)),
            );
            if !names.insert(pool.name.as_str()) {
                errors.push(FieldError::invalid(
                    format!("{prefix}.name"),
                    format!("duplicate pool name `{}`", pool.name),
                ));
            }
            if !roots.contains(pool.data_root.as_str()) {
                errors.push(FieldError::invalid(
                    format!("{prefix}.data_root"),
                    format!("unknown data root `{}`", pool.data_root),
                ));
            }
            if let Some(previous_driver) = previous_drivers.get(pool.name.as_str())
                && *previous_driver != pool.driver.as_str()
            {
                errors.push(FieldError::restart_required(
                    format!("{prefix}.driver"),
                    format!(
                        "changing the driver of pool `{}` requires a restart",
                        pool.name
                    ),
                ));
            }
        }
    }

    fn validate_networks(&self, errors: &mut Vec<FieldError>) {
        let mut names = HashSet::new();
        for (index, network) in self.networks.iter().enumerate() {
            let prefix = format!("networks[{index}]");
            errors.extend(
                network
                    .validate_fields()
                    .into_iter()
                    .map(|error| error.with_prefix(&prefix)),
            );
            if !names.insert(network.name.as_str()) {
                errors.push(FieldError::invalid(
                    format!("{prefix}.name"),
                    format!("duplicate network name `{}`", network.name),
                ));
            }
            for (earlier_index, earlier) in self.networks.iter().enumerate().take(index) {
                if subnets_overlap(&earlier.cidr, &network.cidr) {
                    errors.push(FieldError::invalid(
                        format!("{prefix}.cidr"),
                        format!(
                            "subnet {} overlaps subnet {} at networks[{earlier_index}]",
                            network.cidr, earlier.cidr
                        ),
                    ));
                }
            }
        }
    }

    /// Encodes every desired field into an unambiguous canonical byte string.
    fn canonical_bytes(&self) -> Vec<u8> {
        let mut out = String::new();
        out.push_str("leaf.node-desired.v1\n");
        let _ = writeln!(out, "revision={}", self.revision);
        let _ = writeln!(out, "data_roots={}", self.data_roots.len());
        for root in &self.data_roots {
            out.push_str("root\n");
            push_canonical_str(&mut out, "name", &root.name);
            push_canonical_str(&mut out, "path", &root.path.to_string_lossy());
            let _ = writeln!(out, "reserve_bytes={:?}", root.reserve_bytes);
            let _ = writeln!(out, "purposes={}", root.purposes.len());
            for purpose in &root.purposes {
                push_canonical_str(&mut out, "purpose", purpose.as_str());
            }
        }
        let _ = writeln!(out, "pools={}", self.pools.len());
        for pool in &self.pools {
            out.push_str("pool\n");
            push_canonical_str(&mut out, "name", &pool.name);
            push_canonical_str(&mut out, "data_root", &pool.data_root);
            push_canonical_str(&mut out, "driver", &pool.driver);
        }
        let _ = writeln!(out, "networks={}", self.networks.len());
        for network in &self.networks {
            out.push_str("network\n");
            push_canonical_str(&mut out, "name", &network.name);
            push_canonical_str(&mut out, "cidr", &network.cidr.to_string());
            let gateway = network
                .gateway
                .map_or_else(String::new, |address| address.to_string());
            push_canonical_str(&mut out, "gateway", &gateway);
        }
        out.push_str("firewall\n");
        push_canonical_str(&mut out, "uplink", &self.firewall.uplink);
        let _ = writeln!(out, "enabled={}", self.firewall.enabled);
        let _ = writeln!(out, "nat={}", self.firewall.toggles.nat);
        let _ = writeln!(out, "forwarding={}", self.firewall.toggles.forwarding);
        out.push_str("features\n");
        let _ = writeln!(out, "upnp_enabled={}", self.features.upnp.enabled);
        let _ = writeln!(
            out,
            "upnp_max_ttl_seconds={}",
            self.features.upnp.max_ttl_seconds
        );
        out.into_bytes()
    }
}

/// Appends a length-prefixed `key=value` line so adjacent values cannot run
/// together.
fn push_canonical_str(out: &mut String, key: &str, value: &str) {
    let _ = writeln!(out, "{key}={}:{value}", value.len());
}

/// Whether two subnets overlap, in either direction.
fn subnets_overlap(first: &IpNet, second: &IpNet) -> bool {
    first.contains(second) || second.contains(first)
}

/// Whether `name` is a valid Linux interface name.
fn is_valid_interface_name(name: &str) -> bool {
    name.len() <= 15
        && name.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_' | '@')
        })
}

/// Rejects a blank string or one that looks like an embedded secret.
pub(crate) fn validate_non_blank(errors: &mut Vec<FieldError>, field: &str, value: &str) {
    if value.trim().is_empty() {
        errors.push(FieldError::invalid(field, "must not be blank"));
    } else if contains_secret_value(value) {
        errors.push(FieldError::invalid(
            field,
            "must not contain a secret value",
        ));
    }
}

/// Rejects a blank path or one that looks like an embedded secret.
pub(crate) fn validate_path(errors: &mut Vec<FieldError>, field: &str, path: &Path) {
    validate_non_blank(errors, field, &path.to_string_lossy());
}

/// Serializes an [`IpNet`] as a CIDR string without enabling `ipnet`'s serde
/// feature across the workspace.
mod cidr_serde {
    use ipnet::IpNet;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(cidr: &IpNet, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(cidr)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<IpNet, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}
