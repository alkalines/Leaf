//! Repository ports for roles, role assignments, and subusers, each with a
//! contract suite every adapter runs.

use std::collections::BTreeSet;
use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};

use crate::permission::{AdminPermission, ServerPermissionSet};
use crate::role::{Role, RoleId};
use crate::subuser::{Subuser, SubuserId};

/// Storage for [`Role`] records and the roles assigned to users.
#[async_trait]
pub trait RoleRepository: Send + Sync {
    /// Store a new role, rejecting a taken name.
    async fn create(&self, role: &Role) -> Result<(), DomainError>;

    /// Find a role by identifier.
    async fn find_by_id(&self, id: RoleId) -> Result<Option<Role>, DomainError>;

    /// Find a role by name.
    async fn find_by_name(&self, name: &str) -> Result<Option<Role>, DomainError>;

    /// Replace the stored record for an existing role.
    async fn update(&self, role: &Role) -> Result<(), DomainError>;

    /// Remove a role and every assignment of it.
    async fn delete(&self, id: RoleId) -> Result<(), DomainError>;

    /// Every role, in a stable order.
    async fn list(&self) -> Result<Vec<Role>, DomainError>;

    /// Replace the set of roles a user holds.
    async fn assign_roles(&self, user_id: UserId, role_ids: &[RoleId]) -> Result<(), DomainError>;

    /// The roles a user holds.
    async fn roles_for_user(&self, user_id: UserId) -> Result<Vec<Role>, DomainError>;

    /// The users holding a role.
    async fn users_with_role(&self, role_id: RoleId) -> Result<Vec<UserId>, DomainError>;
}

/// Storage for [`Subuser`] assignments.
#[async_trait]
pub trait SubuserRepository: Send + Sync {
    /// Store a new subuser, rejecting a duplicate assignment for the same
    /// server and account.
    async fn create(&self, subuser: &Subuser) -> Result<(), DomainError>;

    /// Find a subuser assignment by identifier.
    async fn find_by_id(&self, id: SubuserId) -> Result<Option<Subuser>, DomainError>;

    /// Find the assignment granting a user access to a server.
    async fn find_by_server_and_user(
        &self,
        server_id: ServerId,
        user_id: UserId,
    ) -> Result<Option<Subuser>, DomainError>;

    /// Replace the stored record for an existing assignment.
    async fn update(&self, subuser: &Subuser) -> Result<(), DomainError>;

    /// Remove an assignment, if present.
    async fn delete(&self, id: SubuserId) -> Result<(), DomainError>;

    /// Every subuser of a server.
    async fn list_by_server(&self, server_id: ServerId) -> Result<Vec<Subuser>, DomainError>;

    /// Every server assignment a user holds.
    async fn list_by_user(&self, user_id: UserId) -> Result<Vec<Subuser>, DomainError>;
}

fn role(name: &str) -> Role {
    Role::new(
        RoleId::new(),
        name,
        [AdminPermission::ViewNode]
            .into_iter()
            .collect::<BTreeSet<_>>(),
        BTreeSet::new(),
    )
    .expect("the suite only builds valid roles")
}

