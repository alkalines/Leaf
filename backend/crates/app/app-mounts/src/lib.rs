//! `MountService`: mount CRUD, associations, node scoping, and server resolution.

use std::collections::BTreeSet;
use std::sync::Arc;

use domain_mounts::{AppliedMount, Mount, MountId, MountRepository, MountTarget};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{EggId, NodeId, ServerId};

/// What a caller supplies to create a mount.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewMount {
    /// The unique display name.
    pub name: String,
    /// The optional description.
    pub description: Option<String>,
    /// The source path on the node.
    pub source: String,
    /// The target path inside the server.
    pub target: String,
    /// Whether the server mounts it read-only.
    pub read_only: bool,
    /// Whether a server user may attach it.
    pub user_mountable: bool,
}

/// What a caller supplies to replace a mount's editable fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MountChanges {
    /// The unique display name.
    pub name: String,
    /// The optional description.
    pub description: Option<String>,
    /// The source path on the node.
    pub source: String,
    /// The target path inside the server.
    pub target: String,
    /// Whether the server mounts it read-only.
    pub read_only: bool,
    /// Whether a server user may attach it.
    pub user_mountable: bool,
}

/// Mount use cases: administration, associations, scoping, and resolution.
pub struct MountService {
    mounts: Arc<dyn MountRepository>,
}

impl MountService {
    /// Build the service over its repository.
    #[must_use]
    pub fn new(mounts: Arc<dyn MountRepository>) -> Self {
        Self { mounts }
    }

