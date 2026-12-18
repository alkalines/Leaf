//! The server repository port and its contract suite.

use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{AllocationId, EggId, NodeId, OrganizationId, ServerId, UserId};

use crate::allocation::Allocation;
use crate::owner::ServerOwner;
use crate::power::{PowerAction, PowerActionRecord};
use crate::server::Server;

/// Storage for [`Server`] records, their port [`Allocation`]s and the
/// [`PowerActionRecord`] history.
#[async_trait]
pub trait ServerRepository: Send + Sync {
    /// Store a new server.
    async fn create(&self, server: &Server) -> Result<(), DomainError>;

    /// Find a server by identifier.
    async fn find_by_id(&self, id: ServerId) -> Result<Option<Server>, DomainError>;

    /// Replace the stored record for an existing server.
    async fn update(&self, server: &Server) -> Result<(), DomainError>;

    /// Remove a server, if present.
    async fn delete(&self, id: ServerId) -> Result<(), DomainError>;

    /// Every server on a node, which the node-deletion rule needs.
    async fn list_by_node(&self, node: NodeId) -> Result<Vec<Server>, DomainError>;

    /// Every server owned by a user.
    async fn list_by_owner(&self, owner: UserId) -> Result<Vec<Server>, DomainError>;

    /// Every server owned by an organization.
    async fn list_by_organization(
        &self,
        organization: OrganizationId,
    ) -> Result<Vec<Server>, DomainError>;

    /// Every server, which only administrators read.
    async fn list(&self) -> Result<Vec<Server>, DomainError>;

    /// Store a free allocation on a node.
    async fn create_allocation(&self, allocation: &Allocation) -> Result<(), DomainError>;

    /// Find an allocation by identifier.
    async fn find_allocation(&self, id: AllocationId) -> Result<Option<Allocation>, DomainError>;

    /// Persist the binding of an allocation, rejecting a port another server
    /// already holds.
    async fn bind_allocation(
        &self,
        id: AllocationId,
        server_id: ServerId,
    ) -> Result<(), DomainError>;

    /// Free an allocation so another server can claim it.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the allocation does not exist.
    async fn release_allocation(&self, id: AllocationId) -> Result<(), DomainError>;

    /// Replace an allocation's attributes and binding.
    async fn update_allocation(&self, allocation: &Allocation) -> Result<(), DomainError>;

    /// Delete an allocation from its node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the allocation does not exist.
    async fn delete_allocation(&self, id: AllocationId) -> Result<(), DomainError>;

    /// Every allocation on a node, bound or free.
    async fn list_allocations(&self, node: NodeId) -> Result<Vec<Allocation>, DomainError>;

    /// Record a requested power action.
    async fn record_power_action(&self, record: &PowerActionRecord) -> Result<(), DomainError>;

    /// Close the newest pending record of a server for one action.
    ///
    /// The history is append-only: a request is written once when it is accepted
    /// and closed in place when the node answers, so the row keeps the user who
    /// asked and the instant they asked at. Returns `false` when no record was
    /// pending, which a retried job produces and is not an error.
    async fn complete_power_action(
        &self,
        server_id: ServerId,
        action: PowerAction,
        outcome: &PowerActionRecord,
    ) -> Result<bool, DomainError>;

    /// The power-action history of a server, newest last.
    async fn list_power_actions(
        &self,
        server_id: ServerId,
    ) -> Result<Vec<PowerActionRecord>, DomainError>;

    /// Acquire a node-scoped placement lock that serializes deployment
    /// capacity checks across panel instances.
    async fn lock_placement(&self, node: NodeId) -> Result<Box<dyn PlacementLock>, DomainError>;
}

/// A held node-scoped placement lock. Dropping it releases the lock.
#[async_trait]
pub trait PlacementLock: Send + Sync {
    /// Release the lock.
    ///
    /// # Errors
    ///
    /// Propagates the adapter's failure to release the underlying lock.
    async fn release(self: Box<Self>) -> Result<(), DomainError>;
}

