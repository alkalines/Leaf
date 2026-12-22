//! A compute node that hosts server instances.

use std::collections::BTreeSet;
use std::fmt;
use std::net::IpAddr;

use jiff::Timestamp;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use serde::{Deserialize, Serialize};

use crate::config::{DataEndpoint, DataRoots, IncusConfig, StorageLocation};
use crate::gateway::StoragePoolReading;
use crate::scheme::NodeScheme;
use crate::snapshot::{LocationSnapshot, PoolSnapshot, ReportedInstance, StatusSnapshot};
use crate::status::NodeStatus;

/// The resource readings a node reported in its latest heartbeat.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct NodeReadings {
    /// CPU load, as hundredths of a percent.
    pub load_centi: u32,
    /// Memory in use, in megabytes.
    pub memory_used_mb: u64,
    /// Disk in use, in gigabytes.
    pub disk_used_gb: u64,
    /// Storage pool capacities reported by the node.
    pub storage_pools: Vec<StoragePoolReading>,
    /// Bytes received by the node's network interfaces.
    pub rx_bytes: u64,
    /// Bytes transmitted by the node's network interfaces.
    pub tx_bytes: u64,
}

/// A node the panel can place servers on.
///
/// Fields are private and validated in [`Node::new`]; liveness moves only
/// through [`Node::record_heartbeat`], so a status cannot claim a report that
/// never happened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    id: NodeId,
    name: String,
    hostname: String,
    port: u16,
    location: String,
    status: NodeStatus,
    last_seen: Option<Timestamp>,
    certificate_fingerprint: Option<String>,
    /// Encrypted node credential, scoped to configuration reads.
    #[serde(default)]
    credential_ciphertext: Option<String>,
    /// When the node credential expires.
    #[serde(default)]
    credential_expires_at: Option<Timestamp>,
    /// Encrypted one-time enrollment token.
    #[serde(default)]
    enrollment_token_ciphertext: Option<String>,
    /// When the enrollment token expires.
    #[serde(default)]
    enrollment_token_expires_at: Option<Timestamp>,
    /// Instance kinds the node serves; empty means every kind.
    #[serde(default)]
    kinds: Vec<String>,
    /// Total memory, in megabytes; zero means unknown.
    #[serde(default)]
    memory_total_mb: u64,
    /// Total disk, in gigabytes; zero means unknown.
    #[serde(default)]
    disk_total_gb: u64,
    /// Total CPU cores; zero means unknown.
    #[serde(default)]
    cpu_cores: u32,
    /// CPU overallocation percentage; `-1` means unlimited.
    #[serde(default)]
    cpu_overallocate_percent: i32,
    /// Memory overallocation percentage; `-1` means unlimited.
    #[serde(default)]
    memory_overallocate_percent: i32,
    /// Disk overallocation percentage; `-1` means unlimited.
    #[serde(default)]
    disk_overallocate_percent: i32,
    /// Scheme the daemon API uses.
    #[serde(default)]
    scheme: NodeScheme,
    /// Whether the daemon sits behind a TLS-terminating proxy.
    #[serde(default)]
    behind_proxy: bool,
    /// Port the daemon listens on; equals the connect port behind a proxy.
    #[serde(default = "default_daemon_listen_port")]
    daemon_listen_port: u16,
    /// Port clients reach the daemon on.
    #[serde(default = "default_daemon_connect_port")]
    daemon_connect_port: u16,
    /// Port the SFTP service listens on.
    #[serde(default = "default_daemon_sftp_port")]
    daemon_sftp_port: u16,
    /// Optional hostname advertised for SFTP.
    #[serde(default)]
    sftp_alias: Option<String>,
    /// Directory holding server volumes on the node.
    #[serde(default = "default_base_directory")]
    base_directory: String,
    /// Upload size limit in bytes; zero uses the node default.
    #[serde(default)]
    upload_size_bytes: u64,
    /// Whether the node is offered for automatic deployment.
    #[serde(default = "default_public")]
    public: bool,
    /// Optional operator description.
    #[serde(default)]
    description: Option<String>,
    /// Tags used to match deployment requests.
    #[serde(default)]
    tags: BTreeSet<String>,
    /// The latest resource readings reported by the node.
    #[serde(default)]
    readings: NodeReadings,
    /// Every instance the node last reported, managed or not.
    #[serde(default)]
    reported_instances: Vec<ReportedInstance>,
    /// The firewall state the node last reported.
    #[serde(default)]
    firewall_state: crate::snapshot::FirewallStatus,
    /// The storage pool inventory the node last reported.
    #[serde(default)]
    pool_inventory: Vec<PoolSnapshot>,
    /// The storage location inventory the node last reported.
    #[serde(default)]
    location_inventory: Vec<LocationSnapshot>,
    /// The host directories the node allows locations inside.
    #[serde(default)]
    allowed_storage_parents: Vec<String>,
    /// The storage locations defined on the node.
    #[serde(default)]
    storage_locations: Vec<StorageLocation>,
    /// The browser-facing data endpoint.
    #[serde(default)]
    data_endpoint: DataEndpoint,
    /// The Incus resources the node should hold.
    #[serde(default)]
    incus: IncusConfig,
}

impl Node {
    /// Build a node from values validated here.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name or hostname is blank,
    /// the hostname is a loopback address, or the port is zero.
    pub fn new(
        id: NodeId,
        name: String,
        hostname: String,
        port: u16,
        location: String,
        status: NodeStatus,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }

        validate_hostname(&hostname)?;

        if port == 0 {
            return Err(DomainError::validation(
                "port",
                "must be between 1 and 65535",
            ));
        }

