//! In-memory doubles for the ports this crate owns, behind the `fakes` feature.

use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{RoleId, ServerId, UserId};

use crate::hooks::{AccessEvent, AccessEvents, SftpRevoker};
use crate::repository::{RoleRepository, SubuserRepository};
use crate::role::Role;
use crate::subuser::{Subuser, SubuserId};

/// A [`RoleRepository`] that keeps roles and assignments in memory.
#[derive(Debug, Default)]
pub struct InMemoryRoleRepository {
    roles: Mutex<Vec<Role>>,
    assignments: Mutex<Vec<(UserId, RoleId)>>,
}

impl InMemoryRoleRepository {
    fn lock_roles(&self) -> MutexGuard<'_, Vec<Role>> {
        self.roles.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_assignments(&self) -> MutexGuard<'_, Vec<(UserId, RoleId)>> {
        self.assignments
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl RoleRepository for InMemoryRoleRepository {
    async fn create(&self, role: &Role) -> Result<(), DomainError> {
        let mut roles = self.lock_roles();

        if roles.iter().any(|stored| stored.name() == role.name()) {
            return Err(DomainError::conflict("role name already exists"));
        }

        roles.push(role.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: RoleId) -> Result<Option<Role>, DomainError> {
        Ok(self
            .lock_roles()
            .iter()
            .find(|role| role.id() == id)
            .cloned())
    }

    async fn find_by_name(&self, name: &str) -> Result<Option<Role>, DomainError> {
        Ok(self
            .lock_roles()
            .iter()
            .find(|role| role.name() == name)
            .cloned())
    }

    async fn update(&self, role: &Role) -> Result<(), DomainError> {
        let mut roles = self.lock_roles();

        if roles
            .iter()
            .any(|stored| stored.id() != role.id() && stored.name() == role.name())
        {
            return Err(DomainError::conflict("role name already exists"));
        }

        let stored = roles
            .iter_mut()
            .find(|stored| stored.id() == role.id())
            .ok_or_else(|| DomainError::not_found("role"))?;
        *stored = role.clone();
        Ok(())
    }

    async fn delete(&self, id: RoleId) -> Result<(), DomainError> {
        self.lock_roles().retain(|role| role.id() != id);
        self.lock_assignments()
            .retain(|(_, role_id)| *role_id != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Role>, DomainError> {
        Ok(self.lock_roles().clone())
    }

    async fn assign(&self, user_id: UserId, role_id: RoleId) -> Result<(), DomainError> {
        let mut assignments = self.lock_assignments();

        if !assignments.contains(&(user_id, role_id)) {
            assignments.push((user_id, role_id));
        }

        Ok(())
    }

    async fn unassign(&self, user_id: UserId, role_id: RoleId) -> Result<bool, DomainError> {
        let mut assignments = self.lock_assignments();
        let before = assignments.len();
        assignments.retain(|pair| *pair != (user_id, role_id));

        Ok(assignments.len() != before)
    }

    async fn roles_of(&self, user_id: UserId) -> Result<Vec<Role>, DomainError> {
        let assignments = self.lock_assignments().clone();
        let roles = self.lock_roles();

        Ok(roles
            .iter()
            .filter(|role| {
                assignments.iter().any(|(assigned_user, role_id)| {
                    *assigned_user == user_id && *role_id == role.id()
                })
            })
            .cloned()
            .collect())
    }

    async fn users_with_role(&self, role_id: RoleId) -> Result<Vec<UserId>, DomainError> {
        Ok(self
            .lock_assignments()
            .iter()
            .filter(|(_, assigned_role)| *assigned_role == role_id)
            .map(|(user_id, _)| *user_id)
            .collect())
    }

    async fn assignment_count(&self, role_id: RoleId) -> Result<u64, DomainError> {
        Ok(u64::try_from(
            self.lock_assignments()
                .iter()
                .filter(|(_, assigned_role)| *assigned_role == role_id)
                .count(),
        )
        .unwrap_or(u64::MAX))
    }
}

/// A [`SubuserRepository`] that keeps assignments in memory.
#[derive(Debug, Default)]
pub struct InMemorySubuserRepository {
    subusers: Mutex<Vec<Subuser>>,
}

impl InMemorySubuserRepository {
    /// Seed the store, which a test uses to start from a known set.
    #[must_use]
    pub fn with_subusers(subusers: Vec<Subuser>) -> Self {
        Self {
            subusers: Mutex::new(subusers),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Subuser>> {
        self.subusers.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl SubuserRepository for InMemorySubuserRepository {
    async fn create(&self, subuser: &Subuser) -> Result<(), DomainError> {
        let mut subusers = self.lock();

        if subusers.iter().any(|stored| {
            stored.server_id() == subuser.server_id() && stored.user_id() == subuser.user_id()
        }) {
            return Err(DomainError::conflict(
                "a user with that email address is already assigned as a subuser for this server",
            ));
        }

        subusers.push(subuser.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: SubuserId) -> Result<Option<Subuser>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .find(|subuser| subuser.id() == id)
            .cloned())
    }

    async fn find_by_server_and_user(
        &self,
        server_id: ServerId,
        user_id: UserId,
    ) -> Result<Option<Subuser>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .find(|subuser| subuser.server_id() == server_id && subuser.user_id() == user_id)
            .cloned())
    }

    async fn update(&self, subuser: &Subuser) -> Result<(), DomainError> {
        let mut subusers = self.lock();

        let stored = subusers
            .iter_mut()
            .find(|stored| stored.id() == subuser.id())
            .ok_or_else(|| DomainError::not_found("subuser"))?;

        *stored = subuser.clone();
        Ok(())
    }

    async fn delete(&self, id: SubuserId) -> Result<(), DomainError> {
        self.lock().retain(|subuser| subuser.id() != id);
        Ok(())
    }

    async fn list_by_server(&self, server_id: ServerId) -> Result<Vec<Subuser>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .filter(|subuser| subuser.server_id() == server_id)
            .cloned()
            .collect())
    }

    async fn list_by_user(&self, user_id: UserId) -> Result<Vec<Subuser>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .filter(|subuser| subuser.user_id() == user_id)
            .cloned()
            .collect())
    }
}

/// An [`SftpRevoker`] that records every revocation request.
#[derive(Debug, Default)]
pub struct RecordingSftpRevoker {
    revoked: Mutex<Vec<(ServerId, UserId)>>,
}

impl RecordingSftpRevoker {
    /// Every `(server, user)` pair revoked so far.
    #[must_use]
    pub fn revocations(&self) -> Vec<(ServerId, UserId)> {
        self.revoked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[async_trait]
impl SftpRevoker for RecordingSftpRevoker {
    async fn revoke_sftp(&self, server_id: ServerId, user_id: UserId) -> Result<(), DomainError> {
        self.revoked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((server_id, user_id));
        Ok(())
    }
}

/// An [`AccessEvents`] that keeps recorded events in memory.
#[derive(Debug, Default)]
pub struct InMemoryAccessEvents {
    events: Mutex<Vec<AccessEvent>>,
}

impl InMemoryAccessEvents {
    /// Every recorded event, in order.
    #[must_use]
    pub fn events(&self) -> Vec<AccessEvent> {
        self.events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[async_trait]
impl AccessEvents for InMemoryAccessEvents {
    async fn record(&self, event: &AccessEvent) -> Result<(), DomainError> {
        self.events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(event.clone());
        Ok(())
    }
}
