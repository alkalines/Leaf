//! `AccessService`: role CRUD, user assignments, effective permissions and
//! node-restricted visibility.
//!
//! The built-in Root Admin role is seeded by [`AccessService::ensure_root_admin`]
//! at startup and on first registration; it cannot be renamed, deleted, have
//! its grants changed, or be assigned through the application API, and its
//! last holder cannot be demoted.

use std::collections::BTreeSet;
use std::sync::Arc;

use domain_access::{Permission, PermissionSet, ROOT_ADMIN_ROLE_NAME, Role, RoleRepository};
use domain_audit::{
    AuditContext, AuditEvent, AuditOutcome, AuditSink, AuditSubject, FieldChange, SubjectType,
};
use domain_users::UserRepository;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, RoleId, UserId};
use serde_json::{Value, json};

/// What a caller supplies to create a role.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewRole {
    /// The role name, unique across the installation.
    pub name: String,
    /// The built-in permissions the role grants.
    pub permissions: BTreeSet<Permission>,
    /// Extension-registered permissions the role grants.
    pub extension_permissions: BTreeSet<String>,
    /// The nodes the role is restricted to, or `None` when unrestricted.
    pub node_ids: Option<BTreeSet<NodeId>>,
}

/// What a caller changes about a role.
///
/// `node_ids` is a double option: `None` leaves the restriction unchanged,
/// `Some(None)` lifts it, and `Some(Some(set))` replaces it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoleChanges {
    /// A new name, when the role is renamed.
    pub name: Option<String>,
    /// New granted built-in permissions.
    pub permissions: Option<BTreeSet<Permission>>,
    /// New granted extension-registered permissions.
    pub extension_permissions: Option<BTreeSet<String>>,
    /// The replacement node restriction.
    pub node_ids: Option<Option<BTreeSet<NodeId>>>,
}

/// Roles and assignments: the access-control use cases.
pub struct AccessService {
    roles: Arc<dyn RoleRepository>,
    users: Arc<dyn UserRepository>,
    audit: Arc<dyn AuditSink>,
}

impl AccessService {
    /// Assemble the service over its ports.
    #[must_use]
    pub fn new(
        roles: Arc<dyn RoleRepository>,
        users: Arc<dyn UserRepository>,
        audit: Arc<dyn AuditSink>,
    ) -> Self {
        Self {
            roles,
            users,
            audit,
        }
    }

    /// Create a role. The Root Admin grant is refused: only the built-in
    /// role may hold it, and it is seeded, never created through the API.
    ///
    /// # Errors
    ///
    /// Returns `422` for a blank name, `403` when the role would grant Root
    /// Admin, and `409` when the name is already taken.
    pub async fn create_role(
        &self,
        actor: impl Into<AuditContext>,
        new_role: NewRole,
    ) -> Result<Role, DomainError> {
        let context: AuditContext = actor.into();
        context.user_id().ok_or(DomainError::Forbidden)?;
        refuse_root_grant(&new_role.permissions)?;
        let role = Role::new(
            RoleId::new(),
            new_role.name,
            new_role.permissions,
            new_role.node_ids,
        )?
        .with_extension_permissions(new_role.extension_permissions);
        self.roles.create(&role).await?;
        let draft = context
            .draft(AuditEvent::AdminRoleCreated, jiff::Timestamp::now())
            .with_outcome(AuditOutcome::Success)
            .with_subject(role_subject(&role)?)
            .with_properties(json!({
                "name": role.name(),
                "permissions": permission_names(&role),
                "node_ids": node_id_names(&role),
            }));
        self.audit.append(&draft).await?;
        Ok(role)
    }