/// The rows a server points at, which an adapter backed by foreign keys needs
/// to exist before the server row can be stored.
///
/// The fake ignores this; the Postgres adapter inserts the rows it names. The
/// suite asks for a fresh seed per case, so each case is independent. Two of
/// each are needed because the list cases compare a server against one that
/// belongs to somebody else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seed {
    /// The user who owns the servers a case creates.
    pub owner: UserId,
    /// A second user, for the cases that must not see the first one's servers.
    pub other_owner: UserId,
    /// The node that hosts them.
    pub node: NodeId,
    /// A second node, for the same reason.
    pub other_node: NodeId,
    /// A second organization, for the organization-owner list case.
    pub organization: OrganizationId,
    /// A second organization, for the cases that must not see the first one's
    /// servers.
    pub other_organization: OrganizationId,
}

/// Run the [`ServerRepository`] contract against one implementation.
///
/// `build` hands out a repository with no rows and the seed its servers
/// reference; it is awaited because an adapter backed by a database writes those
/// rows asynchronously. The suite calls it once per case, so the cases stay
/// independent.
pub async fn run_contract<F, Fut>(build: F)
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = (Arc<dyn ServerRepository>, Seed)>,
{
    creates_and_finds_by_id(build().await).await;
    updates_an_existing_server(build().await).await;
    persists_provider_id_and_extras(build().await).await;
    deletes_a_server(build().await).await;
    lists_by_node(build().await).await;
    lists_by_owner(build().await).await;
    lists_by_organization(build().await).await;
    lists_every_server(build().await).await;
    reports_a_missing_server_as_absent(build().await).await;
    stores_and_finds_an_allocation(build().await).await;
    binds_an_allocation_once(build().await).await;
    records_power_actions(build().await).await;
}

fn server(seed: Seed, name: &str) -> Server {
    use crate::kind::ServerKind;
    use crate::spec::ServerSpec;

    let spec = ServerSpec::builder()
        .cores(1)
        .memory_mb(512)
        .disk_gb(5)
        .image("images:alpine/3.22")
        .build()
        .expect("the suite only builds valid specs");

    Server::new(
        ServerId::new(),
        ServerOwner::User(seed.owner),
        seed.node,
        name.to_owned(),
        ServerKind::Container,
        spec,
    )
    .expect("the suite only builds valid servers")
}

fn organization_server(seed: Seed, organization: OrganizationId, name: &str) -> Server {
    let mut server = server(seed, name);
    server.transfer_owner(ServerOwner::Organization(organization));
    server
}

fn allocation(seed: Seed) -> Allocation {
    Allocation::new(
        AllocationId::new(),
        seed.node,
        "10.210.0.10"
            .parse()
            .expect("the suite uses a valid address"),
        25565,
    )
}

async fn creates_and_finds_by_id((repository, seed): (Arc<dyn ServerRepository>, Seed)) {
    let stored = server(seed, "by-id");
    repository.create(&stored).await.expect("create succeeds");

    assert_eq!(
        repository
            .find_by_id(stored.id())
            .await
            .expect("lookup succeeds"),
        Some(stored)
    );
}

async fn updates_an_existing_server((repository, seed): (Arc<dyn ServerRepository>, Seed)) {
    let mut stored = server(seed, "update");
    repository.create(&stored).await.expect("create succeeds");

    stored.mark_running().expect("to running");
    stored.begin_resize().expect("a resize starts");
    stored
        .complete_resize(
            crate::spec::ServerSpec::builder()
                .cores(8)
                .memory_mb(4096)
                .disk_gb(40)
                .image("images:debian/13")
                .build()
                .expect("a valid spec"),
        )
        .expect("the resize completes");
    repository.update(&stored).await.expect("update succeeds");

    let found = repository
        .find_by_id(stored.id())
        .await
        .expect("lookup succeeds")
        .expect("the server is present");

    assert_eq!(found.status(), crate::status::ServerStatus::Running);
    assert_eq!(found.spec().cores(), 8);
    assert_eq!(found.spec().memory_mb(), 4096);
    assert_eq!(found.spec().disk_gb(), 40);
    assert_eq!(found.spec().image(), "images:debian/13");

    let destination = seed.other_node;
    stored
        .begin_migrate(destination)
        .expect("a migration starts");
    stored.complete_migrate().expect("the migration completes");
    repository.update(&stored).await.expect("update succeeds");

    let moved = repository
        .find_by_id(stored.id())
        .await
        .expect("lookup succeeds")
        .expect("the server is present");
    assert_eq!(moved.node_id(), destination);
}

