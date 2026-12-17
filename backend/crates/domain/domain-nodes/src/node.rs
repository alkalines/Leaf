//! A compute node that hosts server instances.

use jiff::Timestamp;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use serde::{Deserialize, Serialize};

use crate::status::NodeStatus;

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
    /// Instance kinds the node serves; empty means every kind.
    #[serde(default)]
    kinds: Vec<String>,
    /// Total memory, in megabytes; zero means unknown.
    #[serde(default)]
    memory_total_mb: u64,
    /// Total disk, in gigabytes; zero means unknown.
    #[serde(default)]
    disk_total_gb: u64,
}

impl Node {
    /// Build a node from values validated here.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name or hostname is blank
    /// or the port is zero.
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

        if hostname.trim().is_empty() {
            return Err(DomainError::validation("hostname", "blank"));
        }

        if port == 0 {
            return Err(DomainError::validation(
                "port",
                "must be between 1 and 65535",
            ));
        }

        Ok(Self {
            id,
            name,
            hostname,
            port,
            location,
            status,
            last_seen: None,
            certificate_fingerprint: None,
            kinds: default_kinds(),
            memory_total_mb: 0,
            disk_total_gb: 0,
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

    /// Record the fingerprint of the certificate the node presented.
    pub fn set_certificate_fingerprint(&mut self, fingerprint: Option<String>) {
        self.certificate_fingerprint = fingerprint;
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
    /// Returns [`DomainError::Validation`] when the hostname is blank.
    pub fn set_hostname(&mut self, hostname: String) -> Result<(), DomainError> {
        if hostname.trim().is_empty() {
            return Err(DomainError::validation("hostname", "blank"));
        }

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
}

/// The instance kinds a node serves when none is configured.
fn default_kinds() -> Vec<String> {
    vec!["container".to_owned(), "vm".to_owned(), "game".to_owned()]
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
}