    /// Read one role by identifier.
    ///
    /// # Errors
    ///
    /// Returns `404` when no such role exists.
    pub async fn get_role(&self, id: RoleId) -> Result<Role, DomainError> {
        self.roles
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("role"))
    }

    /// Every role, in storage order.
    ///
    /// # Errors
    ///
    /// Returns the storage error, if any.
    pub async fn list_roles(&self) -> Result<Vec<Role>, DomainError> {
        self.roles.list().await
    }

    /// Change a role's name, permissions or node restriction.
    ///
    /// # Errors
    ///
    /// Returns `404` when no such role exists, `403` when renaming the
    /// built-in Root Admin role, changing its grants or restriction, or
    /// granting Root Admin, and `422`/`409` for a blank or taken name.
    pub async fn update_role(
        &self,
        actor: impl Into<AuditContext>,
        id: RoleId,
        changes: RoleChanges,
    ) -> Result<Role, DomainError> {
        let context: AuditContext = actor.into();
        context.user_id().ok_or(DomainError::Forbidden)?;
        let previous = self.get_role(id).await?;
        let mut role = previous.clone();

        if role.is_root_admin()
            && (changes.permissions.is_some()
                || changes.extension_permissions.is_some()
                || changes.node_ids.is_some())
        {
            return Err(DomainError::Forbidden);
        }
        if let Some(permissions) = &changes.permissions {
            refuse_root_grant(permissions)?;
        }
        if let Some(name) = changes.name {
            role.rename(name)?;
        }
        if let Some(permissions) = changes.permissions {
            role.set_permissions(permissions);
        }
        if let Some(permissions) = changes.extension_permissions {
            role.set_extension_permissions(permissions);
        }
        if let Some(node_ids) = changes.node_ids {
            role.set_node_ids(node_ids);
        }
        let changes: Vec<FieldChange> = [
            FieldChange::diff(
                "name",
                Some(json!(previous.name())),
                Some(json!(role.name())),
            ),
            FieldChange::diff(
                "permissions",
                Some(permissions_value(&previous)),
                Some(permissions_value(&role)),
            ),
            FieldChange::diff("node_ids", node_ids_value(&previous), node_ids_value(&role)),
        ]
        .into_iter()
        .flatten()
        .collect();
        if changes.is_empty() {
            return Ok(role);
        }
        self.roles.update(&role).await?;
        let draft = context
            .draft(AuditEvent::AdminRoleUpdated, jiff::Timestamp::now())
            .with_outcome(AuditOutcome::Success)
            .with_subject(role_subject(&role)?)
            .with_changes(changes)
            .with_properties(json!({
                "name": role.name(),
                "permissions": permission_names(&role),
                "node_ids": node_id_names(&role),
            }));
        self.audit.append(&draft).await?;
        Ok(role)
    }

    /// Delete a role.
    ///
    /// # Errors
    ///
    /// Returns `404` when no such role exists, `403` for the built-in Root
    /// Admin role, and `409` while the role is still assigned to a user.
    pub async fn delete_role(
        &self,
        actor: impl Into<AuditContext>,
        id: RoleId,
    ) -> Result<(), DomainError> {
        let context: AuditContext = actor.into();
        context.user_id().ok_or(DomainError::Forbidden)?;
        let role = self.get_role(id).await?;

        if role.is_root_admin() {
            return Err(DomainError::Forbidden);
        }
        if self.roles.assignment_count(id).await? > 0 {
            return Err(DomainError::conflict("role is still assigned to a user"));
        }
        self.roles.delete(id).await?;
        let draft = context
            .draft(AuditEvent::AdminRoleDeleted, jiff::Timestamp::now())
            .with_outcome(AuditOutcome::Success)
            .with_subject(role_subject(&role)?)
            .with_properties(json!({
                "name": role.name(),
                "permissions": permission_names(&role),
                "node_ids": node_id_names(&role),
            }));
        self.audit.append(&draft).await?;
        Ok(())
    }

    /// Every role assigned to a user.
    ///
    /// # Errors
    ///
    /// Returns the storage error, if any.
    pub async fn roles_of(&self, user_id: UserId) -> Result<Vec<Role>, DomainError> {
        self.roles.roles_of(user_id).await
    }

    /// Every user holding a role.
    ///
    /// # Errors
    ///
    /// Returns the storage error, if any.
    pub async fn users_with_role(&self, role_id: RoleId) -> Result<Vec<UserId>, DomainError> {
        self.roles.users_with_role(role_id).await
    }

    /// How many users hold a role.
    ///
    /// # Errors
    ///
    /// Returns the storage error, if any.
    pub async fn assignment_count(&self, role_id: RoleId) -> Result<u64, DomainError> {
        self.roles.assignment_count(role_id).await
    }

    /// Assign a role to a user, effective immediately.
    ///
    /// # Errors
    ///
    /// Returns `404` when the user or role does not exist and `403` when the
    /// role is the Root Admin role, which the API must never assign.
    pub async fn assign_role(
        &self,
        actor: impl Into<AuditContext>,
        user_id: UserId,
        role_id: RoleId,
    ) -> Result<(), DomainError> {
        let context: AuditContext = actor.into();
        context.user_id().ok_or(DomainError::Forbidden)?;
        self.require_user(user_id).await?;
        let role = self.get_role(role_id).await?;

        if is_root_role(&role) {
            return Err(DomainError::Forbidden);
        }
        self.roles.assign(user_id, role_id).await?;
        let draft = context
            .draft(AuditEvent::AdminRoleAssigned, jiff::Timestamp::now())
            .with_outcome(AuditOutcome::Success)
            .with_subject(role_subject(&role)?)
            .with_subject(AuditSubject::user(user_id, None))
            .with_properties(json!({
                "role": role.name(),
                "role_id": role.id().to_string(),
            }));
        self.audit.append(&draft).await?;
        Ok(())
    }

    /// Remove a role from a user.
    ///
    /// # Errors
    ///
    /// Returns `404` when the user or role does not exist and `403` when the
    /// removal would leave the installation without a Root Admin.
    pub async fn unassign_role(
        &self,
        actor: impl Into<AuditContext>,
        user_id: UserId,
        role_id: RoleId,
    ) -> Result<(), DomainError> {
        let context: AuditContext = actor.into();
        context.user_id().ok_or(DomainError::Forbidden)?;
        self.require_user(user_id).await?;
        let role = self.get_role(role_id).await?;

        if is_root_role(&role)
            && self.roles.assignment_count(role_id).await? <= 1
            && self
                .roles
                .roles_of(user_id)
                .await?
                .iter()
                .any(|held| held.id() == role_id)
        {
            return Err(DomainError::Forbidden);
        }
        self.roles.unassign(user_id, role_id).await?;
        let draft = context
            .draft(AuditEvent::AdminRoleUnassigned, jiff::Timestamp::now())
            .with_outcome(AuditOutcome::Success)
            .with_subject(role_subject(&role)?)
            .with_subject(AuditSubject::user(user_id, None))
            .with_properties(json!({
                "role": role.name(),
                "role_id": role.id().to_string(),
            }));
        self.audit.append(&draft).await?;
        Ok(())
    }

    /// Seed the built-in Root Admin role if absent, returning it either way.
    ///
    /// Called at startup and on first registration, so it is idempotent: a
    /// second call returns the stored role and creates nothing.
    ///
    /// # Errors
    ///
    /// Returns the storage error, if any.
    pub async fn ensure_root_admin(&self, role_id: RoleId) -> Result<Role, DomainError> {
        if let Some(existing) = self.roles.find_by_name(ROOT_ADMIN_ROLE_NAME).await? {
            return Ok(existing);
        }

        let role = Role::root_admin(role_id);
        match self.roles.create(&role).await {
            Ok(()) => Ok(role),
            // A concurrent seed won the name; the stored role is the answer.
            Err(_) => match self.roles.find_by_name(ROOT_ADMIN_ROLE_NAME).await? {
                Some(existing) => Ok(existing),
                None => Err(DomainError::conflict(
                    "the Root Admin role could not be created",
                )),
            },
        }
    }

    /// Assign the Root Admin role to a user. This is the first-registration
    /// and bootstrap path, deliberately not the API assignment path.
    ///
    /// # Errors
    ///
    /// Returns `404` when the user or role does not exist and `422` when the
    /// role is not the Root Admin role.
    pub async fn assign_root_admin(
        &self,
        actor: impl Into<AuditContext>,
        user_id: UserId,
        role_id: RoleId,
    ) -> Result<(), DomainError> {
        let context: AuditContext = actor.into();
        context.user_id().ok_or(DomainError::Forbidden)?;
        self.require_user(user_id).await?;
        let role = self.get_role(role_id).await?;

        if !role.is_root_admin() {
            return Err(DomainError::validation("role", "not the Root Admin role"));
        }
        self.roles.assign(user_id, role_id).await?;
        let draft = context
            .draft(AuditEvent::AdminRoleAssigned, jiff::Timestamp::now())
            .with_outcome(AuditOutcome::Success)
            .with_subject(role_subject(&role)?)
            .with_subject(AuditSubject::user(user_id, None))
            .with_properties(json!({
                "role": role.name(),
                "role_id": role.id().to_string(),
                "bootstrap": true,
            }));
        self.audit.append(&draft).await?;
        Ok(())
    }

    /// How many users currently hold the Root Admin role.
    ///
    /// # Errors
    ///
    /// Returns the storage error, if any.
    pub async fn root_admin_count(&self) -> Result<u64, DomainError> {
        match self.roles.find_by_name(ROOT_ADMIN_ROLE_NAME).await? {
            Some(role) => self.roles.assignment_count(role.id()).await,
            None => Ok(0),
        }
    }

    /// The effective permissions of a user: the union of their roles, with
    /// Root Admin passing every check.
    ///
    /// # Errors
    ///
    /// Returns the storage error, if any.
    pub async fn permissions_of(&self, user_id: UserId) -> Result<PermissionSet, DomainError> {
        Ok(PermissionSet::from_roles(&self.roles_of(user_id).await?))
    }

    /// Whether a user holds `permission`, directly or by Root Admin.
    ///
    /// # Errors
    ///
    /// Returns the storage error, if any.
    pub async fn has(&self, user_id: UserId, permission: Permission) -> Result<bool, DomainError> {
        Ok(self.permissions_of(user_id).await?.allows(permission))
    }

    /// Whether a user is a Root Admin.
    ///
    /// # Errors
    ///
    /// Returns the storage error, if any.
    pub async fn is_root_admin(&self, user_id: UserId) -> Result<bool, DomainError> {
        Ok(self.permissions_of(user_id).await?.is_root_admin())
    }

    /// The nodes a user may see and act on, drawn from `all_nodes` in its
    /// order: every node when any held role is unrestricted, otherwise only
    /// the union of the restricted roles' nodes.
    ///
    /// # Errors
    ///
    /// Returns the storage error, if any.
    pub async fn visible_nodes(
        &self,
        user_id: UserId,
        all_nodes: &[NodeId],
    ) -> Result<Vec<NodeId>, DomainError> {
        match self.allowed_node_ids(user_id).await? {
            None => Ok(all_nodes.to_vec()),
            Some(allowed) => Ok(all_nodes
                .iter()
                .copied()
                .filter(|node| allowed.contains(node))
                .collect()),
        }
    }

    /// The node restriction a user lives under: `None` when any held role is
    /// unrestricted, otherwise the union of the restricted roles' nodes.
    ///
    /// # Errors
    ///
    /// Returns the storage error, if any.
    pub async fn allowed_node_ids(
        &self,
        user_id: UserId,
    ) -> Result<Option<BTreeSet<NodeId>>, DomainError> {
        let roles = self.roles_of(user_id).await?;
        if roles.is_empty() {
            // A user holding no roles is not restricted to any node set.
            return Ok(None);
        }
        let mut allowed: BTreeSet<NodeId> = BTreeSet::new();

        for role in roles {
            match role.node_ids() {
                None => return Ok(None),
                Some(nodes) => allowed.extend(nodes.iter().copied()),
            }
        }
        Ok(Some(allowed))
    }

    /// Load a user or refuse with `404`.
    ///
    /// # Errors
    ///
    /// Returns `404` when no such user exists.
    async fn require_user(&self, user_id: UserId) -> Result<(), DomainError> {
        self.users
            .find_by_id(user_id)
            .await?
            .map(|_| ())
            .ok_or_else(|| DomainError::not_found("user"))
    }
}

