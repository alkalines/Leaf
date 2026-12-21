//! Storage pools, capacity reporting, and deletion guards.

use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use serde::{Deserialize, Serialize};

use crate::ids::PoolId;
use crate::pool_binding::PoolRootBinding;

/// The storage backend a pool is backed by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PoolKind {
    /// Directory-backed storage.
    File,
    /// LVM volume group.
    Lvm,
    /// ZFS pool.
    Zfs,
    /// Ceph cluster.
    Ceph,
    /// Another node-supported backend.
    Other,
}

impl PoolKind {
    /// Every kind, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 5] {
        [Self::File, Self::Lvm, Self::Zfs, Self::Ceph, Self::Other]
    }

    /// The wire form of the kind.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Lvm => "lvm",
            Self::Zfs => "zfs",
            Self::Ceph => "ceph",
            Self::Other => "other",
        }
    }
}

impl fmt::Display for PoolKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for PoolKind {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "file" => Ok(Self::File),
            "lvm" => Ok(Self::Lvm),
            "zfs" => Ok(Self::Zfs),
            "ceph" => Ok(Self::Ceph),
            "other" => Ok(Self::Other),
            other => Err(DomainError::validation(
                "kind",
                format!("unknown pool kind `{other}`"),
            )),
        }
    }
}

/// Capacity of a storage pool in bytes.
///
/// A provider that cannot report capacity leaves the value unknown rather than
/// guessing: [`PoolCapacity::unknown`] is distinct from zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoolCapacity {
    total_bytes: Option<u64>,
    used_bytes: Option<u64>,
}

impl PoolCapacity {
    /// Known capacity.
    #[must_use]
    pub const fn known(total_bytes: u64, used_bytes: u64) -> Self {
        Self {
            total_bytes: Some(total_bytes),
            used_bytes: Some(used_bytes),
        }
    }

    /// Unknown capacity.
    #[must_use]
    pub const fn unknown() -> Self {
        Self {
            total_bytes: None,
            used_bytes: None,
        }
    }

    /// Total space in bytes, when reported.
    #[must_use]
    pub fn total_bytes(&self) -> Option<u64> {
        self.total_bytes
    }

    /// Used space in bytes, when reported.
    #[must_use]
    pub fn used_bytes(&self) -> Option<u64> {
        self.used_bytes
    }

    /// Free space in bytes, when both total and used are known.
    #[must_use]
    pub fn free_bytes(&self) -> Option<u64> {
        match (self.total_bytes, self.used_bytes) {
            (Some(total), Some(used)) => Some(total.saturating_sub(used)),
            _ => None,
        }
    }

    /// Whether capacity was reported.
    #[must_use]
    pub fn is_known(&self) -> bool {
        self.total_bytes.is_some()
    }
}

/// A storage pool serving server disks and volumes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoragePool {
    id: PoolId,
    name: String,
    kind: PoolKind,
    path: String,
    #[serde(default)]
    root_binding: Option<PoolRootBinding>,
    nodes: BTreeSet<NodeId>,
    capacity: PoolCapacity,
}

