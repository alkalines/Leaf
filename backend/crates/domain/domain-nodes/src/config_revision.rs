//! Desired node configuration revisions, apply status, and apply reports.
//!
//! The panel owns the desired document: named data roots, pools bound to
//! roots, networks, firewall settings, and feature toggles. Each change is
//! stored as a numbered revision with a canonical SHA-256 digest and the
//! apply status the node reported for it.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::net::IpAddr;
use std::path::{Path, PathBuf};

use ipnet::IpNet;
use jiff::Timestamp;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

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

/// The category of a configuration field error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigFieldErrorKind {
    /// The value is invalid and cannot be applied.
    Invalid,
    /// The value is valid but requires a node restart to take effect.
    RestartRequired,
}

/// One structured validation failure tied to a configuration field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigFieldError {
    field: String,
    reason: String,
    kind: ConfigFieldErrorKind,
}

impl ConfigFieldError {
    /// Builds an invalid-value error for `field`.
    #[must_use]
    pub fn invalid(field: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            reason: reason.into(),
            kind: ConfigFieldErrorKind::Invalid,
        }
    }

    /// Builds a restart-required error for `field`.
    #[must_use]
    pub fn restart_required(field: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            reason: reason.into(),
            kind: ConfigFieldErrorKind::RestartRequired,
        }
    }

    /// Dotted path of the offending field, such as `pools[0].driver`.
    #[must_use]
    pub fn field(&self) -> &str {
        &self.field
    }

    /// Human-readable reason the field was rejected.
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }

    /// Whether the field needs a restart rather than a corrected value.
    #[must_use]
    pub fn kind(&self) -> ConfigFieldErrorKind {
        self.kind
    }

    /// Returns this error with `prefix` prepended to its field path.
    fn with_prefix(self, prefix: &str) -> Self {
        Self {
            field: format!("{prefix}.{}", self.field),
            ..self
        }
    }
}

/// A named, purpose-scoped directory on the node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataRoot {
    name: String,
    path: PathBuf,
    purposes: Vec<DataRootPurpose>,
    #[serde(default)]
    reserve_bytes: Option<u64>,
}

impl DataRoot {
    /// Creates a data root after validating its fields.
    ///
    /// # Errors
    ///
    /// Returns field errors when the name or path is blank or the purposes
    /// list is empty or repeats a purpose.
    pub fn new(
        name: impl Into<String>,
        path: impl Into<PathBuf>,
        purposes: Vec<DataRootPurpose>,
        reserve_bytes: Option<u64>,
    ) -> Result<Self, Vec<ConfigFieldError>> {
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

    fn validate_fields(&self) -> Vec<ConfigFieldError> {
        let mut errors = Vec::new();
        validate_non_blank(&mut errors, "name", &self.name);
        validate_non_blank(&mut errors, "path", &self.path.to_string_lossy());
        if self.purposes.is_empty() {
            errors.push(ConfigFieldError::invalid(
                "purposes",
                "at least one purpose is required",
            ));
        }
        let mut seen = HashSet::new();
        for purpose in &self.purposes {
            if !seen.insert(*purpose) {
                errors.push(ConfigFieldError::invalid(
                    "purposes",
                    format!("duplicate purpose `{}`", purpose.as_str()),
                ));
            }
        }
        errors
    }
}

/// A storage pool bound to a data root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoolSpec {
    name: String,
    data_root: String,
    driver: String,
}

impl PoolSpec {
    /// Creates a pool binding after validating its fields.
    ///
    /// # Errors
    ///
    /// Returns field errors when a field is blank.
    pub fn new(
        name: impl Into<String>,
        data_root: impl Into<String>,
        driver: impl Into<String>,
    ) -> Result<Self, Vec<ConfigFieldError>> {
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

    /// The storage driver.
    #[must_use]
    pub fn driver(&self) -> &str {
        &self.driver
    }

    fn validate_fields(&self) -> Vec<ConfigFieldError> {
        let mut errors = Vec::new();
        validate_non_blank(&mut errors, "name", &self.name);
        validate_non_blank(&mut errors, "data_root", &self.data_root);
        validate_non_blank(&mut errors, "driver", &self.driver);
        errors
    }
}

/// A subnet the node allocates instance addresses from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkSpec {
    name: String,
    #[serde(with = "cidr_serde")]
    cidr: IpNet,
    #[serde(default)]
    gateway: Option<IpAddr>,
}