        let data_endpoint = DataEndpoint::for_host(&hostname);
        Ok(Self {
            id,
            name,
            hostname,
            port,
            location,
            status,
            last_seen: None,
            certificate_fingerprint: None,
            credential_ciphertext: None,
            credential_expires_at: None,
            enrollment_token_ciphertext: None,
            enrollment_token_expires_at: None,
            kinds: default_kinds(),
            memory_total_mb: 0,
            disk_total_gb: 0,
            cpu_cores: 0,
            cpu_overallocate_percent: 0,
            memory_overallocate_percent: 0,
            disk_overallocate_percent: 0,
            scheme: NodeScheme::default(),
            behind_proxy: false,
            daemon_listen_port: default_daemon_listen_port(),
            daemon_connect_port: default_daemon_connect_port(),
            daemon_sftp_port: default_daemon_sftp_port(),
            sftp_alias: None,
            base_directory: default_base_directory(),
            upload_size_bytes: 0,
            public: default_public(),
            description: None,
            tags: BTreeSet::new(),
            readings: NodeReadings::default(),
            reported_instances: Vec::new(),
            pool_inventory: Vec::new(),
            location_inventory: Vec::new(),
            allowed_storage_parents: Vec::new(),
            firewall_state: crate::snapshot::FirewallStatus::default(),
            storage_locations: Vec::new(),
            data_endpoint,
            incus: IncusConfig::default(),
        })
    }

    /// The instance kinds the node serves.
    #[must_use]
    pub fn kinds(&self) -> &[String] {
        &self.kinds
    }

    /// Whether the node serves an instance kind.
    #[must_use]
    pub fn serves_kind(&self, kind: &str) -> bool {
        self.kinds.is_empty() || self.kinds.iter().any(|served| served == kind)
    }

    /// Set the instance kinds the node serves.
    pub fn set_kinds(&mut self, kinds: Vec<String>) {
        self.kinds = kinds;
    }

    /// Total memory, in megabytes; zero means unknown.
    #[must_use]
    pub fn memory_total_mb(&self) -> u64 {
        self.memory_total_mb
    }

    /// Total disk, in gigabytes; zero means unknown.
    #[must_use]
    pub fn disk_total_gb(&self) -> u64 {
        self.disk_total_gb
    }

    /// Set the node's total memory and disk capacity.
    pub fn set_capacity(&mut self, memory_total_mb: u64, disk_total_gb: u64) {
        self.memory_total_mb = memory_total_mb;
        self.disk_total_gb = disk_total_gb;
    }

    /// Total CPU cores; zero means unknown.
    #[must_use]
    pub fn cpu_cores(&self) -> u32 {
        self.cpu_cores
    }
    /// CPU overallocation percentage.
    #[must_use]
    pub fn cpu_overallocate_percent(&self) -> i32 {
        self.cpu_overallocate_percent
    }
    /// Memory overallocation percentage.
    #[must_use]
    pub fn memory_overallocate_percent(&self) -> i32 {
        self.memory_overallocate_percent
    }
    /// Disk overallocation percentage.
    #[must_use]
    pub fn disk_overallocate_percent(&self) -> i32 {
        self.disk_overallocate_percent
    }
    /// Set capacity and overallocation percentages.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when an overallocation is below `-1`.
    pub fn set_capacity_details(
        &mut self,
        cpu_cores: u32,
        memory_total_mb: u64,
        disk_total_gb: u64,
        cpu_overallocate_percent: i32,
        memory_overallocate_percent: i32,
        disk_overallocate_percent: i32,
    ) -> Result<(), DomainError> {
        if cpu_overallocate_percent < -1
            || memory_overallocate_percent < -1
            || disk_overallocate_percent < -1
        {
            return Err(DomainError::validation(
                "overallocate_percent",
                "must be -1 or greater",
            ));
        }
        self.cpu_cores = cpu_cores;
        self.memory_total_mb = memory_total_mb;
        self.disk_total_gb = disk_total_gb;
        self.cpu_overallocate_percent = cpu_overallocate_percent;
        self.memory_overallocate_percent = memory_overallocate_percent;
        self.disk_overallocate_percent = disk_overallocate_percent;
        Ok(())
    }
    /// Each resource of a request this node cannot fit given the allocated
    /// resources, honoring overallocation; empty when the request fits.
    ///
    /// An unknown capacity (zero) or an unlimited overallocation (`-1`) never
    /// reports a shortage, matching [`Self::viable_for`].
    #[must_use]
    pub fn capacity_shortages(
        &self,
        cpu_cores: u32,
        memory_mb: u64,
        disk_gb: u64,
        allocated_cpu: u32,
        allocated_memory_mb: u64,
        allocated_disk_gb: u64,
    ) -> Vec<CapacityShortage> {
        let mut shortages = Vec::new();
        if let Some(allowed) =
            allowed_capacity(u64::from(self.cpu_cores), self.cpu_overallocate_percent)
        {
            let available = allowed.saturating_sub(u64::from(allocated_cpu));
            if u64::from(cpu_cores) > available {
                shortages.push(CapacityShortage::Cores {
                    requested: cpu_cores,
                    available: u32::try_from(available).unwrap_or(u32::MAX),
                });
            }
        }
        if let Some(allowed) =
            allowed_capacity(self.memory_total_mb, self.memory_overallocate_percent)
        {
            let available = allowed.saturating_sub(allocated_memory_mb);
            if memory_mb > available {
                shortages.push(CapacityShortage::MemoryMb {
                    requested: memory_mb,
                    available,
                });
            }
        }
        if let Some(allowed) = allowed_capacity(self.disk_total_gb, self.disk_overallocate_percent)
        {
            let available = allowed.saturating_sub(allocated_disk_gb);
            if disk_gb > available {
                shortages.push(CapacityShortage::DiskGb {
                    requested: disk_gb,
                    available,
                });
            }
        }
        shortages
    }

    /// Whether a new server fits on this node given the allocated resources.
    #[must_use]
    pub fn viable_for(
        &self,
        cpu_cores: u32,
        memory_mb: u64,
        disk_gb: u64,
        allocated_cpu: u32,
        allocated_memory_mb: u64,
        allocated_disk_gb: u64,
    ) -> bool {
        if self.status == NodeStatus::Maintenance {
            return false;
        }
        fits(
            u64::from(self.cpu_cores),
            self.cpu_overallocate_percent,
            u64::from(allocated_cpu) + u64::from(cpu_cores),
        ) && fits(
            self.memory_total_mb,
            self.memory_overallocate_percent,
            allocated_memory_mb + memory_mb,
        ) && fits(
            self.disk_total_gb,
            self.disk_overallocate_percent,
            allocated_disk_gb + disk_gb,
        )
    }

    /// The node identifier.
    #[must_use]
    pub fn id(&self) -> NodeId {
        self.id
    }

    /// The operator-facing name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The address the agent listens on.
    #[must_use]
    pub fn hostname(&self) -> &str {
        &self.hostname
    }

    /// The gRPC port the agent listens on.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The operator-facing location label.
    #[must_use]
    pub fn location(&self) -> &str {
        &self.location
    }

    /// The connection status the panel last recorded.
    #[must_use]
    pub fn status(&self) -> NodeStatus {
        self.status
    }

    /// When the node last reported, or `None` before the first report.
    #[must_use]
    pub fn last_seen(&self) -> Option<Timestamp> {
        self.last_seen
    }

    /// The fingerprint of the certificate the node presented, when it did.
    #[must_use]
    pub fn certificate_fingerprint(&self) -> Option<&str> {
        self.certificate_fingerprint.as_deref()
    }

    /// Stamp a report with the current time.
    ///
    /// Every report replaces the previous stamp: liveness is the newest
    /// report, never the first.
    pub fn record_heartbeat(&mut self, clock: &dyn Clock) {
        self.last_seen = Some(clock.now());
    }

    /// Record a report from the node's agent.
    ///
    /// Liveness is stamped and the node becomes online, unless an administrator
    /// parked it in maintenance, which only they can lift.
    pub fn record_report(&mut self, clock: &dyn Clock) {
        self.record_heartbeat(clock);
        if self.status != NodeStatus::Maintenance {
            self.status = NodeStatus::Online;
        }
    }

    /// Mark the node unreachable after its agent failed to answer.
    ///
    /// Maintenance is an administrator's decision, so an unreachable node keeps
    /// that status until it is lifted.
    pub fn mark_unreachable(&mut self) {
        if self.status != NodeStatus::Maintenance {
            self.status = NodeStatus::Offline;
        }
    }

    /// The latest resource readings reported by the node.
    #[must_use]
    pub fn readings(&self) -> &NodeReadings {
        &self.readings
    }

    /// Replace the node's resource readings.
    pub fn record_readings(&mut self, readings: NodeReadings) {
        self.readings = readings;
    }

    /// Record a full status snapshot: readings, storage inventory, and every
    /// reported instance.
    pub fn record_snapshot(&mut self, snapshot: StatusSnapshot) {
        let storage_pools = snapshot
            .pools
            .iter()
            .map(|pool| StoragePoolReading {
                name: pool.name.clone(),
                total_bytes: pool.total_bytes.unwrap_or(0),
                used_bytes: pool.used_bytes.unwrap_or(0),
            })
            .collect();
        self.readings = NodeReadings {
            load_centi: percent_to_centi(snapshot.readings.cpu_percent),
            memory_used_mb: snapshot.readings.memory_used_mb,
            disk_used_gb: snapshot.readings.disk_used_gb,
            storage_pools,
            rx_bytes: snapshot.readings.rx_bytes,
            tx_bytes: snapshot.readings.tx_bytes,
        };
        if snapshot.readings.memory_total_mb > 0 {
            self.memory_total_mb = snapshot.readings.memory_total_mb;
        }
        if snapshot.readings.disk_total_gb > 0 {
            self.disk_total_gb = snapshot.readings.disk_total_gb;
        }
        self.pool_inventory = snapshot.pools;
        self.location_inventory = snapshot.locations;
        self.reported_instances = snapshot.instances;
        self.firewall_state = snapshot.firewall;
    }

    /// Restore the reported inventories and instances read from storage.
    pub fn restore_snapshot_inventory(
        &mut self,
        reported_instances: Vec<ReportedInstance>,
        pool_inventory: Vec<PoolSnapshot>,
        location_inventory: Vec<LocationSnapshot>,
    ) {
        self.reported_instances = reported_instances;
        self.pool_inventory = pool_inventory;
        self.location_inventory = location_inventory;
    }

    /// Every instance the node last reported, including unmanaged ones.
    #[must_use]
    pub fn reported_instances(&self) -> &[ReportedInstance] {
        &self.reported_instances
    }

    /// The firewall state the node last reported.
    #[must_use]
    pub fn firewall(&self) -> &crate::snapshot::FirewallStatus {
        &self.firewall_state
    }

    /// Restore the firewall state read from storage.
    pub fn restore_firewall_state(&mut self, firewall: crate::snapshot::FirewallStatus) {
        self.firewall_state = firewall;
    }

    /// The storage pool inventory the node last reported.
    #[must_use]
    pub fn pool_inventory(&self) -> &[PoolSnapshot] {
        &self.pool_inventory
    }

    /// The storage location inventory the node last reported.
    #[must_use]
    pub fn location_inventory(&self) -> &[LocationSnapshot] {
        &self.location_inventory
    }

    /// Record the fingerprint of the certificate the node presented.
    pub fn set_certificate_fingerprint(&mut self, fingerprint: Option<String>) {
        self.certificate_fingerprint = fingerprint;
    }

    /// The encrypted node credential, when one is stored.
    #[must_use]
    pub fn credential_ciphertext(&self) -> Option<&str> {
        self.credential_ciphertext.as_deref()
    }

    /// When the node credential expires.
    #[must_use]
    pub fn credential_expires_at(&self) -> Option<Timestamp> {
        self.credential_expires_at
    }

    /// Whether the node carries a credential.
    #[must_use]
    pub fn has_credential(&self) -> bool {
        self.credential_ciphertext.is_some()
    }

    /// Store a freshly encrypted node credential and its expiry.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the ciphertext is blank.
    pub fn set_credential(
        &mut self,
        ciphertext: String,
        expires_at: Timestamp,
    ) -> Result<(), DomainError> {
        if ciphertext.trim().is_empty() {
            return Err(DomainError::validation("credential", "blank"));
        }
        self.credential_ciphertext = Some(ciphertext);
        self.credential_expires_at = Some(expires_at);
        Ok(())
    }

    /// Remove the node credential.
    pub fn clear_credential(&mut self) {
        self.credential_ciphertext = None;
        self.credential_expires_at = None;
    }

    /// The encrypted one-time enrollment token, when one is stored.
    #[must_use]
    pub fn enrollment_token_ciphertext(&self) -> Option<&str> {
        self.enrollment_token_ciphertext.as_deref()
    }

    /// When the enrollment token expires.
    #[must_use]
    pub fn enrollment_token_expires_at(&self) -> Option<Timestamp> {
        self.enrollment_token_expires_at
    }

    /// Whether the node carries an enrollment token.
    #[must_use]
    pub fn has_enrollment_token(&self) -> bool {
        self.enrollment_token_ciphertext.is_some()
    }

    /// Store a freshly encrypted one-time enrollment token and its expiry.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the ciphertext is blank.
    pub fn set_enrollment_token(
        &mut self,
        ciphertext: String,
        expires_at: Timestamp,
    ) -> Result<(), DomainError> {
        if ciphertext.trim().is_empty() {
            return Err(DomainError::validation("enrollment_token", "blank"));
        }
        self.enrollment_token_ciphertext = Some(ciphertext);
        self.enrollment_token_expires_at = Some(expires_at);
        Ok(())
    }

    /// Remove the enrollment token, consuming it.
    pub fn clear_enrollment_token(&mut self) {
        self.enrollment_token_ciphertext = None;
        self.enrollment_token_expires_at = None;
    }

    /// Set the status an administrator or the liveness check derived.
    pub fn set_status(&mut self, status: NodeStatus) {
        self.status = status;
    }

    /// Rename the node.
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

    /// Change the address the agent listens on.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the hostname is blank or a
    /// loopback address.
    pub fn set_hostname(&mut self, hostname: String) -> Result<(), DomainError> {
        validate_hostname(&hostname)?;

        self.hostname = hostname;
        Ok(())
    }

    /// Change the port the agent listens on.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the port is zero.
    pub fn set_port(&mut self, port: u16) -> Result<(), DomainError> {
        if port == 0 {
            return Err(DomainError::validation(
                "port",
                "must be between 1 and 65535",
            ));
        }

        self.port = port;
        Ok(())
    }

    /// Change the operator-facing location label.
    pub fn set_location(&mut self, location: String) {
        self.location = location;
    }

    /// Restore a stamp read from storage.
    ///
    /// Persistence uses this to rebuild the record; live code still reports
    /// through [`Node::record_heartbeat`], which reads the clock.
    pub fn set_last_seen(&mut self, last_seen: Option<Timestamp>) {
        self.last_seen = last_seen;
    }

    /// The scheme the daemon API uses.
    #[must_use]
    pub fn scheme(&self) -> NodeScheme {
        self.scheme
    }

    /// Set the scheme the daemon API uses.
    pub fn set_scheme(&mut self, scheme: NodeScheme) {
        self.scheme = scheme;
    }

    /// Whether the daemon sits behind a TLS-terminating proxy.
    #[must_use]
    pub fn is_behind_proxy(&self) -> bool {
        self.behind_proxy
    }

    /// Mark the node as behind a proxy. A behind-proxy node listens on the
    /// port clients connect to, so the listen port follows the connect port.
    pub fn set_behind_proxy(&mut self, behind_proxy: bool) {
        self.behind_proxy = behind_proxy;
        if behind_proxy {
            self.daemon_listen_port = self.daemon_connect_port;
        }
    }

    /// Port the daemon listens on.
    #[must_use]
    pub fn daemon_listen_port(&self) -> u16 {
        self.daemon_listen_port
    }

    /// Set the daemon listen port.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the port is zero or the node is
    /// behind a proxy and the port differs from the connect port.
    pub fn set_daemon_listen_port(&mut self, port: u16) -> Result<(), DomainError> {
        validate_port("daemon_listen_port", port)?;
        if self.behind_proxy && port != self.daemon_connect_port {
            return Err(DomainError::validation(
                "daemon_listen_port",
                "behind-proxy node uses its connect port as its listen port",
            ));
        }

        self.daemon_listen_port = port;
        Ok(())
    }

    /// Port clients reach the daemon on.
    #[must_use]
    pub fn daemon_connect_port(&self) -> u16 {
        self.daemon_connect_port
    }

    /// Set the daemon connect port. Behind a proxy, the listen port follows.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the port is zero.
    pub fn set_daemon_connect_port(&mut self, port: u16) -> Result<(), DomainError> {
        validate_port("daemon_connect_port", port)?;
        self.daemon_connect_port = port;
        if self.behind_proxy {
            self.daemon_listen_port = port;
        }
        Ok(())
    }

    /// Port the SFTP service listens on.
    #[must_use]
    pub fn daemon_sftp_port(&self) -> u16 {
        self.daemon_sftp_port
    }

    /// Set the SFTP port.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the port is zero.
    pub fn set_daemon_sftp_port(&mut self, port: u16) -> Result<(), DomainError> {
        validate_port("daemon_sftp_port", port)?;
        self.daemon_sftp_port = port;
        Ok(())
    }

    /// Optional hostname advertised for SFTP.
    #[must_use]
    pub fn sftp_alias(&self) -> Option<&str> {
        self.sftp_alias.as_deref()
    }

    /// Set or clear the SFTP alias; a blank alias clears it.
    pub fn set_sftp_alias(&mut self, alias: Option<String>) {
        self.sftp_alias = normalize_optional_text(alias);
    }

    /// Directory holding server volumes on the node.
    #[must_use]
    pub fn base_directory(&self) -> &str {
        &self.base_directory
    }

    /// Set the base directory, which must be an absolute path.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the directory is blank or
    /// relative.
    pub fn set_base_directory(&mut self, directory: &str) -> Result<(), DomainError> {
        let trimmed = directory.trim();
        if trimmed.is_empty() {
            return Err(DomainError::validation("base_directory", "blank"));
        }
        if !trimmed.starts_with('/') {
            return Err(DomainError::validation(
                "base_directory",
                "must be an absolute path",
            ));
        }

        trimmed.clone_into(&mut self.base_directory);
        Ok(())
    }

    /// The data roots derived under the base directory.
    #[must_use]
    pub fn data_roots(&self) -> DataRoots {
        DataRoots::derive_checked(&self.base_directory)
    }

    /// The browser-facing data endpoint.
    #[must_use]
    pub fn data_endpoint(&self) -> &DataEndpoint {
        &self.data_endpoint
    }

    /// Replace the browser-facing data endpoint.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the endpoint fails validation.
    pub fn set_data_endpoint(&mut self, endpoint: DataEndpoint) -> Result<(), DomainError> {
        endpoint.validate()?;
        self.data_endpoint = endpoint;
        Ok(())
    }

    /// The host directories the node allows storage locations inside.
    #[must_use]
    pub fn allowed_storage_parents(&self) -> &[String] {
        &self.allowed_storage_parents
    }

    /// Replace the allowed storage parents.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a parent is blank or relative,
    /// or when an existing location falls outside the new parents.
    pub fn set_allowed_storage_parents(&mut self, parents: Vec<String>) -> Result<(), DomainError> {
        let mut normalized = Vec::new();
        for parent in parents {
            let trimmed = parent.trim();
            if trimmed.is_empty() {
                return Err(DomainError::validation("allowed_storage_parents", "blank"));
            }
            if !trimmed.starts_with('/') {
                return Err(DomainError::validation(
                    "allowed_storage_parents",
                    "must be absolute paths",
                ));
            }
            let canonical = if trimmed == "/" {
                "/".to_owned()
            } else {
                trimmed.trim_end_matches('/').to_owned()
            };
            if !normalized.contains(&canonical) {
                normalized.push(canonical);
            }
        }
        for location in &self.storage_locations {
            location.validate(&normalized)?;
        }
        self.allowed_storage_parents = normalized;
        Ok(())
    }

    /// The storage locations defined on the node.
    #[must_use]
    pub fn storage_locations(&self) -> &[StorageLocation] {
        &self.storage_locations
    }

    /// Replace the storage locations.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a location is invalid or falls
    /// outside every allowed parent, or when two locations share a name.
    pub fn set_storage_locations(
        &mut self,
        locations: Vec<StorageLocation>,
    ) -> Result<(), DomainError> {
        let mut names = std::collections::BTreeSet::new();
        for location in &locations {
            location.validate(&self.allowed_storage_parents)?;
            if !names.insert(location.name.trim().to_owned()) {
                return Err(DomainError::validation(
                    "storage_locations",
                    format!("duplicate location name `{}`", location.name),
                ));
            }
        }
        self.storage_locations = locations;
        Ok(())
    }

    /// The Incus resources the node should hold.
    #[must_use]
    pub fn incus(&self) -> &IncusConfig {
        &self.incus
    }

    /// Replace the desired Incus resources.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a resource name or driver is
    /// blank.
    pub fn set_incus(&mut self, incus: IncusConfig) -> Result<(), DomainError> {
        incus.validate()?;
        self.incus = incus;
        Ok(())
    }

    /// Upload size limit in bytes; zero uses the node default.
    #[must_use]
    pub fn upload_size_bytes(&self) -> u64 {
        self.upload_size_bytes
    }

    /// Set the upload size limit in bytes; zero uses the node default.
    pub fn set_upload_size_bytes(&mut self, bytes: u64) {
        self.upload_size_bytes = bytes;
    }

    /// Whether the node is offered for automatic deployment.
    #[must_use]
    pub fn is_public(&self) -> bool {
        self.public
    }

    /// Set whether the node is offered for automatic deployment.
    pub fn set_public(&mut self, public: bool) {
        self.public = public;
    }

    /// Optional operator description.
    #[must_use]
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    /// Set or clear the description; blank text clears it.
    pub fn set_description(&mut self, description: Option<String>) {
        self.description = normalize_optional_text(description);
    }

    /// The tags used to match deployment requests.
    #[must_use]
    pub fn tags(&self) -> &BTreeSet<String> {
        &self.tags
    }

    /// Whether the node carries a tag.
    #[must_use]
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.contains(tag.trim())
    }

    /// Replace the tag set, trimming entries and rejecting blank ones.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a tag is blank.
    pub fn set_tags(&mut self, tags: impl IntoIterator<Item = String>) -> Result<(), DomainError> {
        let mut normalized = BTreeSet::new();
        for tag in tags {
            let trimmed = tag.trim();
            if trimmed.is_empty() {
                return Err(DomainError::validation("tags", "blank tag"));
            }
            normalized.insert(trimmed.to_owned());
        }

        self.tags = normalized;
        Ok(())
    }
}

