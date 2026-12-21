//! Storage pools bound to node data roots and the executor request types.

use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use serde::{Deserialize, Serialize};

use crate::data_root::{DataRoot, DataRootPurpose, NodeDataRoot};
use crate::pool::{PoolKind, StoragePool};

/// The data root a storage pool is bound to on one node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoolRootBinding {
    node_id: NodeId,
    root_name: String,
}

impl PoolRootBinding {
    /// Binds a pool to the named root on `node_id`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the root name is blank.
    pub fn new(node_id: NodeId, root_name: impl Into<String>) -> Result<Self, DomainError> {
        let root_name = root_name.into();
        if root_name.trim().is_empty() {
            return Err(DomainError::validation("root", "blank"));
        }
        Ok(Self { node_id, root_name })
    }

    /// The node that owns the root.
    #[must_use]
    pub fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// The bound root's name.
    #[must_use]
    pub fn root_name(&self) -> &str {
        &self.root_name
    }
}

/// Validates that `pool` is bound to a usable data root on `node_id`.
///
/// The pool must carry a binding for `node_id`, and the named root must exist
/// on that node, serve [`DataRootPurpose::Volumes`], and report available,
/// writable health. Every rejection names the root.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the pool is unbound, the binding
/// names another node, or the root is unknown, belongs to another node, or
/// lacks the volumes purpose, and [`DomainError::NotAcceptable`] when the
/// root's health is unknown, unavailable, read-only, or full.
pub fn validate_pool_binding(
    pool: &StoragePool,
    node_id: NodeId,
    roots: &[NodeDataRoot],
) -> Result<(), DomainError> {
    let binding = pool.root_binding().ok_or_else(|| {
        DomainError::validation(
            "root",
            format!("pool `{}` is not bound to a data root", pool.name()),
        )
    })?;
    if binding.node_id() != node_id {
        return Err(DomainError::validation(
            "root",
            format!(
                "data root `{}` is bound to another node",
                binding.root_name()
            ),
        ));
    }
    let root_name = binding.root_name();
    let root = roots
        .iter()
        .find(|root| root.node_id() == node_id && root.name() == root_name)
        .or_else(|| roots.iter().find(|root| root.name() == root_name));
    DataRoot::validate_placement(root_name, root, node_id, DataRootPurpose::Volumes, 0)
}

/// A storage pool creation request forwarded to a node's pool executor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoolRequest {
    name: String,
    driver: PoolKind,
    root_name: String,
    source: String,
}

impl PoolRequest {
    /// Builds a pool request after validating its fields.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the pool name, root name, or
    /// source path is blank.
    pub fn new(
        name: impl Into<String>,
        driver: PoolKind,
        root_name: impl Into<String>,
        source: impl Into<String>,
    ) -> Result<Self, DomainError> {
        let name = name.into();
        let root_name = root_name.into();
        let source = source.into();
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        if root_name.trim().is_empty() {
            return Err(DomainError::validation("root", "blank"));
        }
        if source.trim().is_empty() {
            return Err(DomainError::validation("source", "blank"));
        }
        Ok(Self {
            name,
            driver,
            root_name,
            source,
        })
    }

    /// The pool name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The pool's storage driver.
    #[must_use]
    pub fn driver(&self) -> PoolKind {
        self.driver
    }

    /// The data root the pool is bound to.
    #[must_use]
    pub fn root_name(&self) -> &str {
        &self.root_name
    }

    /// The absolute directory backing the root.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }
}

/// What a node's pool executor reports after creating a pool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoolResult {
    name: String,
    driver: PoolKind,
    source: String,
}

impl PoolResult {
    /// Builds a result after validating its fields.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the pool name or source path
    /// is blank.
    pub fn new(
        name: impl Into<String>,
        driver: PoolKind,
        source: impl Into<String>,
    ) -> Result<Self, DomainError> {
        let name = name.into();
        let source = source.into();
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        if source.trim().is_empty() {
            return Err(DomainError::validation("source", "blank"));
        }
        Ok(Self {
            name,
            driver,
            source,
        })
    }

    /// The pool name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The pool's storage driver.
    #[must_use]
    pub fn driver(&self) -> PoolKind {
        self.driver
    }

    /// The absolute directory backing the pool.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }
}