async fn persists_provider_id_and_extras((repository, seed): (Arc<dyn ServerRepository>, Seed)) {
    let mut stored = server(seed, "extras");
    repository.create(&stored).await.expect("create succeeds");

    stored.set_provider_id(Some("incus-abc".to_owned()));
    stored.set_extras(
        [("variant".to_owned(), "java".to_owned())]
            .into_iter()
            .collect(),
    );
    let egg_id = EggId::new();
    stored.set_egg_id(Some(egg_id));
    stored.set_startup(Some("java -jar server.jar".to_owned()));
    stored.set_egg_variables(
        [("JAVA_VERSION".to_owned(), "21".to_owned())]
            .into_iter()
            .collect(),
    );
    repository.update(&stored).await.expect("update succeeds");

    let found = repository
        .find_by_id(stored.id())
        .await
        .expect("lookup succeeds")
        .expect("the server is present");

    assert_eq!(found.provider_id(), Some("incus-abc"));
    assert_eq!(
        found.extras().get("variant").map(String::as_str),
        Some("java")
    );
    assert_eq!(found.egg_id(), Some(egg_id));
    assert_eq!(found.startup(), Some("java -jar server.jar"));
    assert_eq!(found.variable_value("JAVA_VERSION"), Some("21"));
}

async fn deletes_a_server((repository, seed): (Arc<dyn ServerRepository>, Seed)) {
    let stored = server(seed, "delete");
    repository.create(&stored).await.expect("create succeeds");

    let bound = allocation(seed);
    repository
        .create_allocation(&bound)
        .await
        .expect("allocation stored");
    repository
        .bind_allocation(bound.id(), stored.id())
        .await
        .expect("allocation bound");
    let mut attributed = repository
        .find_allocation(bound.id())
        .await
        .expect("lookup succeeds")
        .expect("allocation present");
    attributed.set_alias(Some("play".to_owned()));
    attributed.set_notes("keep me".to_owned());
    attributed.set_primary(true);
    attributed.set_locked(true);
    attributed.set_show_port(false);
    repository
        .update_allocation(&attributed)
        .await
        .expect("attributes stored");

    let untouched = allocation(Seed {
        node: seed.other_node,
        ..seed
    });
    repository
        .create_allocation(&untouched)
        .await
        .expect("second allocation stored");
    let other = server(
        Seed {
            node: seed.other_node,
            ..seed
        },
        "other",
    );
    repository.create(&other).await.expect("create succeeds");
    repository
        .bind_allocation(untouched.id(), other.id())
        .await
        .expect("second allocation bound");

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
    let freed = repository
        .find_allocation(bound.id())
        .await
        .expect("lookup succeeds")
        .expect("the allocation remains");
    assert!(
        freed.is_free(),
        "the deleted server releases its allocation"
    );
    assert_eq!(freed.alias(), None);
    assert_eq!(freed.notes(), "");
    assert!(!freed.is_primary());
    assert!(!freed.is_locked());
    assert!(freed.show_port());

    let still_bound = repository
        .find_allocation(untouched.id())
        .await
        .expect("lookup succeeds")
        .expect("the second allocation remains");
    assert_eq!(still_bound.server_id(), Some(other.id()));
}

async fn lists_by_node((repository, seed): (Arc<dyn ServerRepository>, Seed)) {
    let on_node = server(seed, "on-node");
    let elsewhere = server(
        Seed {
            node: seed.other_node,
            ..seed
        },
        "elsewhere",
    );
    repository.create(&on_node).await.expect("create succeeds");
    repository
        .create(&elsewhere)
        .await
        .expect("create succeeds");

    let listed = repository
        .list_by_node(seed.node)
        .await
        .expect("list succeeds");

    assert_eq!(listed, vec![on_node]);
}

async fn lists_by_owner((repository, seed): (Arc<dyn ServerRepository>, Seed)) {
    let mine = server(seed, "owned");
    let theirs = server(
        Seed {
            owner: seed.other_owner,
            ..seed
        },
        "other",
    );
    repository.create(&mine).await.expect("create succeeds");
    repository.create(&theirs).await.expect("create succeeds");

    let listed = repository
        .list_by_owner(seed.owner)
        .await
        .expect("list succeeds");

    assert_eq!(listed, vec![mine]);
}

