//! Disks reported by nodes, orphaned disks, and hardware health.

use std::collections::BTreeSet;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};
use serde::{Deserialize, Serialize};

use crate::ids::{OrphanedDiskId, PoolId};

/// One disk on a node, attached to a server or orphaned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerDisk {
    server_id: ServerId,
    node_id: NodeId,
    pool_id: PoolId,
    name: String,
    size_gb: u64,
    format: String,
}

impl ServerDisk {
    /// Record a disk attached to a server.
    #[must_use]
    pub fn new(
        server_id: ServerId,
        node_id: NodeId,
        pool_id: PoolId,
        name: String,
        size_gb: u64,
        format: String,
    ) -> Self {
        Self {
            server_id,
            node_id,
            pool_id,
            name,
            size_gb,
            format,
        }
    }

    /// The server holding the disk.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.server_id
    }

    /// The node holding the disk.
    #[must_use]
    pub fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// The pool holding the disk.
    #[must_use]
    pub fn pool_id(&self) -> PoolId {
        self.pool_id
    }

    /// The disk name on the node.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The disk size in gigabytes.
    #[must_use]
    pub fn size_gb(&self) -> u64 {
        self.size_gb
    }

    /// The on-disk format.
    #[must_use]
    pub fn format(&self) -> &str {
        &self.format
    }
}

/// A disk a node reported that no server or volume owns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrphanedDisk {
    id: OrphanedDiskId,
    node_id: NodeId,
    pool_id: PoolId,
    name: String,
    size_gb: u64,
    format: String,
}

impl OrphanedDisk {
    /// Record an orphaned disk.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn new(
        id: OrphanedDiskId,
        node_id: NodeId,
        pool_id: PoolId,
        name: String,
        size_gb: u64,
        format: String,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }

        Ok(Self {
            id,
            node_id,
            pool_id,
            name,
            size_gb,
            format,
        })
    }

    /// The orphan record identifier.
    #[must_use]
    pub fn id(&self) -> OrphanedDiskId {
        self.id
    }

    /// The node holding the disk.
    #[must_use]
    pub fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// The pool holding the disk.
    #[must_use]
    pub fn pool_id(&self) -> PoolId {
        self.pool_id
    }

    /// The disk name on the node.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The disk size in gigabytes.
    #[must_use]
    pub fn size_gb(&self) -> u64 {
        self.size_gb
    }

    /// The on-disk format.
    #[must_use]
    pub fn format(&self) -> &str {
        &self.format
    }

    /// Refuse removing the disk unless the caller explicitly confirmed it.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when confirmation is missing.
    pub fn ensure_confirmed(&self, confirmed: bool) -> Result<(), DomainError> {
        if !confirmed {
            return Err(DomainError::validation(
                "confirmation",
                "removing an orphaned disk requires explicit confirmation",
            ));
        }

        Ok(())
    }
}

/// SMART health of one physical disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SmartStatus {
    /// The disk reports healthy.
    Healthy,
    /// The disk reports failing.
    Failing,
    /// SMART data is unavailable.
    Unknown,
}

/// A physical disk's SMART report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmartReport {
    device: String,
    status: SmartStatus,
}

impl SmartReport {
    /// Record a SMART report.
    #[must_use]
    pub fn new(device: String, status: SmartStatus) -> Self {
        Self { device, status }
    }

    /// The device path.
    #[must_use]
    pub fn device(&self) -> &str {
        &self.device
    }

    /// The reported health.
    #[must_use]
    pub fn status(&self) -> SmartStatus {
        self.status
    }

    /// Whether the disk is failing.
    #[must_use]
    pub fn is_failing(&self) -> bool {
        self.status == SmartStatus::Failing
    }
}

/// The health of a RAID array.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RaidStatus {
    /// All members are online.
    Healthy,
    /// At least one member is missing or failed.
    Degraded,
    /// The array cannot serve data.
    Failed,
    /// No array state was reported.
    Unknown,
}

/// A RAID array's status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RaidArray {
    name: String,
    level: String,
    status: RaidStatus,
    members: BTreeSet<String>,
}

impl RaidArray {
    /// Record a RAID array.
    #[must_use]
    pub fn new(name: String, level: String, status: RaidStatus) -> Self {
        Self {
            name,
            level,
            status,
            members: BTreeSet::new(),
        }
    }

    /// The array name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The RAID level.
    #[must_use]
    pub fn level(&self) -> &str {
        &self.level
    }

    /// The reported status.
    #[must_use]
    pub fn status(&self) -> RaidStatus {
        self.status
    }

    /// The member devices.
    #[must_use]
    pub fn members(&self) -> &BTreeSet<String> {
        &self.members
    }

    /// Add a member device.
    pub fn add_member(&mut self, device: String) {
        self.members.insert(device);
    }

    /// Whether the array is degraded.
    #[must_use]
    pub fn is_degraded(&self) -> bool {
        self.status == RaidStatus::Degraded
    }
}

/// Capacity and disk count for one node and pool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageOverviewEntry {
    /// The node.
    pub node_id: NodeId,
    /// The pool.
    pub pool_id: PoolId,
    /// Reported capacity.
    pub capacity: crate::pool::PoolCapacity,
    /// Disk count in the pool.
    pub disk_count: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orphan_requires_confirmation_before_removal() {
        let orphan = OrphanedDisk::new(
            OrphanedDiskId::new(),
            NodeId::new(),
            PoolId::new(),
            "vm-100-disk-1".to_owned(),
            20,
            "qcow2".to_owned(),
        )
        .expect("valid orphan");

        let error = orphan
            .ensure_confirmed(false)
            .expect_err("needs confirmation");
        assert!(matches!(error, DomainError::Validation { field, .. } if field == "confirmation"));
        orphan.ensure_confirmed(true).expect("confirmed");
    }

    #[test]
    fn smart_failure_is_reported() {
        let report = SmartReport::new("/dev/sda".to_owned(), SmartStatus::Failing);
        assert!(report.is_failing());
        assert_eq!(report.device(), "/dev/sda");
    }

    #[test]
    fn raid_degradation_is_reported() {
        let mut array = RaidArray::new("md0".to_owned(), "raid1".to_owned(), RaidStatus::Degraded);
        array.add_member("/dev/sda1".to_owned());

        assert!(array.is_degraded());
        assert!(array.members().contains("/dev/sda1"));
    }

    #[test]
    fn blank_orphan_name_is_rejected() {
        assert!(
            OrphanedDisk::new(
                OrphanedDiskId::new(),
                NodeId::new(),
                PoolId::new(),
                " ".to_owned(),
                1,
                "raw".to_owned(),
            )
            .is_err()
        );
    }
}
