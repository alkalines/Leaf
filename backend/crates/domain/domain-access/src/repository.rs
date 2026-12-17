//! The role repository port and its contract suite.

use std::collections::BTreeSet;
use std::future::Future;
use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{RoleId, ServerId, UserId};

use crate::permission::Permission;
use crate::role::Role;
use crate::server_permission::ServerPermissionSet;
use crate::subuser::{Subuser, SubuserId};

/// Storage for [`Role`] records and their user assignments.
#[async_trait]
pub trait RoleRepository: Send + Sync {
    /// Store a new role.
    async fn create(&self, role: &Role) -> Result<(), DomainError>;

    /// Find a role by identifier.
    async fn find_by_id(&self, id: RoleId) -> Result<Option<Role>, DomainError>;

    /// Find a role by its name.
    async fn find_by_name(&self, name: &str) -> Result<Option<Role>, DomainError>;

    /// Replace the stored role.
    async fn update(&self, role: &Role) -> Result<(), DomainError>;

    /// Delete a role and its assignments.
    async fn delete(&self, id: RoleId) -> Result<(), DomainError>;

    /// Every role.
    async fn list(&self) -> Result<Vec<Role>, DomainError>;

    /// Assign a role to a user, idempotently.
    async fn assign(&self, user_id: UserId, role_id: RoleId) -> Result<(), DomainError>;

    /// Remove a role from a user, reporting whether it was assigned.
    async fn unassign(&self, user_id: UserId, role_id: RoleId) -> Result<bool, DomainError>;

    /// Every role assigned to a user.
    async fn roles_of(&self, user_id: UserId) -> Result<Vec<Role>, DomainError>;

    /// Every user holding a role.
    async fn users_with_role(&self, role_id: RoleId) -> Result<Vec<UserId>, DomainError>;

    /// How many users hold a role.
    async fn assignment_count(&self, role_id: RoleId) -> Result<u64, DomainError>;
}

/// The users a database-backed adapter needs rows for before an assignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seed {
    /// The user who receives roles in the assignment cases.
    pub user: UserId,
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

/// The server and user rows a database-backed adapter needs before a subuser
/// assignment can be stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubuserSeed {
    /// The server that receives subusers in the list cases.
    pub server: ServerId,
    /// A second server, for the list cases that must not leak foreign grants.
    pub other_server: ServerId,
    /// The user granted access in the first assignment.
    pub user: UserId,
    /// A second user, for the duplicate and list cases.
    pub other_user: UserId,
}

