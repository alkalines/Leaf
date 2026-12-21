//! Named data roots, health, placement rules, and migration between roots.

use std::collections::HashSet;
use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use serde::{Deserialize, Serialize};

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
    /// Every purpose, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 5] {
        [
            Self::Volumes,
            Self::Backups,
            Self::Archives,
            Self::Temp,
            Self::Media,
        ]
    }

    /// The wire form of the purpose.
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

impl fmt::Display for DataRootPurpose {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for DataRootPurpose {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "volumes" => Ok(Self::Volumes),
            "backups" => Ok(Self::Backups),
            "archives" => Ok(Self::Archives),
            "temp" => Ok(Self::Temp),
            "media" => Ok(Self::Media),
            other => Err(DomainError::validation(
                "purpose",
                format!("unknown data root purpose `{other}`"),
            )),
        }
    }
}

/// Health of a data root as last reported by its node.
///
/// `available` means the root can accept new placement right now, so an
/// available root is always writable. An unavailable root always carries the
/// reason it was refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataRootHealth {
    available: bool,
    writable: bool,
    capacity_bytes: u64,
    free_bytes: u64,
    reason: Option<String>,
}

impl DataRootHealth {
    /// Builds a health report after validating its invariants.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when free space exceeds capacity,
    /// the root is available while unwritable, or an unavailable root carries
    /// no reason.
    pub fn new(
        available: bool,
        writable: bool,
        capacity_bytes: u64,
        free_bytes: u64,
        reason: Option<String>,
    ) -> Result<Self, DomainError> {
        if free_bytes > capacity_bytes {
            return Err(DomainError::validation(
                "free_bytes",
                "free space exceeds capacity",
            ));
        }
        if available && !writable {
            return Err(DomainError::validation(
                "available",
                "an available root must be writable",
            ));
        }
        if !available && reason.as_deref().is_none_or(|text| text.trim().is_empty()) {
            return Err(DomainError::validation(
                "reason",
                "an unavailable root requires a reason",
            ));
        }
        Ok(Self {
            available,
            writable,
            capacity_bytes,
            free_bytes,
            reason,
        })
    }

    /// Whether the root can accept new placement.
    #[must_use]
    pub fn available(&self) -> bool {
        self.available
    }

    /// Whether the filesystem is writable.
    #[must_use]
    pub fn writable(&self) -> bool {
        self.writable
    }

    /// Total filesystem capacity in bytes.
    #[must_use]
    pub fn capacity_bytes(&self) -> u64 {
        self.capacity_bytes
    }

    /// Free filesystem space in bytes.
    #[must_use]
    pub fn free_bytes(&self) -> u64 {
        self.free_bytes
    }

    /// Why the root is unavailable, when it is.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    /// Whether the root can hold `required_bytes` on top of `reserve_bytes`.
    #[must_use]
    pub fn is_usable_for(&self, required_bytes: u64, reserve_bytes: u64) -> bool {
        self.available
            && self.writable
            && self.free_bytes.saturating_sub(reserve_bytes) >= required_bytes
    }
}

/// A configured data root on one node together with its last reported health.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeDataRoot {
    node_id: NodeId,
    name: String,
    path: String,
    purposes: Vec<DataRootPurpose>,
    reserve_bytes: u64,
    health: Option<DataRootHealth>,
}

impl NodeDataRoot {
    /// Builds a node data root after validating its fields.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name or path is blank, the
    /// purposes list is empty, or a purpose repeats.
    pub fn new(
        node_id: NodeId,
        name: impl Into<String>,
        path: impl Into<String>,
        purposes: Vec<DataRootPurpose>,
        reserve_bytes: u64,
        health: Option<DataRootHealth>,
    ) -> Result<Self, DomainError> {
        let name = name.into();
        let path = path.into();
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        if path.trim().is_empty() {
            return Err(DomainError::validation("path", "blank"));
        }
        if purposes.is_empty() {
            return Err(DomainError::validation(
                "purposes",
                "at least one purpose is required",
            ));
        }
        let mut seen = HashSet::new();
        for purpose in &purposes {
            if !seen.insert(*purpose) {
                return Err(DomainError::validation(
                    "purposes",
                    format!("duplicate purpose `{}`", purpose.as_str()),
                ));
            }
        }
        Ok(Self {
            node_id,
            name,
            path,
            purposes,
            reserve_bytes,
            health,
        })
    }