/// Run the [`RoleRepository`] contract against one implementation.
pub async fn run_role_contract<F, Fut>(build: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = Arc<dyn RoleRepository>>,
{
    role_creates_and_finds_by_id(build().await.as_ref()).await;
    role_creates_and_finds_by_name(build().await.as_ref()).await;
    role_rejects_a_taken_name(build().await.as_ref()).await;
    role_updates_an_existing_role(build().await.as_ref()).await;
    role_deletes_a_role(build().await.as_ref()).await;
    role_lists_every_role(build().await.as_ref()).await;
    role_assigns_and_lists_user_roles(build().await.as_ref()).await;
    role_lists_users_holding_it(build().await.as_ref()).await;
}

async fn role_creates_and_finds_by_id(repository: &dyn RoleRepository) {
    let stored = role("by-id");
    repository.create(&stored).await.expect("create succeeds");

    assert_eq!(
        repository
            .find_by_id(stored.id())
            .await
            .expect("lookup succeeds"),
        Some(stored)
    );
}

async fn role_creates_and_finds_by_name(repository: &dyn RoleRepository) {
    let stored = role("by-name");
    repository.create(&stored).await.expect("create succeeds");

    assert_eq!(
        repository
            .find_by_name("by-name")
            .await
            .expect("lookup succeeds"),
        Some(stored)
    );
}

async fn role_rejects_a_taken_name(repository: &dyn RoleRepository) {
    repository
        .create(&role("taken"))
        .await
        .expect("create succeeds");

    let error = repository
        .create(&role("taken"))
        .await
        .expect_err("role names are unique");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

async fn role_updates_an_existing_role(repository: &dyn RoleRepository) {
    let mut stored = role("update");
    repository.create(&stored).await.expect("create succeeds");

    stored.set_permissions([AdminPermission::UpdateNode].into_iter().collect());
    repository.update(&stored).await.expect("update succeeds");

    let found = repository
        .find_by_id(stored.id())
        .await
        .expect("lookup succeeds")
        .expect("the role is present");

    assert!(found.grants(AdminPermission::UpdateNode));
}

async fn role_deletes_a_role(repository: &dyn RoleRepository) {
    let stored = role("delete");
    repository.create(&stored).await.expect("create succeeds");

    repository
        .delete(stored.id())
        .await
        .expect("delete succeeds");

    assert_eq!(
        repository
            .find_by_id(stored.id())
            .await
            .expect("lookup succeeds"),
        None
    );
}

async fn role_lists_every_role(repository: &dyn RoleRepository) {
    let first = role("list-one");
    let second = role("list-two");
    repository.create(&first).await.expect("create succeeds");
    repository.create(&second).await.expect("create succeeds");

    let listed = repository.list().await.expect("list succeeds");

    assert_eq!(listed.len(), 2);
    assert!(listed.contains(&first));
    assert!(listed.contains(&second));
}

async fn role_assigns_and_lists_user_roles(repository: &dyn RoleRepository) {
    let first = role("assign-one");
    let second = role("assign-two");
    repository.create(&first).await.expect("create succeeds");
    repository.create(&second).await.expect("create succeeds");

    let user = UserId::new();
    repository
        .assign_roles(user, &[first.id(), second.id()])
        .await
        .expect("assign succeeds");

    let roles = repository
        .roles_for_user(user)
        .await
        .expect("lookup succeeds");
    assert_eq!(roles.len(), 2);
    assert!(roles.contains(&first));
    assert!(roles.contains(&second));

    repository
        .assign_roles(user, &[second.id()])
        .await
        .expect("replace succeeds");
    assert_eq!(
        repository
            .roles_for_user(user)
            .await
            .expect("lookup succeeds"),
        vec![second]
    );
}

async fn role_lists_users_holding_it(repository: &dyn RoleRepository) {
    let stored = role("holders");
    repository.create(&stored).await.expect("create succeeds");

    let first = UserId::new();
    let second = UserId::new();
    repository
        .assign_roles(first, &[stored.id()])
        .await
        .expect("assign succeeds");
    repository
        .assign_roles(second, &[stored.id()])
        .await
        .expect("assign succeeds");

    let holders = repository
        .users_with_role(stored.id())
        .await
        .expect("lookup succeeds");

    assert_eq!(holders.len(), 2);
    assert!(holders.contains(&first));
    assert!(holders.contains(&second));
}

fn subuser(server: ServerId, user: UserId) -> Subuser {
    Subuser::new(
        SubuserId::new(),
        server,
        user,
        ServerPermissionSet::from_names(["file.read"]),
    )
}

/// Run the [`SubuserRepository`] contract against one implementation.
pub async fn run_subuser_contract<F, Fut>(build: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = Arc<dyn SubuserRepository>>,
{
    subuser_creates_and_finds(build().await.as_ref()).await;
    subuser_rejects_a_duplicate_assignment(build().await.as_ref()).await;
    subuser_updates_permissions(build().await.as_ref()).await;
    subuser_deletes_an_assignment(build().await.as_ref()).await;
    subuser_lists_by_server_and_user(build().await.as_ref()).await;
}

async fn subuser_creates_and_finds(repository: &dyn SubuserRepository) {
    let stored = subuser(ServerId::new(), UserId::new());
    repository.create(&stored).await.expect("create succeeds");

    assert_eq!(
        repository
            .find_by_id(stored.id())
            .await
            .expect("lookup succeeds"),
        Some(stored.clone())
    );
    assert_eq!(
        repository
            .find_by_server_and_user(stored.server_id(), stored.user_id())
            .await
            .expect("lookup succeeds"),
        Some(stored)
    );
}

async fn subuser_rejects_a_duplicate_assignment(repository: &dyn SubuserRepository) {
    let server = ServerId::new();
    let user = UserId::new();
    repository
        .create(&subuser(server, user))
        .await
        .expect("create succeeds");

    let error = repository
        .create(&subuser(server, user))
        .await
        .expect_err("one assignment per server and account");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

async fn subuser_updates_permissions(repository: &dyn SubuserRepository) {
    let mut stored = subuser(ServerId::new(), UserId::new());
    repository.create(&stored).await.expect("create succeeds");

    stored.set_permissions(ServerPermissionSet::from_names(["control.start"]));
    repository.update(&stored).await.expect("update succeeds");

    let found = repository
        .find_by_id(stored.id())
        .await
        .expect("lookup succeeds")
        .expect("the assignment is present");

    assert_eq!(found.permissions(), stored.permissions());
}

async fn subuser_deletes_an_assignment(repository: &dyn SubuserRepository) {
    let stored = subuser(ServerId::new(), UserId::new());
    repository.create(&stored).await.expect("create succeeds");

    repository
        .delete(stored.id())
        .await
        .expect("delete succeeds");

    assert_eq!(
        repository
            .find_by_id(stored.id())
            .await
            .expect("lookup succeeds"),
        None
    );
}

async fn subuser_lists_by_server_and_user(repository: &dyn SubuserRepository) {
    let server = ServerId::new();
    let other_server = ServerId::new();
    let first = subuser(server, UserId::new());
    let second = subuser(server, UserId::new());
    let foreign = subuser(other_server, first.user_id());
    repository.create(&first).await.expect("create succeeds");
    repository.create(&second).await.expect("create succeeds");
    repository.create(&foreign).await.expect("create succeeds");

    let listed = repository
        .list_by_server(server)
        .await
        .expect("list succeeds");
    assert_eq!(listed.len(), 2);
    assert!(listed.contains(&first));
    assert!(listed.contains(&second));

    let by_user = repository
        .list_by_user(first.user_id())
        .await
        .expect("list succeeds");
    assert_eq!(by_user.len(), 2);
    assert!(by_user.contains(&first));
    assert!(by_user.contains(&foreign));
}

#[cfg(feature = "fakes")]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{InMemoryRoleRepository, InMemorySubuserRepository};

    #[tokio::test]
    async fn in_memory_role_repository_honours_the_contract() {
        run_role_contract(|| async {
            let repository: Arc<dyn RoleRepository> = Arc::new(InMemoryRoleRepository::default());
            repository
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_subuser_repository_honours_the_contract() {
        run_subuser_contract(|| async {
            let repository: Arc<dyn SubuserRepository> =
                Arc::new(InMemorySubuserRepository::default());
            repository
        })
        .await;
    }
}