/// Run the [`RoleRepository`] contract against one implementation.
pub async fn run_contract<F, Fut>(build: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = (Arc<dyn RoleRepository>, Seed)>,
{
    let (repository, _) = build().await;
    creates_and_finds(repository.as_ref()).await;

    let (repository, _) = build().await;
    rejects_a_duplicate_name(repository.as_ref()).await;

    let (repository, _) = build().await;
    updates_a_role(repository.as_ref()).await;

    let (repository, _) = build().await;
    deletes_a_role(repository.as_ref()).await;

    let (repository, seed) = build().await;
    assigns_and_unassigns(repository.as_ref(), seed).await;

    let (repository, seed) = build().await;
    lists_roles_of_a_user(repository.as_ref(), seed).await;
}

async fn creates_and_finds(repository: &dyn RoleRepository) {
    let role = Role::new(
        RoleId::new(),
        "Node reader",
        BTreeSet::from([Permission::NodeList]),
        None,
    )
    .expect("valid role");

    repository.create(&role).await.expect("create succeeds");

    assert_eq!(
        repository
            .find_by_id(role.id())
            .await
            .expect("lookup succeeds"),
        Some(role.clone())
    );
    assert_eq!(
        repository
            .find_by_name("Node reader")
            .await
            .expect("lookup succeeds"),
        Some(role)
    );
}

async fn rejects_a_duplicate_name(repository: &dyn RoleRepository) {
    let first = Role::new(RoleId::new(), "Duplicated", BTreeSet::new(), None).expect("valid role");
    let second = Role::new(RoleId::new(), "Duplicated", BTreeSet::new(), None).expect("valid role");
    repository.create(&first).await.expect("create succeeds");

    let error = repository
        .create(&second)
        .await
        .expect_err("the name is taken");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

async fn updates_a_role(repository: &dyn RoleRepository) {
    let mut role = Role::new(
        RoleId::new(),
        "Updatable",
        BTreeSet::from([Permission::ServerList]),
        None,
    )
    .expect("valid role");
    repository.create(&role).await.expect("create succeeds");

    role.set_permissions(BTreeSet::from([
        Permission::ServerList,
        Permission::ServerView,
    ]));
    repository.update(&role).await.expect("update succeeds");

    assert_eq!(
        repository
            .find_by_id(role.id())
            .await
            .expect("lookup succeeds"),
        Some(role)
    );
}

async fn deletes_a_role(repository: &dyn RoleRepository) {
    let role = Role::new(RoleId::new(), "Deletable", BTreeSet::new(), None).expect("valid role");
    repository.create(&role).await.expect("create succeeds");

    repository.delete(role.id()).await.expect("delete succeeds");

    assert_eq!(
        repository
            .find_by_id(role.id())
            .await
            .expect("lookup succeeds"),
        None
    );
}

async fn assigns_and_unassigns(repository: &dyn RoleRepository, seed: Seed) {
    let role = Role::new(RoleId::new(), "Assigned", BTreeSet::new(), None).expect("valid role");
    repository.create(&role).await.expect("create succeeds");

    repository
        .assign(seed.user, role.id())
        .await
        .expect("assign succeeds");
    repository
        .assign(seed.user, role.id())
        .await
        .expect("assign is idempotent");

    assert_eq!(
        repository
            .roles_of(seed.user)
            .await
            .expect("list succeeds")
            .len(),
        1
    );
    assert_eq!(
        repository
            .assignment_count(role.id())
            .await
            .expect("count succeeds"),
        1
    );
    assert_eq!(
        repository
            .users_with_role(role.id())
            .await
            .expect("list succeeds"),
        vec![seed.user]
    );

    assert!(
        repository
            .unassign(seed.user, role.id())
            .await
            .expect("unassign succeeds")
    );
    assert!(
        !repository
            .unassign(seed.user, role.id())
            .await
            .expect("unassign is idempotent")
    );
    assert_eq!(
        repository.roles_of(seed.user).await.expect("list succeeds"),
        Vec::<crate::role::Role>::new()
    );
}

async fn lists_roles_of_a_user(repository: &dyn RoleRepository, seed: Seed) {
    let first = Role::new(RoleId::new(), "First", BTreeSet::new(), None).expect("valid role");
    let second = Role::new(RoleId::new(), "Second", BTreeSet::new(), None).expect("valid role");
    repository.create(&first).await.expect("create succeeds");
    repository.create(&second).await.expect("create succeeds");
    repository
        .assign(seed.user, first.id())
        .await
        .expect("assigns");
    repository
        .assign(seed.user, second.id())
        .await
        .expect("assigns");

    let mut names: Vec<String> = repository
        .roles_of(seed.user)
        .await
        .expect("list succeeds")
        .into_iter()
        .map(|role| role.name().to_owned())
        .collect();
    names.sort();
    assert_eq!(names, vec!["First".to_owned(), "Second".to_owned()]);
}

/// Run the [`SubuserRepository`] contract against one implementation.
pub async fn run_subuser_contract<F, Fut>(build: F)
where
    F: Fn() -> Fut,
    Fut: Future<Output = (Arc<dyn SubuserRepository>, SubuserSeed)>,
{
    let (repository, seed) = build().await;
    subuser_creates_and_finds(repository.as_ref(), seed).await;

    let (repository, seed) = build().await;
    subuser_rejects_a_duplicate_assignment(repository.as_ref(), seed).await;

    let (repository, seed) = build().await;
    subuser_updates_permissions(repository.as_ref(), seed).await;

    let (repository, seed) = build().await;
    subuser_deletes_an_assignment(repository.as_ref(), seed).await;

    let (repository, seed) = build().await;
    subuser_lists_by_server_and_user(repository.as_ref(), seed).await;
}

fn subuser(server: ServerId, user: UserId) -> Subuser {
    Subuser::new(
        SubuserId::new(),
        server,
        user,
        ServerPermissionSet::from_names(["file.read"]),
    )
}

async fn subuser_creates_and_finds(repository: &dyn SubuserRepository, seed: SubuserSeed) {
    let stored = subuser(seed.server, seed.user);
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

async fn subuser_rejects_a_duplicate_assignment(
    repository: &dyn SubuserRepository,
    seed: SubuserSeed,
) {
    repository
        .create(&subuser(seed.server, seed.user))
        .await
        .expect("create succeeds");

    let error = repository
        .create(&subuser(seed.server, seed.user))
        .await
        .expect_err("one assignment per server and account");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

async fn subuser_updates_permissions(repository: &dyn SubuserRepository, seed: SubuserSeed) {
    let mut stored = subuser(seed.server, seed.user);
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

async fn subuser_deletes_an_assignment(repository: &dyn SubuserRepository, seed: SubuserSeed) {
    let stored = subuser(seed.server, seed.user);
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

async fn subuser_lists_by_server_and_user(repository: &dyn SubuserRepository, seed: SubuserSeed) {
    let first = subuser(seed.server, seed.user);
    let second = subuser(seed.server, seed.other_user);
    let foreign = subuser(seed.other_server, seed.user);
    repository.create(&first).await.expect("create succeeds");
    repository.create(&second).await.expect("create succeeds");
    repository.create(&foreign).await.expect("create succeeds");

    let listed = repository
        .list_by_server(seed.server)
        .await
        .expect("list succeeds");
    assert_eq!(listed.len(), 2);
    assert!(listed.contains(&first));
    assert!(listed.contains(&second));

    let by_user = repository
        .list_by_user(seed.user)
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
    async fn in_memory_repository_honours_the_contract() {
        run_contract(|| async {
            let seed = Seed {
                user: UserId::new(),
            };
            let repository: Arc<dyn RoleRepository> = Arc::new(InMemoryRoleRepository::default());
            (repository, seed)
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_subuser_repository_honours_the_contract() {
        run_subuser_contract(|| async {
            let seed = SubuserSeed {
                server: ServerId::new(),
                other_server: ServerId::new(),
                user: UserId::new(),
                other_user: UserId::new(),
            };
            let repository: Arc<dyn SubuserRepository> =
                Arc::new(InMemorySubuserRepository::default());
            (repository, seed)
        })
        .await;
    }
}