    /// The node that owns the root.
    #[must_use]
    pub fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// The configured root name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The directory backing the root.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The purposes the root serves.
    #[must_use]
    pub fn purposes(&self) -> &[DataRootPurpose] {
        &self.purposes
    }

    /// The capacity reserved on the root.
    #[must_use]
    pub fn reserve_bytes(&self) -> u64 {
        self.reserve_bytes
    }

    /// The last reported health, when the node has reported one.
    #[must_use]
    pub fn health(&self) -> Option<&DataRootHealth> {
        self.health.as_ref()
    }

    /// Whether the root serves `purpose`.
    #[must_use]
    pub fn serves(&self, purpose: DataRootPurpose) -> bool {
        self.purposes.contains(&purpose)
    }

    /// Whether the root can hold `required_bytes` for `purpose`.
    #[must_use]
    pub fn is_usable_for(&self, purpose: DataRootPurpose, required_bytes: u64) -> bool {
        self.serves(purpose)
            && self
                .health
                .as_ref()
                .is_some_and(|health| health.is_usable_for(required_bytes, self.reserve_bytes))
    }
}

/// Placement rules for workloads on node data roots.
pub struct DataRoot;

impl DataRoot {
    /// Validates placing a workload on the named root.
    ///
    /// The root must exist, belong to `node_id`, serve `purpose`, and report
    /// health that accepts `required_bytes` on top of its reserve. Every
    /// rejection names the root.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unknown root, a root on
    /// another node, or a root without the purpose, and
    /// [`DomainError::NotAcceptable`] for a root whose health is unknown,
    /// unavailable, read-only, or lacks free space.
    pub fn validate_placement(
        root_name: &str,
        root: Option<&NodeDataRoot>,
        node_id: NodeId,
        purpose: DataRootPurpose,
        required_bytes: u64,
    ) -> Result<(), DomainError> {
        let root = root_on_node(root_name, root, node_id)?;
        if !root.serves(purpose) {
            return Err(DomainError::validation(
                "root",
                format!(
                    "data root `{root_name}` does not serve purpose `{}`",
                    purpose.as_str()
                ),
            ));
        }
        require_usable(root_name, root)?;
        if !root.is_usable_for(purpose, required_bytes) {
            return Err(DomainError::not_acceptable(format!(
                "data root `{root_name}` lacks {required_bytes} bytes of unreserved free space"
            )));
        }
        Ok(())
    }

    /// Validates a migration source root: it must exist on `node_id`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unknown root or one on
    /// another node.
    pub fn validate_migration_source(
        root_name: &str,
        root: Option<&NodeDataRoot>,
        node_id: NodeId,
    ) -> Result<(), DomainError> {
        root_on_node(root_name, root, node_id).map(|_| ())
    }

    /// Validates a migration target root: it must exist on `node_id` and
    /// report available, writable health.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unknown root or one on
    /// another node, and [`DomainError::NotAcceptable`] for a root whose health
    /// is unknown, unavailable, or read-only.
    pub fn validate_migration_target(
        root_name: &str,
        root: Option<&NodeDataRoot>,
        node_id: NodeId,
    ) -> Result<(), DomainError> {
        let root = root_on_node(root_name, root, node_id)?;
        require_usable(root_name, root)
    }
}

/// Resolves `root` and checks that it belongs to `node_id`.
fn root_on_node<'a>(
    root_name: &str,
    root: Option<&'a NodeDataRoot>,
    node_id: NodeId,
) -> Result<&'a NodeDataRoot, DomainError> {
    let root = root.ok_or_else(|| {
        DomainError::validation("root", format!("unknown data root `{root_name}`"))
    })?;
    if root.node_id() != node_id {
        return Err(DomainError::validation(
            "root",
            format!("data root `{root_name}` belongs to another node"),
        ));
    }
    Ok(root)
}