impl NetworkSpec {
    /// Creates a network after validating its fields.
    ///
    /// # Errors
    ///
    /// Returns field errors when the name is blank or the gateway lies outside
    /// the subnet.
    pub fn new(
        name: impl Into<String>,
        cidr: IpNet,
        gateway: Option<IpAddr>,
    ) -> Result<Self, Vec<ConfigFieldError>> {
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

    fn validate_fields(&self) -> Vec<ConfigFieldError> {
        let mut errors = Vec::new();
        validate_non_blank(&mut errors, "name", &self.name);
        if let Some(gateway) = self.gateway
            && !self.cidr.contains(&gateway)
        {
            errors.push(ConfigFieldError::invalid(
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirewallConfig {
    uplink: String,
    enabled: bool,
    toggles: FirewallToggles,
}

impl FirewallConfig {
    /// Creates firewall settings after validating them.
    ///
    /// # Errors
    ///
    /// Returns a field error when the uplink is blank or not a valid interface
    /// name.
    pub fn new(
        uplink: impl Into<String>,
        enabled: bool,
        toggles: FirewallToggles,
    ) -> Result<Self, Vec<ConfigFieldError>> {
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

    fn validate_fields(&self) -> Vec<ConfigFieldError> {
        let mut errors = Vec::new();
        if self.uplink.trim().is_empty() {
            errors.push(ConfigFieldError::invalid("uplink", "must not be blank"));
        } else if !is_valid_interface_name(&self.uplink) {
            errors.push(ConfigFieldError::invalid(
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
    ///
    /// Returns a field error when `UPnP` is enabled with a zero TTL.
    pub fn new(enabled: bool, max_ttl_seconds: u32) -> Result<Self, Vec<ConfigFieldError>> {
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

    fn validate_fields(&self) -> Vec<ConfigFieldError> {
        let mut errors = Vec::new();
        if self.enabled && self.max_ttl_seconds == 0 {
            errors.push(ConfigFieldError::invalid(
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

    fn validate_fields(&self) -> Vec<ConfigFieldError> {
        self.upnp
            .validate_fields()
            .into_iter()
            .map(|error| error.with_prefix("upnp"))
            .collect()
    }
}

/// Desired configuration fields before the service assigns a revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesiredConfigDraft {
    data_roots: Vec<DataRoot>,
    pools: Vec<PoolSpec>,
    networks: Vec<NetworkSpec>,
    firewall: FirewallConfig,
    features: FeaturesConfig,
}

impl DesiredConfigDraft {
    /// Builds a draft after validating every field.
    ///
    /// # Errors
    ///
    /// Returns structured field errors for the first document rule the fields
    /// break, such as duplicate root names, an unknown root, overlapping
    /// subnets, or an invalid firewall uplink.
    pub fn new(
        data_roots: Vec<DataRoot>,
        pools: Vec<PoolSpec>,
        networks: Vec<NetworkSpec>,
        firewall: FirewallConfig,
        features: FeaturesConfig,
    ) -> Result<Self, Vec<ConfigFieldError>> {
        let errors = validate_document_fields(&data_roots, &pools, &networks, &firewall, &features);
        if errors.is_empty() {
            Ok(Self {
                data_roots,
                pools,
                networks,
                firewall,
                features,
            })
        } else {
            Err(errors)
        }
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

    /// Builds the desired document for `revision` with its computed digest.
    #[must_use]
    pub fn document(&self, revision: u64) -> DesiredNodeConfig {
        let mut document = DesiredNodeConfig {
            revision,
            digest: String::new(),
            data_roots: self.data_roots.clone(),
            pools: self.pools.clone(),
            networks: self.networks.clone(),
            firewall: self.firewall.clone(),
            features: self.features.clone(),
        };
        document.digest = document.compute_digest();
        document
    }
}

/// The panel-owned desired configuration document for one revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesiredNodeConfig {
    revision: u64,
    #[serde(default)]
    digest: String,
    data_roots: Vec<DataRoot>,
    pools: Vec<PoolSpec>,
    networks: Vec<NetworkSpec>,
    firewall: FirewallConfig,
    features: FeaturesConfig,
}

impl DesiredNodeConfig {
    /// Builds a desired document, validates it, and computes its digest.
    ///
    /// # Errors
    ///
    /// Returns structured field errors when the revision is zero or any field
    /// breaks the document rules.
    pub fn new(
        revision: u64,
        data_roots: Vec<DataRoot>,
        pools: Vec<PoolSpec>,
        networks: Vec<NetworkSpec>,
        firewall: FirewallConfig,
        features: FeaturesConfig,
    ) -> Result<Self, Vec<ConfigFieldError>> {
        let mut document = Self {
            revision,
            digest: String::new(),
            data_roots,
            pools,
            networks,
            firewall,
            features,
        };
        let mut errors = Vec::new();
        if revision == 0 {
            errors.push(ConfigFieldError::invalid(
                "revision",
                "must be greater than zero",
            ));
        }
        errors.extend(validate_document_fields(
            &document.data_roots,
            &document.pools,
            &document.networks,
            &document.firewall,
            &document.features,
        ));
        if errors.is_empty() {
            document.digest = document.compute_digest();
            Ok(document)
        } else {
            Err(errors)
        }
    }

    /// The panel-owned revision number.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The canonical SHA-256 digest of this desired document, as lowercase hex.
    #[must_use]
    pub fn digest(&self) -> &str {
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

    /// Validates the fields and checks that the stored digest matches them.
    ///
    /// # Errors
    ///
    /// Returns structured field errors for invalid fields or a digest that does
    /// not match the document.
    pub fn validate(&self) -> Result<(), Vec<ConfigFieldError>> {
        let mut errors = Vec::new();
        if self.revision == 0 {
            errors.push(ConfigFieldError::invalid(
                "revision",
                "must be greater than zero",
            ));
        }
        errors.extend(validate_document_fields(
            &self.data_roots,
            &self.pools,
            &self.networks,
            &self.firewall,
            &self.features,
        ));
        if self.digest != self.compute_digest() {
            errors.push(ConfigFieldError::invalid(
                "digest",
                "stored digest does not match the document",
            ));
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// Computes the canonical SHA-256 digest of this desired document.
    ///
    /// The digest covers the revision and every desired field except `digest`
    /// itself, so document key order and whitespace never affect it.
    fn compute_digest(&self) -> String {
        let canonical = self.canonical_bytes();
        hex::encode(Sha256::digest(&canonical))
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

/// Validates every desired field with prefixed field paths.
fn validate_document_fields(
    data_roots: &[DataRoot],
    pools: &[PoolSpec],
    networks: &[NetworkSpec],
    firewall: &FirewallConfig,
    features: &FeaturesConfig,
) -> Vec<ConfigFieldError> {
    let mut errors = Vec::new();
    validate_data_roots(data_roots, &mut errors);
    validate_pools(data_roots, pools, &mut errors);
    validate_networks(networks, &mut errors);
    errors.extend(
        firewall
            .validate_fields()
            .into_iter()
            .map(|error| error.with_prefix("firewall")),
    );
    errors.extend(
        features
            .validate_fields()
            .into_iter()
            .map(|error| error.with_prefix("features")),
    );
    errors
}

fn validate_data_roots(data_roots: &[DataRoot], errors: &mut Vec<ConfigFieldError>) {
    let mut names = HashSet::new();
    for (index, root) in data_roots.iter().enumerate() {
        let prefix = format!("data_roots[{index}]");
        errors.extend(
            root.validate_fields()
                .into_iter()
                .map(|error| error.with_prefix(&prefix)),
        );
        if !names.insert(root.name.as_str()) {
            errors.push(ConfigFieldError::invalid(
                format!("{prefix}.name"),
                format!("duplicate data root name `{}`", root.name),
            ));
        }
    }
}

fn validate_pools(data_roots: &[DataRoot], pools: &[PoolSpec], errors: &mut Vec<ConfigFieldError>) {
    let roots: HashSet<&str> = data_roots.iter().map(|root| root.name.as_str()).collect();
    let mut names = HashSet::new();
    for (index, pool) in pools.iter().enumerate() {
        let prefix = format!("pools[{index}]");
        errors.extend(
            pool.validate_fields()
                .into_iter()
                .map(|error| error.with_prefix(&prefix)),
        );
        if !names.insert(pool.name.as_str()) {
            errors.push(ConfigFieldError::invalid(
                format!("{prefix}.name"),
                format!("duplicate pool name `{}`", pool.name),
            ));
        }
        if !roots.contains(pool.data_root.as_str()) {
            errors.push(ConfigFieldError::invalid(
                format!("{prefix}.data_root"),
                format!("unknown data root `{}`", pool.data_root),
            ));
        }
    }
}

fn validate_networks(networks: &[NetworkSpec], errors: &mut Vec<ConfigFieldError>) {
    let mut names = HashSet::new();
    for (index, network) in networks.iter().enumerate() {
        let prefix = format!("networks[{index}]");
        errors.extend(
            network
                .validate_fields()
                .into_iter()
                .map(|error| error.with_prefix(&prefix)),
        );
        if !names.insert(network.name.as_str()) {
            errors.push(ConfigFieldError::invalid(
                format!("{prefix}.name"),
                format!("duplicate network name `{}`", network.name),
            ));
        }
        for (earlier_index, earlier) in networks.iter().enumerate().take(index) {
            if subnets_overlap(&earlier.cidr, &network.cidr) {
                errors.push(ConfigFieldError::invalid(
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

/// The status of applying a desired revision on its node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RevisionApplyStatus {
    /// The revision is stored and has not been applied.
    Pending,
    /// The node applied the revision.
    Applied,
    /// A subsystem could not roll back and the node is degraded.
    Degraded {
        /// Why the node is degraded.
        reason: String,
    },
    /// The revision needs a node restart and was rejected.
    RestartRequired {
        /// Which fields require a restart.
        reason: String,
    },
    /// The node rejected or failed to apply the revision.
    Failed {
        /// Why the revision failed.
        reason: String,
    },
}

impl RevisionApplyStatus {
    /// The stable snake-case name used in storage and reports.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Applied => "applied",
            Self::Degraded { .. } => "degraded",
            Self::RestartRequired { .. } => "restart_required",
            Self::Failed { .. } => "failed",
        }
    }

    /// The reason carried by a non-success status, when it has one.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Pending | Self::Applied => None,
            Self::Degraded { reason }
            | Self::RestartRequired { reason }
            | Self::Failed { reason } => Some(reason),
        }
    }

    /// Whether the revision is still waiting to be applied.
    #[must_use]
    pub fn is_pending(&self) -> bool {
        matches!(self, Self::Pending)
    }
}

/// One numbered desired configuration revision and its apply state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeConfigRevision {
    node_id: NodeId,
    revision: u64,
    digest: String,
    document: DesiredNodeConfig,
    applied_revision: Option<u64>,
    status: RevisionApplyStatus,
    last_error: Option<String>,
    created_at: Timestamp,
    updated_at: Timestamp,
}

impl NodeConfigRevision {
    /// Creates a pending revision from a validated desired document.
    #[must_use]
    pub fn pending(node_id: NodeId, document: DesiredNodeConfig, at: Timestamp) -> Self {
        Self {
            node_id,
            revision: document.revision(),
            digest: document.digest().to_owned(),
            document,
            applied_revision: None,
            status: RevisionApplyStatus::Pending,
            last_error: None,
            created_at: at,
            updated_at: at,
        }
    }

    /// Rebuilds a stored revision from its persisted columns.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the document, digest, revision,
    /// or status invariants do not hold.
    #[expect(
        clippy::too_many_arguments,
        reason = "restores every stored column of a node configuration revision"
    )]
    pub fn restore(
        node_id: NodeId,
        revision: u64,
        digest: String,
        document: DesiredNodeConfig,
        applied_revision: Option<u64>,
        status: RevisionApplyStatus,
        last_error: Option<String>,
        created_at: Timestamp,
        updated_at: Timestamp,
    ) -> Result<Self, DomainError> {
        if revision == 0 {
            return Err(DomainError::validation(
                "revision",
                "must be greater than zero",
            ));
        }
        if document.revision() != revision {
            return Err(DomainError::validation(
                "revision",
                "document revision does not match the row",
            ));
        }
        document.validate().map_err(|errors| {
            let first = errors.first();
            DomainError::validation(
                "document",
                first.map_or_else(
                    || "invalid desired document".to_owned(),
                    |error| format!("{}: {}", error.field, error.reason),
                ),
            )
        })?;
        if document.digest() != digest {
            return Err(DomainError::validation(
                "digest",
                "row digest does not match the document",
            ));
        }
        validate_status_invariants(revision, &status, applied_revision, last_error.as_deref())?;
        Ok(Self {
            node_id,
            revision,
            digest,
            document,
            applied_revision,
            status,
            last_error,
            created_at,
            updated_at,
        })
    }

    /// The node this revision belongs to.
    #[must_use]
    pub fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// The revision number.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The digest of the desired document, as lowercase hex.
    #[must_use]
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// The desired document.
    #[must_use]
    pub fn document(&self) -> &DesiredNodeConfig {
        &self.document
    }

    /// The node's applied revision as last reported for this revision.
    #[must_use]
    pub fn applied_revision(&self) -> Option<u64> {
        self.applied_revision
    }

    /// The apply status of this revision.
    #[must_use]
    pub fn status(&self) -> &RevisionApplyStatus {
        &self.status
    }

    /// The last push or apply error recorded for this revision.
    #[must_use]
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// When the revision was first stored.
    #[must_use]
    pub fn created_at(&self) -> Timestamp {
        self.created_at
    }

    /// When the revision was last updated.
    #[must_use]
    pub fn updated_at(&self) -> Timestamp {
        self.updated_at
    }

    /// Records the outcome of pushing or applying this revision.
    ///
    /// Only a pending revision can move to a new status; a completed revision
    /// keeps its recorded outcome. A pending revision may record a new
    /// `last_error` while staying pending, which is how a failed push is
    /// surfaced without losing the pending revision.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the revision already reached a
    /// terminal status or the status, applied revision, and error disagree.
    pub fn record_apply_status(
        &mut self,
        status: RevisionApplyStatus,
        applied_revision: Option<u64>,
        last_error: Option<String>,
        at: Timestamp,
    ) -> Result<(), DomainError> {
        if !self.status.is_pending() {
            return Err(DomainError::conflict(
                "a completed node configuration revision cannot change status",
            ));
        }
        validate_status_invariants(
            self.revision,
            &status,
            applied_revision,
            last_error.as_deref(),
        )?;
        self.status = status;
        self.applied_revision = applied_revision;
        self.last_error = last_error;
        self.updated_at = at;
        Ok(())
    }
}

/// Checks that a status, applied revision, and error message agree.
fn validate_status_invariants(
    revision: u64,
    status: &RevisionApplyStatus,
    applied_revision: Option<u64>,
    last_error: Option<&str>,
) -> Result<(), DomainError> {
    match status {
        RevisionApplyStatus::Pending => {
            if applied_revision.is_some() {
                return Err(DomainError::conflict(
                    "a pending revision cannot name an applied revision",
                ));
            }
        }
        RevisionApplyStatus::Applied => {
            if applied_revision != Some(revision) {
                return Err(DomainError::conflict(
                    "an applied revision must name itself as applied",
                ));
            }
            if last_error.is_some() {
                return Err(DomainError::conflict(
                    "an applied revision cannot carry an error",
                ));
            }
        }
        RevisionApplyStatus::Degraded { reason }
        | RevisionApplyStatus::RestartRequired { reason }
        | RevisionApplyStatus::Failed { reason } => {
            if last_error != Some(reason.as_str()) {
                return Err(DomainError::conflict(
                    "the revision status reason must match its last error",
                ));
            }
        }
    }
    Ok(())
}

/// One configuration subsystem applied in a fixed order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigSubsystem {
    /// Named data roots.
    DataRoots,
    /// Storage pools bound to data roots.
    Pools,
    /// Networks and subnets.
    Network,
    /// Firewall filtering.
    Firewall,
    /// Feature toggles.
    Features,
}

impl ConfigSubsystem {
    /// The stable snake-case name used in reports.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DataRoots => "data_roots",
            Self::Pools => "pools",
            Self::Network => "network",
            Self::Firewall => "firewall",
            Self::Features => "features",
        }
    }
}

/// Apply status of one configuration subsystem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ConfigSubsystemStatus {
    /// The subsystem applied the revision.
    Applied,
    /// The subsystem failed to apply the revision.
    Failed {
        /// Why the subsystem failed.
        reason: String,
    },
    /// The subsystem could not roll back and is degraded.
    Degraded {
        /// Why the subsystem is degraded.
        reason: String,
    },
}

/// Per-subsystem apply status recorded with an applied revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigSubsystemStatuses {
    data_roots: ConfigSubsystemStatus,
    pools: ConfigSubsystemStatus,
    network: ConfigSubsystemStatus,
    firewall: ConfigSubsystemStatus,
    features: ConfigSubsystemStatus,
}

impl ConfigSubsystemStatuses {
    /// Statuses for a revision where every subsystem applied.
    #[must_use]
    pub fn all_applied() -> Self {
        Self {
            data_roots: ConfigSubsystemStatus::Applied,
            pools: ConfigSubsystemStatus::Applied,
            network: ConfigSubsystemStatus::Applied,
            firewall: ConfigSubsystemStatus::Applied,
            features: ConfigSubsystemStatus::Applied,
        }
    }

    /// Replaces the status of `subsystem`.
    #[must_use]
    pub fn with_status(
        mut self,
        subsystem: ConfigSubsystem,
        status: ConfigSubsystemStatus,
    ) -> Self {
        match subsystem {
            ConfigSubsystem::DataRoots => self.data_roots = status,
            ConfigSubsystem::Pools => self.pools = status,
            ConfigSubsystem::Network => self.network = status,
            ConfigSubsystem::Firewall => self.firewall = status,
            ConfigSubsystem::Features => self.features = status,
        }
        self
    }

    /// The status recorded for `subsystem`.
    #[must_use]
    pub fn status(&self, subsystem: ConfigSubsystem) -> &ConfigSubsystemStatus {
        match subsystem {
            ConfigSubsystem::DataRoots => &self.data_roots,
            ConfigSubsystem::Pools => &self.pools,
            ConfigSubsystem::Network => &self.network,
            ConfigSubsystem::Firewall => &self.firewall,
            ConfigSubsystem::Features => &self.features,
        }
    }

    /// The reason of the first degraded subsystem, when one is degraded.
    #[must_use]
    pub fn first_degraded_reason(&self) -> Option<&str> {
        [
            &self.data_roots,
            &self.pools,
            &self.network,
            &self.firewall,
            &self.features,
        ]
        .into_iter()
        .find_map(|status| match status {
            ConfigSubsystemStatus::Degraded { reason } => Some(reason.as_str()),
            ConfigSubsystemStatus::Applied | ConfigSubsystemStatus::Failed { .. } => None,
        })
    }
}

/// What the node did with a pushed desired revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum ConfigApplyOutcome {
    /// The node applied the revision.
    Applied,
    /// The same revision and digest were already applied; nothing changed.
    Unchanged,
    /// Local validation rejected the document.
    Rejected {
        /// Structured field errors describing every rejected field.
        errors: Vec<ConfigFieldError>,
    },
    /// A subsystem failed; earlier subsystems were rolled back or degraded.
    Failed {
        /// The subsystem whose apply failed.
        subsystem: ConfigSubsystem,
        /// Why the subsystem failed.
        reason: String,
        /// Earlier subsystems restored in rollback order.
        rolled_back: Vec<ConfigSubsystem>,
        /// Subsystems whose rollback failed and are now degraded.
        degraded: Vec<ConfigSubsystem>,
    },
    /// The node rejected the revision as stale and named its current revision.
    Stale {
        /// The revision the panel pushed.
        pushed_revision: u64,
        /// The revision the node currently has applied.
        current_revision: u64,
    },
}

/// The structured apply result a node returns for a pushed revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigApplyReport {
    outcome: ConfigApplyOutcome,
    applied_revision: u64,
    digest: String,
    subsystem_statuses: ConfigSubsystemStatuses,
    restart_required_fields: Vec<ConfigFieldError>,
    new_exposure_refused: bool,
}

impl ConfigApplyReport {
    /// Builds a report from its fields.
    #[must_use]
    pub fn new(
        outcome: ConfigApplyOutcome,
        applied_revision: u64,
        digest: impl Into<String>,
        subsystem_statuses: ConfigSubsystemStatuses,
        restart_required_fields: Vec<ConfigFieldError>,
        new_exposure_refused: bool,
    ) -> Self {
        Self {
            outcome,
            applied_revision,
            digest: digest.into(),
            subsystem_statuses,
            restart_required_fields,
            new_exposure_refused,
        }
    }

    /// A report for a revision the node applied.
    #[must_use]
    pub fn applied(revision: u64, digest: impl Into<String>) -> Self {
        Self::new(
            ConfigApplyOutcome::Applied,
            revision,
            digest,
            ConfigSubsystemStatuses::all_applied(),
            Vec::new(),
            false,
        )
    }

    /// A report for a revision the node already had applied.
    #[must_use]
    pub fn unchanged(revision: u64, digest: impl Into<String>) -> Self {
        Self::new(
            ConfigApplyOutcome::Unchanged,
            revision,
            digest,
            ConfigSubsystemStatuses::all_applied(),
            Vec::new(),
            false,
        )
    }

    /// A report for a stale push naming the node's current revision.
    #[must_use]
    pub fn stale(pushed_revision: u64, current_revision: u64) -> Self {
        Self::new(
            ConfigApplyOutcome::Stale {
                pushed_revision,
                current_revision,
            },
            current_revision,
            String::new(),
            ConfigSubsystemStatuses::all_applied(),
            Vec::new(),
            false,
        )
    }

    /// What the apply attempt did.
    #[must_use]
    pub fn outcome(&self) -> &ConfigApplyOutcome {
        &self.outcome
    }

    /// The last successfully applied desired revision.
    #[must_use]
    pub fn applied_revision(&self) -> u64 {
        self.applied_revision
    }

    /// The digest of the last successfully applied desired revision.
    #[must_use]
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// The per-subsystem statuses after this attempt.
    #[must_use]
    pub fn subsystem_statuses(&self) -> &ConfigSubsystemStatuses {
        &self.subsystem_statuses
    }

    /// Fields in the rejected document that require a restart.
    #[must_use]
    pub fn restart_required_fields(&self) -> &[ConfigFieldError] {
        &self.restart_required_fields
    }

    /// Whether this attempt refused new exposure.
    #[must_use]
    pub fn new_exposure_refused(&self) -> bool {
        self.new_exposure_refused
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

/// Rejects a blank string.
fn validate_non_blank(errors: &mut Vec<ConfigFieldError>, field: &str, value: &str) {
    if value.trim().is_empty() {
        errors.push(ConfigFieldError::invalid(field, "must not be blank"));
    }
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