/// A resource of a server request that exceeds a node's capacity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapacityShortage {
    /// CPU cores requested against the cores still available.
    Cores {
        /// Cores the server needs.
        requested: u32,
        /// Cores the node can still assign.
        available: u32,
    },
    /// Memory requested against the memory still available.
    MemoryMb {
        /// Memory the server needs, in megabytes.
        requested: u64,
        /// Memory the node can still assign, in megabytes.
        available: u64,
    },
    /// Disk requested against the disk still available.
    DiskGb {
        /// Disk the server needs, in gigabytes.
        requested: u64,
        /// Disk the node can still assign, in gigabytes.
        available: u64,
    },
}

impl fmt::Display for CapacityShortage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cores {
                requested,
                available,
            } => write!(
                formatter,
                "cores {requested} requested, {available} available"
            ),
            Self::MemoryMb {
                requested,
                available,
            } => write!(
                formatter,
                "memory {requested} MB requested, {available} MB available"
            ),
            Self::DiskGb {
                requested,
                available,
            } => write!(
                formatter,
                "disk {requested} GB requested, {available} GB available"
            ),
        }
    }
}

/// The capacity a node may assign after overallocation, or `None` when the
/// capacity is unknown or overallocation is unlimited.
fn allowed_capacity(capacity: u64, overallocate_percent: i32) -> Option<u64> {
    if overallocate_percent == -1 || capacity == 0 {
        return None;
    }
    let percent = u64::try_from(100_i64 + i64::from(overallocate_percent.max(0))).unwrap_or(100);
    Some(capacity.saturating_mul(percent) / 100)
}