fn role_subject(role: &Role) -> Result<AuditSubject, DomainError> {
    AuditSubject::new(
        SubjectType::Role,
        role.id().to_string(),
        Some(role.name().to_owned()),
    )
}

fn permission_names(role: &Role) -> Vec<&'static str> {
    role.permissions()
        .iter()
        .map(|permission| permission.as_str())
        .collect()
}

fn node_id_names(role: &Role) -> Option<Vec<String>> {
    role.node_ids()
        .map(|nodes| nodes.iter().map(ToString::to_string).collect())
}

fn permissions_value(role: &Role) -> Value {
    Value::Array(
        permission_names(role)
            .into_iter()
            .map(|name| Value::String(name.to_owned()))
            .collect(),
    )
}

fn node_ids_value(role: &Role) -> Option<Value> {
    node_id_names(role).map(|nodes| Value::Array(nodes.into_iter().map(Value::String).collect()))
}

/// Whether a role is the Root Admin role, by identity or by holding the
/// special grant in storage.
fn is_root_role(role: &Role) -> bool {
    role.is_root_admin() || role.grants(Permission::RootAdmin)
}

/// Refuse a grant set that would hand out Root Admin outside the built-in role.
///
/// # Errors
///
/// Returns `403` when the set contains the Root Admin permission.
fn refuse_root_grant(permissions: &BTreeSet<Permission>) -> Result<(), DomainError> {
    if permissions.contains(&Permission::RootAdmin) {
        Err(DomainError::Forbidden)
    } else {
        Ok(())
    }
}
