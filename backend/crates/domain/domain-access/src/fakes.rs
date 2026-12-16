//! In-memory doubles for the ports this crate owns, behind the `fakes` feature.

use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{RoleId, UserId};

use crate::repository::RoleRepository;
use crate::role::Role;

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