fn fits(capacity: u64, overallocate_percent: i32, requested: u64) -> bool {
    allowed_capacity(capacity, overallocate_percent).is_none_or(|allowed| requested <= allowed)
}

/// The instance kinds a node serves when none is configured.
fn default_kinds() -> Vec<String> {
    vec!["container".to_owned(), "vm".to_owned(), "game".to_owned()]
}

/// Default daemon listen port when none is configured.
fn default_daemon_listen_port() -> u16 {
    8080
}

/// Default daemon connect port when none is configured.
fn default_daemon_connect_port() -> u16 {
    8080
}

/// Default SFTP port when none is configured.
fn default_daemon_sftp_port() -> u16 {
    2022
}

/// Default directory holding server volumes.
fn default_base_directory() -> String {
    "/var/lib/leaf/volumes".to_owned()
}

/// Nodes are offered for deployment unless marked private.
fn default_public() -> bool {
    true
}

/// Validate a hostname or IP address the panel dials.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the address is blank or a loopback
/// address, which a node can never be reached at from another host.
fn validate_hostname(hostname: &str) -> Result<(), DomainError> {
    let trimmed = hostname.trim();
    if trimmed.is_empty() {
        return Err(DomainError::validation("hostname", "blank"));
    }
    if is_loopback_address(trimmed) {
        return Err(DomainError::validation(
            "hostname",
            "loopback addresses are not allowed",
        ));
    }
    Ok(())
}