/// Requires reported health that is available and writable.
fn require_usable(root_name: &str, root: &NodeDataRoot) -> Result<(), DomainError> {
    let health = root.health().ok_or_else(|| {
        DomainError::not_acceptable(format!("data root `{root_name}` health is unknown"))
    })?;
    if !health.available() {
        let reason = health.reason().unwrap_or("unavailable");
        return Err(DomainError::not_acceptable(format!(
            "data root `{root_name}` is unavailable: {reason}"
        )));
    }
    if !health.writable() {
        return Err(DomainError::not_acceptable(format!(
            "data root `{root_name}` is read-only"
        )));
    }
    Ok(())
}

/// Where a workload's data is placed on its node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootPlacement {
    workload: String,
    node_id: NodeId,
    root_name: String,
}

impl RootPlacement {
    /// Builds a placement after validating its fields.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the workload or root name is
    /// blank.
    pub fn new(
        workload: impl Into<String>,
        node_id: NodeId,
        root_name: impl Into<String>,
    ) -> Result<Self, DomainError> {
        let workload = workload.into();
        let root_name = root_name.into();
        if workload.trim().is_empty() {
            return Err(DomainError::validation("workload", "blank"));
        }
        if root_name.trim().is_empty() {
            return Err(DomainError::validation("root", "blank"));
        }
        Ok(Self {
            workload,
            node_id,
            root_name,
        })
    }

    /// The workload whose data is placed.
    #[must_use]
    pub fn workload(&self) -> &str {
        &self.workload
    }

    /// The node holding the data.
    #[must_use]
    pub fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// The root holding the data.
    #[must_use]
    pub fn root_name(&self) -> &str {
        &self.root_name
    }
}

/// The lifecycle state of a migration between data roots.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RootMigrationState {
    /// Data is being copied; `progress_percent` is between 0 and 100.
    InProgress {
        /// Copy progress reported by the node.
        progress_percent: u8,
    },
    /// The copy is complete and verified; the new placement may be committed.
    Verified,
    /// The panel committed the new placement.
    Committed,
    /// The migration failed and kept the original placement.
    Failed {
        /// Why the migration failed.
        reason: String,
    },
}

/// One observation of an in-flight migration reported by a node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum DataRootMigrationStatus {
    /// The node is still copying data.
    InProgress {
        /// Copy progress between 0 and 100.
        progress_percent: u8,
    },
    /// The copy is complete and verified.
    Verified,
    /// The node could not complete the copy.
    Failed {
        /// Why the copy failed.
        reason: String,
    },
}

impl DataRootMigrationStatus {
    /// Builds an in-progress status after checking the progress range.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when progress exceeds 100.
    pub fn in_progress(progress_percent: u8) -> Result<Self, DomainError> {
        if progress_percent > 100 {
            return Err(DomainError::validation(
                "progress_percent",
                "must be at most 100",
            ));
        }
        Ok(Self::InProgress { progress_percent })
    }

    /// A verified status.
    #[must_use]
    pub fn verified() -> Self {
        Self::Verified
    }

    /// Builds a failed status after checking the reason is not blank.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the reason is blank.
    pub fn failed(reason: impl Into<String>) -> Result<Self, DomainError> {
        let reason = reason.into();
        if reason.trim().is_empty() {
            return Err(DomainError::validation("reason", "blank"));
        }
        Ok(Self::Failed { reason })
    }

    /// Whether the migration reached a terminal state.
    #[must_use]
    pub fn is_terminal(&self) -> bool {
        !matches!(self, Self::InProgress { .. })
    }
}

/// A migration of one workload's data between two data roots on its node.
///
/// The new placement is committed only after the copy is verified; a failed
/// migration keeps the original placement, and the source data stays on the
/// source root until the node reports the move succeeded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RootMigration {
    workload: String,
    node_id: NodeId,
    from_root: String,
    to_root: String,
    state: RootMigrationState,
}

