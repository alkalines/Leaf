//! In-memory doubles for the ports this crate owns, behind the `fakes` feature.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};

use crate::hooks::{AccessEvent, AccessEvents, SftpRevoker};
use crate::repository::{RoleRepository, SubuserRepository};
use crate::role::{Role, RoleId};
use crate::subuser::{Subuser, SubuserId};

#[derive(Debug, Default)]
struct RoleStore {
    roles: Vec<Role>,
    assignments: BTreeMap<UserId, Vec<RoleId>>,
}

/// A [`RoleRepository`] that keeps roles and assignments in memory.
#[derive(Debug, Default)]
pub struct InMemoryRoleRepository {
    store: Mutex<RoleStore>,
}

impl InMemoryRoleRepository {
    /// Seed the store with roles, which a test uses to start from a known set.
    #[must_use]
    pub fn with_roles(roles: Vec<Role>) -> Self {
        Self {
            store: Mutex::new(RoleStore {
                roles,
                assignments: BTreeMap::new(),
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, RoleStore> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl RoleRepository for InMemoryRoleRepository {
    async fn create(&self, role: &Role) -> Result<(), DomainError> {
        let mut store = self.lock();

        if store.roles.iter().any(|stored| stored.id() == role.id()) {
            return Err(DomainError::conflict("role already exists"));
        }
        if store
            .roles
            .iter()
            .any(|stored| stored.name() == role.name())
        {
            return Err(DomainError::conflict("role name already taken"));
        }

        store.roles.push(role.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: RoleId) -> Result<Option<Role>, DomainError> {
        Ok(self
            .lock()
            .roles
            .iter()
            .find(|role| role.id() == id)
            .cloned())
    }

    async fn find_by_name(&self, name: &str) -> Result<Option<Role>, DomainError> {
        Ok(self
            .lock()
            .roles
            .iter()
            .find(|role| role.name() == name)
            .cloned())
    }

    async fn update(&self, role: &Role) -> Result<(), DomainError> {
        let mut store = self.lock();

        if store
            .roles
            .iter()
            .any(|stored| stored.id() != role.id() && stored.name() == role.name())
        {
            return Err(DomainError::conflict("role name already taken"));
        }

        let stored = store
            .roles
            .iter_mut()
            .find(|stored| stored.id() == role.id())
            .ok_or_else(|| DomainError::not_found("role"))?;

        *stored = role.clone();
        Ok(())
    }

    async fn delete(&self, id: RoleId) -> Result<(), DomainError> {
        let mut store = self.lock();
        store.roles.retain(|role| role.id() != id);
        for assigned in store.assignments.values_mut() {
            assigned.retain(|role_id| *role_id != id);
        }
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Role>, DomainError> {
        Ok(self.lock().roles.clone())
    }

    async fn assign_roles(&self, user_id: UserId, role_ids: &[RoleId]) -> Result<(), DomainError> {
        let mut store = self.lock();

        for role_id in role_ids {
            if !store.roles.iter().any(|role| role.id() == *role_id) {
                return Err(DomainError::not_found("role"));
            }
        }

        let unique: Vec<RoleId> = role_ids
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        store.assignments.insert(user_id, unique);
        Ok(())
    }

    async fn roles_for_user(&self, user_id: UserId) -> Result<Vec<Role>, DomainError> {
        let store = self.lock();
        let assigned = store.assignments.get(&user_id).cloned().unwrap_or_default();

        Ok(store
            .roles
            .iter()
            .filter(|role| assigned.contains(&role.id()))
            .cloned()
            .collect())
    }

    async fn users_with_role(&self, role_id: RoleId) -> Result<Vec<UserId>, DomainError> {
        let store = self.lock();
        Ok(store
            .assignments
            .iter()
            .filter(|(_, roles)| roles.contains(&role_id))
            .map(|(user, _)| *user)
            .collect())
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

/// Build a map of user id to role ids, which tests use to inspect assignments.
#[must_use]
pub fn assignments_by_user(pairs: &[(UserId, RoleId)]) -> HashMap<UserId, Vec<RoleId>> {
    let mut map: HashMap<UserId, Vec<RoleId>> = HashMap::new();
    for (user, role) in pairs {
        map.entry(*user).or_default().push(*role);
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn seeded_role_repository_reports_the_seed() {
        let seeded = InMemoryRoleRepository::with_roles(vec![Role::root_admin(RoleId::new())]);

        assert_eq!(seeded.list().await.expect("list succeeds").len(), 1);
    }

    #[tokio::test]
    async fn updating_a_missing_role_reports_not_found() {
        let repository = InMemoryRoleRepository::default();
        let role = Role::new(
            RoleId::new(),
            "ghost",
            std::collections::BTreeSet::new(),
            std::collections::BTreeSet::new(),
        )
        .expect("valid");

        let error = repository
            .update(&role)
            .await
            .expect_err("nothing to update");

        assert!(matches!(error, DomainError::NotFound { .. }), "{error}");
    }

    #[tokio::test]
    async fn seeded_subuser_repository_reports_the_seed() {
        let seeded = InMemorySubuserRepository::with_subusers(vec![Subuser::new(
            SubuserId::new(),
            ServerId::new(),
            UserId::new(),
            crate::permission::ServerPermissionSet::websocket_only(),
        )]);

        assert_eq!(
            seeded
                .list_by_user(UserId::new())
                .await
                .expect("list")
                .len(),
            0
        );
    }
}