fn is_loopback_address(address: &str) -> bool {
    let unbracketed = address
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(address);
    let lowered = unbracketed.trim_end_matches('.').to_ascii_lowercase();
    if lowered == "localhost" || lowered.ends_with(".localhost") {
        return true;
    }
    lowered
        .parse::<IpAddr>()
        .is_ok_and(|parsed| parsed.is_loopback())
}

fn validate_port(field: &'static str, port: u16) -> Result<(), DomainError> {
    if port == 0 {
        return Err(DomainError::validation(
            field,
            "must be between 1 and 65535",
        ));
    }
    Ok(())
}

fn normalize_optional_text(value: Option<String>) -> Option<String> {
    value.and_then(|text| {
        let trimmed = text.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    })
}

/// Convert a CPU percentage to the hundredths the readings store.
fn percent_to_centi(percent: f64) -> u32 {
    let scaled = (percent * 100.0).clamp(0.0, f64::from(u32::MAX));

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the scaled percentage is clamped to the u32 range first"
    )]
    {
        scaled.round() as u32
    }
}

#[cfg(test)]
mod tests {
    use leaf_kernel::fakes::FixedClock;

    use super::*;

    fn node() -> Node {
        Node::new(
            NodeId::new(),
            "node-1".to_owned(),
            "10.0.0.5".to_owned(),
            9090,
            "rack-a".to_owned(),
            NodeStatus::Offline,
        )
        .expect("valid node")
    }