impl RootMigration {
    /// Starts a migration from `from_root` to `to_root`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a name is blank or both roots
    /// are the same.
    pub fn new(
        workload: impl Into<String>,
        node_id: NodeId,
        from_root: impl Into<String>,
        to_root: impl Into<String>,
    ) -> Result<Self, DomainError> {
        let workload = workload.into();
        let from_root = from_root.into();
        let to_root = to_root.into();
        if workload.trim().is_empty() {
            return Err(DomainError::validation("workload", "blank"));
        }
        if from_root.trim().is_empty() {
            return Err(DomainError::validation("from_root", "blank"));
        }
        if to_root.trim().is_empty() {
            return Err(DomainError::validation("to_root", "blank"));
        }
        if from_root == to_root {
            return Err(DomainError::validation(
                "to_root",
                "the migration target must differ from the source root",
            ));
        }
        Ok(Self {
            workload,
            node_id,
            from_root,
            to_root,
            state: RootMigrationState::InProgress {
                progress_percent: 0,
            },
        })
    }

    /// The workload being moved.
    #[must_use]
    pub fn workload(&self) -> &str {
        &self.workload
    }

    /// The node holding the data.
    #[must_use]
    pub fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// The source root.
    #[must_use]
    pub fn from_root(&self) -> &str {
        &self.from_root
    }

    /// The target root.
    #[must_use]
    pub fn to_root(&self) -> &str {
        &self.to_root
    }

    /// The current migration state.
    #[must_use]
    pub fn state(&self) -> &RootMigrationState {
        &self.state
    }

    /// The root that currently holds the workload's placement.
    ///
    /// Stays on the source root until the migration is committed.
    #[must_use]
    pub fn placement_root(&self) -> &str {
        if self.state == RootMigrationState::Committed {
            &self.to_root
        } else {
            &self.from_root
        }
    }

    /// Records copy progress reported by the node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the migration is not in progress
    /// or progress regresses, and [`DomainError::Validation`] when progress
    /// exceeds 100.
    pub fn report_progress(&mut self, progress_percent: u8) -> Result<(), DomainError> {
        if progress_percent > 100 {
            return Err(DomainError::validation(
                "progress_percent",
                "must be at most 100",
            ));
        }
        match self.state {
            RootMigrationState::InProgress {
                progress_percent: current,
            } if progress_percent >= current => {
                self.state = RootMigrationState::InProgress { progress_percent };
                Ok(())
            }
            RootMigrationState::InProgress { .. } => {
                Err(DomainError::conflict("migration progress must not regress"))
            }
            _ => Err(DomainError::conflict(
                "progress can only be reported while the migration is in progress",
            )),
        }
    }

    /// Marks the copy as verified, allowing the placement to be committed.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the migration is not in progress.
    pub fn verify(&mut self) -> Result<(), DomainError> {
        match self.state {
            RootMigrationState::InProgress { .. } => {
                self.state = RootMigrationState::Verified;
                Ok(())
            }
            _ => Err(DomainError::conflict(
                "only an in-progress migration can be verified",
            )),
        }
    }

    /// Commits the new placement on the target root.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] unless the migration is verified.
    pub fn commit(&mut self) -> Result<(), DomainError> {
        match self.state {
            RootMigrationState::Verified => {
                self.state = RootMigrationState::Committed;
                Ok(())
            }
            _ => Err(DomainError::conflict(
                "a migration must be verified before it can be committed",
            )),
        }
    }

    /// Marks the migration as failed, keeping the original placement.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the migration already finished
    /// and [`DomainError::Validation`] when the reason is blank.
    pub fn fail(&mut self, reason: impl Into<String>) -> Result<(), DomainError> {
        let reason = reason.into();
        if reason.trim().is_empty() {
            return Err(DomainError::validation("reason", "blank"));
        }
        match self.state {
            RootMigrationState::InProgress { .. } | RootMigrationState::Verified => {
                self.state = RootMigrationState::Failed { reason };
                Ok(())
            }
            _ => Err(DomainError::conflict(
                "only an unfinished migration can fail",
            )),
        }
    }
}