impl StoragePool {
    /// Create a pool with unknown capacity until a node reports it.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn new(
        id: PoolId,
        name: String,
        kind: PoolKind,
        path: String,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }

        Ok(Self {
            id,
            name,
            kind,
            path,
            root_binding: None,
            nodes: BTreeSet::new(),
            capacity: PoolCapacity::unknown(),
        })
    }

    /// Create a pool bound to a data root on one node.
    ///
    /// The binding is validated separately by
    /// [`crate::validate_pool_binding`] against the node's reported roots.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn new_bound(
        id: PoolId,
        name: String,
        kind: PoolKind,
        path: String,
        binding: PoolRootBinding,
    ) -> Result<Self, DomainError> {
        let mut pool = Self::new(id, name, kind, path)?;
        pool.root_binding = Some(binding);
        Ok(pool)
    }

    /// The pool identifier.
    #[must_use]
    pub fn id(&self) -> PoolId {
        self.id
    }

    /// The pool name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The backend kind.
    #[must_use]
    pub fn kind(&self) -> PoolKind {
        self.kind
    }

    /// The path or backend configuration.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The nodes the pool is associated with.
    #[must_use]
    pub fn nodes(&self) -> &BTreeSet<NodeId> {
        &self.nodes
    }

    /// The last reported capacity.
    #[must_use]
    pub fn capacity(&self) -> PoolCapacity {
        self.capacity
    }

    /// The data root this pool is bound to, when it is bound.
    #[must_use]
    pub fn root_binding(&self) -> Option<&PoolRootBinding> {
        self.root_binding.as_ref()
    }

    /// Associate a node with the pool.
    pub fn add_node(&mut self, node: NodeId) {
        self.nodes.insert(node);
    }

    /// Disassociate a node from the pool.
    pub fn remove_node(&mut self, node: NodeId) -> bool {
        self.nodes.remove(&node)
    }

    /// Record capacity reported by a node.
    pub fn report_capacity(&mut self, capacity: PoolCapacity) {
        self.capacity = capacity;
    }

    /// Edit the pool's name and path.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn edit(&mut self, name: String, path: String) -> Result<(), DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }

        self.name = name;
        self.path = path;
        Ok(())
    }

    /// Refuse changing the pool's driver on an existing pool.
    ///
    /// A pool's driver is fixed when the node creates the pool; changing it
    /// requires a restart, so the panel rejects the change as
    /// restart-required.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotAcceptable`] naming the pool and both
    /// drivers.
    pub fn ensure_driver_unchanged(&self, driver: PoolKind) -> Result<(), DomainError> {
        if driver != self.kind {
            return Err(DomainError::not_acceptable(format!(
                "changing the driver of pool `{}` from `{}` to `{driver}` requires a restart",
                self.name, self.kind
            )));
        }

        Ok(())
    }

    /// Refuse deleting the pool while a server disk or volume uses it.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when in use.
    pub fn ensure_deletable(&self, in_use: bool) -> Result<(), DomainError> {
        if in_use {
            return Err(DomainError::conflict(
                "the pool is in use by a server or volume",
            ));
        }

        Ok(())
    }

    /// Refuse allocating `requested_bytes` when they exceed free space.
    ///
    /// A pool with unknown capacity accepts the request: the node validates it.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the request exceeds free space.
    pub fn ensure_free_space(&self, requested_bytes: u64) -> Result<(), DomainError> {
        if let Some(free) = self.capacity.free_bytes()
            && requested_bytes > free
        {
            return Err(DomainError::conflict(
                "the pool does not have enough free space",
            ));
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool() -> StoragePool {
        StoragePool::new(
            PoolId::new(),
            "local-zfs".to_owned(),
            PoolKind::Zfs,
            "rpool".to_owned(),
        )
        .expect("valid pool")
    }

    #[test]
    fn capacity_unknown_until_reported() {
        let mut pool = pool();
        assert!(!pool.capacity().is_known());
        assert_eq!(pool.capacity().free_bytes(), None);

        pool.report_capacity(PoolCapacity::known(100, 40));
        assert!(pool.capacity().is_known());
        assert_eq!(pool.capacity().free_bytes(), Some(60));
    }

    #[test]
    fn deletion_is_refused_when_in_use() {
        let pool = pool();
        let error = pool
            .ensure_deletable(true)
            .expect_err("used by a server disk");
        assert!(matches!(error, DomainError::Conflict(_)));
        pool.ensure_deletable(false).expect("unused");
    }

    #[test]
    fn free_space_is_enforced_when_known() {
        let mut pool = pool();
        pool.report_capacity(PoolCapacity::known(100, 40));

        let error = pool.ensure_free_space(61).expect_err("exceeds free space");
        assert!(matches!(error, DomainError::Conflict(_)));
        pool.ensure_free_space(60).expect("fits exactly");
    }

    #[test]
    fn unknown_capacity_accepts_requests() {
        let pool = pool();
        pool.ensure_free_space(u64::MAX).expect("node validates");
    }

    #[test]
    fn kind_round_trips_and_rejects_unknown() {
        for kind in PoolKind::all() {
            assert_eq!(PoolKind::from_str(kind.as_str()).expect("known"), kind);
        }
        assert!(PoolKind::from_str("nfs").is_err());
    }
}
