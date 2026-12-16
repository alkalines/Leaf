//! `RoleService`: role management, assignment, and actor resolution.

use std::collections::BTreeSet;
use std::sync::Arc;

use domain_access::{Actor, AdminPermission, ROOT_ADMIN_NAME, Role, RoleId, RoleRepository};
use domain_nodes::Node;
use domain_users::{User, UserRepository};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, UserId};

/// What a caller changes about a role. `None` leaves the field untouched.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoleChanges {
    /// A new name.
    pub name: Option<String>,
    /// The replacement permission set.
    pub permissions: Option<BTreeSet<AdminPermission>>,
    /// The replacement node restriction; an empty set lifts it.
    pub node_ids: Option<BTreeSet<NodeId>>,
}

/// Role management and actor resolution.
pub struct RoleService {
    roles: Arc<dyn RoleRepository>,
    users: Arc<dyn UserRepository>,
}

impl RoleService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(roles: Arc<dyn RoleRepository>, users: Arc<dyn UserRepository>) -> Self {
        Self { roles, users }
    }

    /// Ensure the built-in Root Admin role exists, creating it when absent.
    ///
    /// This is the seed the panel runs at startup or migration; it is
    /// idempotent, so calling it again returns the existing row.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn ensure_root_admin(&self) -> Result<Role, DomainError> {
        if let Some(role) = self.roles.find_by_name(ROOT_ADMIN_NAME).await? {
            return Ok(role);
        }

        let role = Role::root_admin(RoleId::new());
        match self.roles.create(&role).await {
            Ok(()) => Ok(role),
            Err(DomainError::Conflict(_)) => self
                .roles
                .find_by_name(ROOT_ADMIN_NAME)
                .await?
                .ok_or_else(|| DomainError::conflict("the root admin role could not be seeded")),
            Err(error) => Err(error),
        }
    }

    /// Resolve the actor for a user from their current role assignments.
    ///
    /// The legacy `is_admin` flag designates the first account as Root Admin,
    /// and holding the Root Admin role does the same. Otherwise the actor gets
    /// the union of their roles' permissions and, when every role is node
    /// restricted, the union of those node sets.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn resolve_actor(&self, user: &User) -> Result<Actor, DomainError> {
        self.actor_for(user.id(), user.is_admin()).await
    }

    /// Resolve the actor for a user id, given the legacy administrator flag.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn actor_for(
        &self,
        user_id: UserId,
        legacy_root_admin: bool,
    ) -> Result<Actor, DomainError> {
        let roles = self.roles.roles_for_user(user_id).await?;

        Ok(Actor::from_roles(user_id, &roles, legacy_root_admin))
    }

    /// Every role, for an actor holding `list role`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] without the permission.
    pub async fn list(&self, actor: &Actor) -> Result<Vec<Role>, DomainError> {
        require(actor, AdminPermission::ListRole)?;
        self.roles.list().await
    }

    /// One role, for an actor holding `view role`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] without the permission and
    /// [`DomainError::NotFound`] for an unknown role.
    pub async fn get(&self, actor: &Actor, id: RoleId) -> Result<Role, DomainError> {
        require(actor, AdminPermission::ViewRole)?;
        self.load(id).await
    }

    /// Create a role, for an actor holding `create role`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] without the permission,
    /// [`DomainError::Validation`] for a blank or reserved name, and
    /// [`DomainError::Conflict`] when the name is taken.
    pub async fn create(
        &self,
        actor: &Actor,
        name: &str,
        permissions: BTreeSet<AdminPermission>,
        node_ids: BTreeSet<NodeId>,
    ) -> Result<Role, DomainError> {
        require(actor, AdminPermission::CreateRole)?;

        let role = Role::new(RoleId::new(), name, permissions, node_ids)?;
        self.roles.create(&role).await?;

        Ok(role)
    }

    /// Change a role, for an actor holding `update role`.
    ///
    /// The Root Admin role cannot be updated.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] without the permission,
    /// [`DomainError::NotFound`] for an unknown role,
    /// [`DomainError::Validation`] for a blank, reserved, or protected update,
    /// and [`DomainError::Conflict`] when the new name is taken.
    pub async fn update(
        &self,
        actor: &Actor,
        id: RoleId,
        changes: RoleChanges,
    ) -> Result<Role, DomainError> {
        require(actor, AdminPermission::UpdateRole)?;

        let mut role = self.load(id).await?;

        if role.is_root_admin() {
            return Err(DomainError::validation(
                "name",
                "the root admin role cannot be updated",
            ));
        }

        if let Some(name) = changes.name {
            role.rename(name)?;
        }
        if let Some(permissions) = changes.permissions {
            role.set_permissions(permissions);
        }
        if let Some(node_ids) = changes.node_ids {
            role.set_node_restrictions(node_ids);
        }

        self.roles.update(&role).await?;
        Ok(role)
    }

    /// Delete a role, for an actor holding `delete role`.
    ///
    /// The Root Admin role is protected and a role still assigned to any user
    /// cannot be deleted.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] without the permission or for the
    /// Root Admin role, [`DomainError::NotFound`] for an unknown role, and
    /// [`DomainError::Conflict`] while users still hold it.
    pub async fn delete(&self, actor: &Actor, id: RoleId) -> Result<(), DomainError> {
        require(actor, AdminPermission::DeleteRole)?;

        let role = self.load(id).await?;

        if role.is_root_admin() {
            return Err(DomainError::Forbidden);
        }

        if !self.roles.users_with_role(id).await?.is_empty() {
            return Err(DomainError::conflict("role is assigned to users"));
        }

        self.roles.delete(id).await
    }

    /// The roles a user holds, for an actor holding `view user`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] without the permission and
    /// [`DomainError::NotFound`] for an unknown user.
    pub async fn roles_for_user(
        &self,
        actor: &Actor,
        target: UserId,
    ) -> Result<Vec<Role>, DomainError> {
        require(actor, AdminPermission::ViewUser)?;
        self.load_user(target).await?;
        self.roles.roles_for_user(target).await
    }

    /// Add roles to a user, for an actor holding `update user`.
    ///
    /// The Root Admin role cannot be assigned through the application API, a
    /// Root Admin cannot hold other roles, and a non-root administrator cannot
    /// modify a Root Admin.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a refused assignment,
    /// [`DomainError::NotFound`] for an unknown user or role, and
    /// [`DomainError::Conflict`] when a Root Admin would receive another role.
    pub async fn assign_roles(
        &self,
        actor: &Actor,
        target: UserId,
        role_ids: &[RoleId],
    ) -> Result<Vec<Role>, DomainError> {
        require(actor, AdminPermission::UpdateUser)?;

        let user = self.load_user(target).await?;
        let current = self.roles.roles_for_user(target).await?;
        let target_is_root = is_root_admin_user(&user, &current);

        if target_is_root && !actor.is_root_admin() {
            return Err(DomainError::Forbidden);
        }
        if target_is_root {
            return Err(DomainError::conflict(
                "a root admin cannot hold other roles",
            ));
        }

        let mut requested = Vec::with_capacity(role_ids.len());
        for role_id in role_ids {
            let role = self.load(*role_id).await?;
            if role.is_root_admin() {
                return Err(DomainError::Forbidden);
            }
            requested.push(role.id());
        }

        let mut merged: BTreeSet<RoleId> = current.iter().map(Role::id).collect();
        merged.extend(requested);

        let assignment: Vec<RoleId> = merged.into_iter().collect();
        self.roles.assign_roles(target, &assignment).await?;

        self.roles.roles_for_user(target).await
    }

    /// Replace the roles a user holds, for an actor holding `update user`.
    ///
    /// Assigning the Root Admin role is refused, a non-root administrator
    /// cannot modify a Root Admin, and the last Root Admin cannot be demoted.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] without the permission, when a
    /// requested role is the Root Admin role, or when a non-root administrator
    /// targets a Root Admin; [`DomainError::NotFound`] for an unknown user or
    /// role; and [`DomainError::Conflict`] when the last Root Admin would be
    /// demoted or a Root Admin would hold another role.
    pub async fn replace_roles(
        &self,
        actor: &Actor,
        target: UserId,
        role_ids: &[RoleId],
    ) -> Result<Vec<Role>, DomainError> {
        require(actor, AdminPermission::UpdateUser)?;

        let user = self.load_user(target).await?;
        let current = self.roles.roles_for_user(target).await?;
        let target_is_root = is_root_admin_user(&user, &current);

        if target_is_root && !actor.is_root_admin() {
            return Err(DomainError::Forbidden);
        }

        let mut requested = Vec::with_capacity(role_ids.len());
        for role_id in role_ids {
            let role = self.load(*role_id).await?;
            if role.is_root_admin() {
                return Err(DomainError::Forbidden);
            }
            requested.push(role.id());
        }

        if target_is_root {
            if user.is_admin() {
                if requested.is_empty() {
                    return Ok(current);
                }
                return Err(DomainError::conflict(
                    "a root admin cannot hold other roles",
                ));
            }
            if self.is_last_root_admin(target).await? {
                return Err(DomainError::conflict(
                    "the last root admin cannot be demoted",
                ));
            }
        }

        self.roles.assign_roles(target, &requested).await?;
        self.roles.roles_for_user(target).await
    }

    /// Remove roles from a user, for an actor holding `update user`.
    ///
    /// A non-root administrator cannot modify a Root Admin, and the last Root
    /// Admin cannot be demoted.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] without the permission or for a
    /// non-root administrator targeting a Root Admin,
    /// [`DomainError::NotFound`] for an unknown user, and
    /// [`DomainError::Conflict`] when the removal would leave no Root Admin.
    pub async fn remove_roles(
        &self,
        actor: &Actor,
        target: UserId,
        role_ids: &[RoleId],
    ) -> Result<Vec<Role>, DomainError> {
        require(actor, AdminPermission::UpdateUser)?;

        let user = self.load_user(target).await?;
        let current = self.roles.roles_for_user(target).await?;
        let target_is_root = is_root_admin_user(&user, &current);

        if target_is_root && !actor.is_root_admin() {
            return Err(DomainError::Forbidden);
        }

        let removing: BTreeSet<RoleId> = role_ids.iter().copied().collect();
        let remaining: Vec<RoleId> = current
            .iter()
            .map(Role::id)
            .filter(|role_id| !removing.contains(role_id))
            .collect();

        let keeps_root_role = current
            .iter()
            .filter(|role| !removing.contains(&role.id()))
            .any(Role::is_root_admin);

        if target_is_root
            && !keeps_root_role
            && !user.is_admin()
            && self.is_last_root_admin(target).await?
        {
            return Err(DomainError::conflict(
                "the last root admin cannot be demoted",
            ));
        }

        self.roles.assign_roles(target, &remaining).await?;
        self.roles.roles_for_user(target).await
    }

    /// Check that a user may be deleted by this actor.
    ///
    /// A non-root administrator cannot delete a Root Admin, and the last Root
    /// Admin cannot be deleted.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] without `delete user` or when a
    /// non-root administrator targets a Root Admin, [`DomainError::NotFound`]
    /// for an unknown user, and [`DomainError::Conflict`] for the last Root
    /// Admin.
    pub async fn guard_user_deletion(
        &self,
        actor: &Actor,
        target: UserId,
    ) -> Result<(), DomainError> {
        require(actor, AdminPermission::DeleteUser)?;

        let user = self.load_user(target).await?;
        let roles = self.roles.roles_for_user(target).await?;

        if is_root_admin_user(&user, &roles) {
            if !actor.is_root_admin() {
                return Err(DomainError::Forbidden);
            }
            if self.is_last_root_admin(target).await? {
                return Err(DomainError::conflict(
                    "the last root admin cannot be deleted",
                ));
            }
        }

        Ok(())
    }

    /// Drop a deleted node from every role's node restriction.
    ///
    /// The role stays restricted when its node set becomes empty, so deleting
    /// the node never widens the role's access.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn forget_node(&self, node: NodeId) -> Result<(), DomainError> {
        for mut role in self.roles.list().await? {
            if role.node_ids().contains(&node) {
                role.remove_node(node);
                self.roles.update(&role).await?;
            }
        }

        Ok(())
    }

    /// The nodes an actor may see and act on.
    #[must_use]
    pub fn visible_nodes(actor: &Actor, nodes: &[Node]) -> Vec<Node> {
        nodes
            .iter()
            .filter(|node| actor.may_access_node(node.id()))
            .cloned()
            .collect()
    }

    /// Require that an actor may act on a node, reporting an out-of-scope node
    /// as absent.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the node is outside the actor's
    /// node restriction.
    pub fn require_node(actor: &Actor, node: NodeId) -> Result<(), DomainError> {
        if actor.may_access_node(node) {
            Ok(())
        } else {
            Err(DomainError::not_found("node"))
        }
    }

    async fn load(&self, id: RoleId) -> Result<Role, DomainError> {
        self.roles
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("role"))
    }

    async fn load_user(&self, id: UserId) -> Result<User, DomainError> {
        self.users
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("user"))
    }

    async fn is_last_root_admin(&self, target: UserId) -> Result<bool, DomainError> {
        for user in self.users.list().await? {
            if user.id() == target {
                continue;
            }
            let roles = self.roles.roles_for_user(user.id()).await?;
            if is_root_admin_user(&user, &roles) {
                return Ok(false);
            }
        }

        Ok(true)
    }
}

fn is_root_admin_user(user: &User, roles: &[Role]) -> bool {
    user.is_admin() || roles.iter().any(Role::is_root_admin)
}

fn require(actor: &Actor, permission: AdminPermission) -> Result<(), DomainError> {
    if actor.can(permission) {
        Ok(())
    } else {
        Err(DomainError::Forbidden)
    }
}