async fn lists_every_server((repository, seed): (Arc<dyn ServerRepository>, Seed)) {
    let first = server(seed, "list-one");
    let second = server(seed, "list-two");
    repository.create(&first).await.expect("create succeeds");
    repository.create(&second).await.expect("create succeeds");

    let listed = repository.list().await.expect("list succeeds");

    assert_eq!(listed.len(), 2);
    assert!(listed.contains(&first));
    assert!(listed.contains(&second));
}

async fn lists_by_organization((repository, seed): (Arc<dyn ServerRepository>, Seed)) {
    let mine = organization_server(seed, seed.organization, "org-owned");
    let theirs = organization_server(seed, seed.other_organization, "other-org-owned");
    let personal = server(seed, "personal");
    repository.create(&mine).await.expect("create succeeds");
    repository.create(&theirs).await.expect("create succeeds");
    repository.create(&personal).await.expect("create succeeds");

    let listed = repository
        .list_by_organization(seed.organization)
        .await
        .expect("list succeeds");

    assert_eq!(listed, vec![mine]);
}

async fn reports_a_missing_server_as_absent(
    (repository, _seed): (Arc<dyn ServerRepository>, Seed),
) {
    assert_eq!(
        repository
            .find_by_id(ServerId::new())
            .await
            .expect("lookup succeeds"),
        None
    );
}

async fn stores_and_finds_an_allocation((repository, seed): (Arc<dyn ServerRepository>, Seed)) {
    let stored = allocation(seed);
    repository
        .create_allocation(&stored)
        .await
        .expect("create succeeds");

    assert_eq!(
        repository
            .find_allocation(stored.id())
            .await
            .expect("lookup succeeds"),
        Some(stored.clone())
    );
    assert_eq!(
        repository
            .list_allocations(seed.node)
            .await
            .expect("list succeeds"),
        vec![stored]
    );
}

async fn binds_an_allocation_once((repository, seed): (Arc<dyn ServerRepository>, Seed)) {
    let stored = allocation(seed);
    repository
        .create_allocation(&stored)
        .await
        .expect("create succeeds");

    let holder = server(seed, "holder");
    repository.create(&holder).await.expect("create succeeds");

    repository
        .bind_allocation(stored.id(), holder.id())
        .await
        .expect("the first binding succeeds");

    let found = repository
        .find_allocation(stored.id())
        .await
        .expect("lookup succeeds")
        .expect("the allocation is present");
    assert_eq!(found.server_id(), Some(holder.id()));

    let rival = server(seed, "rival");
    repository.create(&rival).await.expect("create succeeds");

    let error = repository
        .bind_allocation(stored.id(), rival.id())
        .await
        .expect_err("the port already belongs to a server");

    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

async fn records_power_actions((repository, seed): (Arc<dyn ServerRepository>, Seed)) {
    let stored = server(seed, "power");
    repository.create(&stored).await.expect("create succeeds");

    let mut record = crate::power::PowerActionRecord::requested(
        stored.id(),
        match stored.owner() {
            ServerOwner::User(id) => id,
            ServerOwner::Organization(_) => seed.owner,
        },
        crate::power::PowerAction::Stop,
    );
    repository
        .record_power_action(&record)
        .await
        .expect("record succeeds");

    record.complete();
    repository
        .record_power_action(&record)
        .await
        .expect("the completed state is recorded");

    let history = repository
        .list_power_actions(stored.id())
        .await
        .expect("history succeeds");

    assert_eq!(history.len(), 2);
    assert_eq!(
        history[0].status(),
        crate::power::PowerActionStatus::Requested
    );
    assert_eq!(
        history[1].status(),
        crate::power::PowerActionStatus::Completed
    );
}

#[cfg(feature = "fakes")]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::InMemoryServerRepository;

    #[tokio::test]
    async fn in_memory_repository_honours_the_contract() {
        run_contract(|| async {
            let seed = Seed {
                owner: UserId::new(),
                other_owner: UserId::new(),
                organization: OrganizationId::new(),
                other_organization: OrganizationId::new(),
                node: NodeId::new(),
                other_node: NodeId::new(),
            };

            let repository: Arc<dyn ServerRepository> =
                Arc::new(InMemoryServerRepository::default());

            (repository, seed)
        })
        .await;
    }
}