    #[test]
    fn node_record_carries_every_field() {
        let node = node();

        assert_eq!(node.name(), "node-1");
        assert_eq!(node.hostname(), "10.0.0.5");
        assert_eq!(node.port(), 9090);
        assert_eq!(node.location(), "rack-a");
        assert_eq!(node.status(), NodeStatus::Offline);
    }

    #[test]
    fn empty_name_is_rejected() {
        let error = Node::new(
            NodeId::new(),
            String::new(),
            "10.0.0.5".to_owned(),
            9090,
            "rack-a".to_owned(),
            NodeStatus::Offline,
        )
        .expect_err("a node needs a name");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "name"),
            "{error}"
        );
    }

    #[test]
    fn empty_hostname_is_rejected() {
        let error = Node::new(
            NodeId::new(),
            "node-1".to_owned(),
            String::new(),
            9090,
            "rack-a".to_owned(),
            NodeStatus::Offline,
        )
        .expect_err("a node needs an address");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "hostname"),
            "{error}"
        );
    }

    #[test]
    fn zero_port_is_rejected() {
        let error = Node::new(
            NodeId::new(),
            "node-1".to_owned(),
            "10.0.0.5".to_owned(),
            0,
            "rack-a".to_owned(),
            NodeStatus::Offline,
        )
        .expect_err("port 0 is not a listening port");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "port"),
            "{error}"
        );
    }

    #[test]
    fn first_report_stamps_liveness() {
        let clock = FixedClock::new("2026-12-15T10:00:00Z".parse().expect("valid"));
        let mut node = node();

        assert_eq!(
            node.last_seen(),
            None,
            "a node that never reported has no stamp"
        );

        node.record_heartbeat(&clock);

        assert_eq!(
            node.last_seen(),
            Some("2026-12-15T10:00:00Z".parse().expect("valid"))
        );
    }

    #[test]
    fn later_report_refreshes_liveness() {
        let clock = FixedClock::new("2026-12-15T10:00:00Z".parse().expect("valid"));
        let mut node = node();
        node.record_heartbeat(&clock);

        clock.advance(30);
        node.record_heartbeat(&clock);

        assert_eq!(
            node.last_seen(),
            Some("2026-12-15T10:00:30Z".parse().expect("valid"))
        );
    }

    #[test]
    fn report_keeps_maintenance_and_stamps_liveness() {
        let clock = FixedClock::new("2026-12-15T10:00:00Z".parse().expect("valid"));
        let mut node = node();
        node.set_status(NodeStatus::Maintenance);

        node.record_report(&clock);

        assert_eq!(node.status(), NodeStatus::Maintenance);
        assert_eq!(
            node.last_seen(),
            Some("2026-12-15T10:00:00Z".parse().expect("valid"))
        );
    }

    #[test]
    fn unreachable_keeps_maintenance() {
        let mut node = node();
        node.set_status(NodeStatus::Maintenance);

        node.mark_unreachable();

        assert_eq!(node.status(), NodeStatus::Maintenance);
    }

    #[test]
    fn readings_round_trip_through_the_record() {
        let mut node = node();
        let readings = NodeReadings {
            load_centi: 1_250,
            memory_used_mb: 2_048,
            disk_used_gb: 40,
            storage_pools: vec![StoragePoolReading {
                name: "default".to_owned(),
                total_bytes: 100,
                used_bytes: 40,
            }],
            rx_bytes: 4_096,
            tx_bytes: 8_192,
        };

        node.record_readings(readings.clone());

        assert_eq!(node.readings(), &readings);
    }

    #[test]
    fn capacity_shortages_name_each_resource_that_does_not_fit() {
        let mut node = node();
        node.set_capacity_details(4, 2048, 20, 0, 0, 0)
            .expect("valid capacity");

        let shortages = node.capacity_shortages(6, 4096, 10, 0, 1024, 0);

        assert_eq!(
            shortages,
            vec![
                CapacityShortage::Cores {
                    requested: 6,
                    available: 4,
                },
                CapacityShortage::MemoryMb {
                    requested: 4096,
                    available: 1024,
                },
            ]
        );
    }

    #[test]
    fn capacity_shortages_are_empty_when_the_request_fits() {
        let mut node = node();
        node.set_capacity_details(4, 2048, 20, 0, 0, 0)
            .expect("valid capacity");

        assert_eq!(
            node.capacity_shortages(2, 1024, 10, 1, 1024, 10),
            Vec::new()
        );
    }

    #[test]
    fn capacity_shortages_honor_overallocation() {
        let mut node = node();
        node.set_capacity_details(4, 1000, 20, 0, 50, 0)
            .expect("valid capacity");

        // 50% memory overallocation allows 1500 MB; 1000 MB is allocated, so
        // only 500 MB is available.
        let shortages = node.capacity_shortages(1, 600, 1, 0, 1000, 0);

        assert_eq!(
            shortages,
            vec![CapacityShortage::MemoryMb {
                requested: 600,
                available: 500,
            }]
        );
    }

    #[test]
    fn unlimited_overallocation_never_reports_a_shortage() {
        let mut node = node();
        node.set_capacity_details(4, 2048, 20, -1, -1, -1)
            .expect("valid capacity");

        assert_eq!(node.capacity_shortages(64, 65536, 500, 0, 0, 0), Vec::new());
    }

    #[test]
    fn unknown_capacity_never_reports_a_shortage() {
        assert_eq!(node().capacity_shortages(64, 65536, 500, 0, 0, 0), []);
    }

    #[test]
    fn capacity_shortage_reads_as_requested_and_available() {
        assert_eq!(
            CapacityShortage::Cores {
                requested: 6,
                available: 4,
            }
            .to_string(),
            "cores 6 requested, 4 available"
        );
        assert_eq!(
            CapacityShortage::MemoryMb {
                requested: 4096,
                available: 1024,
            }
            .to_string(),
            "memory 4096 MB requested, 1024 MB available"
        );
        assert_eq!(
            CapacityShortage::DiskGb {
                requested: 30,
                available: 20,
            }
            .to_string(),
            "disk 30 GB requested, 20 GB available"
        );
    }

    #[test]
    fn certificate_fingerprint_is_optional() {
        let mut node = node();

        assert_eq!(node.certificate_fingerprint(), None);

        node.set_certificate_fingerprint(Some("AB:CD".to_owned()));

        assert_eq!(node.certificate_fingerprint(), Some("AB:CD"));
    }

    #[test]
    fn status_changes_through_a_method() {
        let mut node = node();

        node.set_status(NodeStatus::Online);

        assert_eq!(node.status(), NodeStatus::Online);
    }

    #[test]
    fn blank_rename_is_rejected() {
        let mut node = node();

        let error = node.rename("  ".to_owned()).expect_err("a blank name");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "name"),
            "{error}"
        );
        assert_eq!(node.name(), "node-1", "the rejected name must not apply");
    }

    #[test]
    fn node_round_trips_through_serde() {
        let node = node();
        let json = serde_json::to_string(&node).expect("serializes");

        assert_eq!(
            serde_json::from_str::<Node>(&json).expect("deserializes"),
            node
        );
    }

    #[test]
    fn connection_and_service_fields_default_to_safe_values() {
        let node = node();

        assert_eq!(node.scheme(), NodeScheme::Https);
        assert!(!node.is_behind_proxy());
        assert_eq!(node.daemon_listen_port(), 8080);
        assert_eq!(node.daemon_connect_port(), 8080);
        assert_eq!(node.daemon_sftp_port(), 2022);
        assert_eq!(node.sftp_alias(), None);
        assert_eq!(node.base_directory(), "/var/lib/leaf/volumes");
        assert_eq!(node.upload_size_bytes(), 0);
        assert!(node.is_public());
        assert_eq!(node.description(), None);
        assert!(node.tags().is_empty());
    }

    #[test]
    fn connection_and_service_fields_round_trip() {
        let mut node = node();
        node.set_scheme(NodeScheme::Http);
        node.set_daemon_connect_port(9443).expect("valid port");
        node.set_daemon_listen_port(9444).expect("valid port");
        node.set_daemon_sftp_port(2222).expect("valid port");
        node.set_sftp_alias(Some("  play.example.com  ".to_owned()));
        node.set_base_directory("/srv/leaf").expect("absolute path");
        node.set_upload_size_bytes(1_048_576);
        node.set_public(false);
        node.set_description(Some("  EU node  ".to_owned()));
        node.set_tags([" web ".to_owned(), "eu".to_owned(), "web".to_owned()])
            .expect("valid tags");

        assert_eq!(node.scheme(), NodeScheme::Http);
        assert_eq!(node.daemon_connect_port(), 9443);
        assert_eq!(node.daemon_listen_port(), 9444);
        assert_eq!(node.daemon_sftp_port(), 2222);
        assert_eq!(node.sftp_alias(), Some("play.example.com"));
        assert_eq!(node.base_directory(), "/srv/leaf");
        assert_eq!(node.upload_size_bytes(), 1_048_576);
        assert!(!node.is_public());
        assert_eq!(node.description(), Some("EU node"));
        assert_eq!(
            node.tags().iter().map(String::as_str).collect::<Vec<_>>(),
            ["eu", "web"]
        );
    }

    #[test]
    fn loopback_addresses_are_rejected() {
        for address in [
            "localhost",
            "LOCALHOST",
            "localhost.",
            "127.0.0.1",
            "127.5.6.7",
            "::1",
            "[::1]",
        ] {
            let error = Node::new(
                NodeId::new(),
                "node-1".to_owned(),
                address.to_owned(),
                9090,
                "rack-a".to_owned(),
                NodeStatus::Offline,
            )
            .expect_err("a loopback address is not a node address");

            assert!(
                matches!(error, DomainError::Validation { field, .. } if field == "hostname"),
                "{address}: {error}"
            );

            let mut existing = node();
            assert!(
                existing.set_hostname(address.to_owned()).is_err(),
                "{address}"
            );
            assert_eq!(
                existing.hostname(),
                "10.0.0.5",
                "the rejected address must not apply"
            );
        }

        for address in ["node.example.com", "10.0.0.5", "2001:db8::1"] {
            let mut existing = node();
            existing
                .set_hostname(address.to_owned())
                .expect("a routable address is accepted");
            assert_eq!(existing.hostname(), address);
        }
    }

    #[test]
    fn behind_proxy_node_uses_connect_port_as_listen_port() {
        let mut node = node();
        node.set_daemon_connect_port(9443).expect("valid port");
        node.set_daemon_listen_port(9444).expect("valid port");

        node.set_behind_proxy(true);

        assert!(node.is_behind_proxy());
        assert_eq!(node.daemon_listen_port(), 9443);

        node.set_daemon_connect_port(9555).expect("valid port");
        assert_eq!(node.daemon_listen_port(), 9555);

        let error = node
            .set_daemon_listen_port(7000)
            .expect_err("a behind-proxy node cannot listen on another port");
        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "daemon_listen_port"),
            "{error}"
        );
        assert_eq!(node.daemon_listen_port(), 9555);

        node.set_behind_proxy(false);
        node.set_daemon_listen_port(7000).expect("a direct node");
        assert_eq!(node.daemon_listen_port(), 7000);
    }

    #[test]
    fn invalid_connection_fields_are_rejected() {
        let mut node = node();

        for (result, expected) in [
            (node.set_daemon_listen_port(0), "daemon_listen_port"),
            (node.set_daemon_connect_port(0), "daemon_connect_port"),
            (node.set_daemon_sftp_port(0), "daemon_sftp_port"),
        ] {
            let error = result.expect_err("port zero is not a listening port");
            assert!(
                matches!(error, DomainError::Validation { field, .. } if field == expected),
                "{expected}"
            );
        }

        let error = "ftp".parse::<NodeScheme>().expect_err("not a scheme");
        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "scheme"),
            "{error}"
        );

        assert!(node.set_base_directory("relative/path").is_err());
        assert!(node.set_base_directory("  ").is_err());
        assert_eq!(node.base_directory(), "/var/lib/leaf/volumes");

        assert!(node.set_tags(["ok".to_owned(), "  ".to_owned()]).is_err());
        assert!(node.tags().is_empty(), "rejected tags do not apply");

        node.set_sftp_alias(Some("  ".to_owned()));
        assert_eq!(node.sftp_alias(), None);
        node.set_description(Some("  ".to_owned()));
        assert_eq!(node.description(), None);
    }

    #[test]
    fn connection_fields_round_trip_through_serde() {
        let mut node = node();
        node.set_scheme(NodeScheme::Http);
        node.set_behind_proxy(true);
        node.set_daemon_connect_port(9443).expect("valid port");
        node.set_daemon_sftp_port(2222).expect("valid port");
        node.set_sftp_alias(Some("play.example.com".to_owned()));
        node.set_base_directory("/srv/leaf").expect("absolute path");
        node.set_upload_size_bytes(1_048_576);
        node.set_public(false);
        node.set_description(Some("EU node".to_owned()));
        node.set_tags(["eu".to_owned(), "web".to_owned()])
            .expect("valid tags");

        let json = serde_json::to_string(&node).expect("serializes");

        assert_eq!(
            serde_json::from_str::<Node>(&json).expect("deserializes"),
            node
        );
    }
}