    /// Every mount visible to an actor restricted to `allowed_nodes`.
    ///
    /// `None` means the actor is unrestricted. A restricted actor sees mounts
    /// associated with their nodes and mounts with no node restriction.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list(
        &self,
        allowed_nodes: Option<&BTreeSet<NodeId>>,
    ) -> Result<Vec<Mount>, DomainError> {
        let mounts = self.mounts.list().await?;
        Ok(mounts
            .into_iter()
            .filter(|mount| mount.is_visible_to(allowed_nodes))
            .collect())
    }

    /// Load one mount, treating an invisible mount as absent.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the mount does not exist or is
    /// outside the actor's node scope.
    pub async fn find(
        &self,
        id: MountId,
        allowed_nodes: Option<&BTreeSet<NodeId>>,
    ) -> Result<Mount, DomainError> {
        self.require_visible(id, allowed_nodes).await
    }

    /// Create a mount.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an invalid name or path and
    /// [`DomainError::Conflict`] for a duplicate name.
    pub async fn create(
        &self,
        request: NewMount,
        _allowed_nodes: Option<&BTreeSet<NodeId>>,
    ) -> Result<Mount, DomainError> {
        let mount = Mount::new(
            MountId::new(),
            request.name,
            request.description,
            &request.source,
            &request.target,
            request.read_only,
            request.user_mountable,
        )?;
        self.mounts.create(&mount).await?;
        Ok(mount)
    }

    /// Replace a visible mount's editable fields.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the mount is absent or invisible,
    /// [`DomainError::Validation`] for an invalid name or path, and
    /// [`DomainError::Conflict`] for a duplicate name.
    pub async fn update(
        &self,
        id: MountId,
        changes: MountChanges,
        allowed_nodes: Option<&BTreeSet<NodeId>>,
    ) -> Result<Mount, DomainError> {
        let mut mount = self.require_visible(id, allowed_nodes).await?;
        mount.update(
            changes.name,
            changes.description,
            &changes.source,
            &changes.target,
            changes.read_only,
            changes.user_mountable,
        )?;
        self.mounts.update(&mount).await?;
        Ok(mount)
    }

    /// Delete a visible mount and its associations.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the mount is absent or invisible.
    pub async fn delete(
        &self,
        id: MountId,
        allowed_nodes: Option<&BTreeSet<NodeId>>,
    ) -> Result<(), DomainError> {
        self.require_visible(id, allowed_nodes).await?;
        self.mounts.delete(id).await
    }

    /// Restrict a visible mount to a node the actor may choose.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the mount is invisible and
    /// [`DomainError::Forbidden`] when the node is outside the actor's scope.
    pub async fn add_node(
        &self,
        id: MountId,
        node: NodeId,
        allowed_nodes: Option<&BTreeSet<NodeId>>,
    ) -> Result<Mount, DomainError> {
        let mut mount = self.require_visible(id, allowed_nodes).await?;
        ensure_node_allowed(node, allowed_nodes)?;
        mount.add_node(node);
        self.mounts.update(&mount).await?;
        Ok(mount)
    }

    /// Remove a node restriction from a visible mount.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the mount is invisible.
    pub async fn remove_node(
        &self,
        id: MountId,
        node: NodeId,
        allowed_nodes: Option<&BTreeSet<NodeId>>,
    ) -> Result<Mount, DomainError> {
        let mut mount = self.require_visible(id, allowed_nodes).await?;
        mount.remove_node(node);
        self.mounts.update(&mount).await?;
        Ok(mount)
    }

    /// Restrict a visible mount to an egg.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the mount is invisible.
    pub async fn add_egg(
        &self,
        id: MountId,
        egg: EggId,
        allowed_nodes: Option<&BTreeSet<NodeId>>,
    ) -> Result<Mount, DomainError> {
        let mut mount = self.require_visible(id, allowed_nodes).await?;
        mount.add_egg(egg);
        self.mounts.update(&mount).await?;
        Ok(mount)
    }

    /// Remove an egg restriction from a visible mount.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the mount is invisible.
    pub async fn remove_egg(
        &self,
        id: MountId,
        egg: EggId,
        allowed_nodes: Option<&BTreeSet<NodeId>>,
    ) -> Result<Mount, DomainError> {
        let mut mount = self.require_visible(id, allowed_nodes).await?;
        mount.remove_egg(egg);
        self.mounts.update(&mount).await?;
        Ok(mount)
    }

    /// Attach a visible mount to a server directly.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the mount is invisible.
    pub async fn add_server(
        &self,
        id: MountId,
        server: ServerId,
        allowed_nodes: Option<&BTreeSet<NodeId>>,
    ) -> Result<Mount, DomainError> {
        let mut mount = self.require_visible(id, allowed_nodes).await?;
        mount.add_server(server);
        self.mounts.update(&mount).await?;
        Ok(mount)
    }

    /// Detach a visible mount from a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the mount is invisible.
    pub async fn remove_server(
        &self,
        id: MountId,
        server: ServerId,
        allowed_nodes: Option<&BTreeSet<NodeId>>,
    ) -> Result<Mount, DomainError> {
        let mut mount = self.require_visible(id, allowed_nodes).await?;
        mount.remove_server(server);
        self.mounts.update(&mount).await?;
        Ok(mount)
    }

    /// The mounts that apply to a server, as its configuration sends them.
    ///
    /// A mount applies when it is attached to the server directly, or when both
    /// its node filter and its egg filter match the server's node and egg.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn applicable_mounts(
        &self,
        target: &MountTarget,
    ) -> Result<Vec<AppliedMount>, DomainError> {
        let mut mounts: Vec<Mount> = self
            .mounts
            .list()
            .await?
            .into_iter()
            .filter(|mount| mount.applies_to(target))
            .collect();
        mounts.sort_by(|left, right| left.name().cmp(right.name()));
        Ok(mounts.iter().map(AppliedMount::from).collect())
    }

    /// The mounts currently attached directly to a server.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn attached_to_server(&self, server: ServerId) -> Result<Vec<Mount>, DomainError> {
        let mut mounts: Vec<Mount> = self
            .mounts
            .list()
            .await?
            .into_iter()
            .filter(|mount| mount.servers().contains(&server))
            .collect();
        mounts.sort_by(|left, right| left.name().cmp(right.name()));
        Ok(mounts)
    }

    /// Attach a user-mountable mount to a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the mount does not exist and
    /// [`DomainError::Forbidden`] when the mount is not user-mountable.
    pub async fn attach_to_server(
        &self,
        mount_id: MountId,
        server: ServerId,
    ) -> Result<Mount, DomainError> {
        let mut mount = self.require_mount(mount_id).await?;
        if !mount.user_mountable() {
            return Err(DomainError::Forbidden);
        }
        mount.add_server(server);
        self.mounts.update(&mount).await?;
        Ok(mount)
    }

    /// Detach a mount from a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the mount does not exist.
    pub async fn detach_from_server(
        &self,
        mount_id: MountId,
        server: ServerId,
    ) -> Result<Mount, DomainError> {
        let mut mount = self.require_mount(mount_id).await?;
        mount.remove_server(server);
        self.mounts.update(&mount).await?;
        Ok(mount)
    }

    async fn require_mount(&self, id: MountId) -> Result<Mount, DomainError> {
        self.mounts
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("mount"))
    }

    async fn require_visible(
        &self,
        id: MountId,
        allowed_nodes: Option<&BTreeSet<NodeId>>,
    ) -> Result<Mount, DomainError> {
        let mount = self.require_mount(id).await?;
        if mount.is_visible_to(allowed_nodes) {
            Ok(mount)
        } else {
            Err(DomainError::not_found("mount"))
        }
    }
}

fn ensure_node_allowed(
    node: NodeId,
    allowed_nodes: Option<&BTreeSet<NodeId>>,
) -> Result<(), DomainError> {
    match allowed_nodes {
        Some(allowed) if !allowed.contains(&node) => Err(DomainError::Forbidden),
        _ => Ok(()),
    }
}
