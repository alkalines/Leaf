//! The server repository port and its contract suite.

use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};

use crate::server::Server;

/// Storage for [`Server`] records.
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

    /// Every server, which only administrators read.
    async fn list(&self) -> Result<Vec<Server>, DomainError>;
}
/// Run the [`ServerRepository`] contract against one implementation.
///
/// `build` returns a fresh, empty repository, so the suite can run in parallel
/// against several implementations without shared state.
pub async fn run_contract(build: impl Fn() -> Arc<dyn ServerRepository>) {
    creates_and_finds_by_id(build().as_ref()).await;
    updates_an_existing_server(build().as_ref()).await;
    deletes_a_server(build().as_ref()).await;
    lists_by_node(build().as_ref()).await;
    lists_by_owner(build().as_ref()).await;
    lists_every_server(build().as_ref()).await;
    reports_a_missing_server_as_absent(build().as_ref()).await;
}

fn server(owner: UserId, node: NodeId, name: &str) -> Server {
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
        owner,
        node,
        name.to_owned(),
        ServerKind::Container,
        spec,
    )
    .expect("the suite only builds valid servers")
}

async fn creates_and_finds_by_id(repository: &dyn ServerRepository) {
    let stored = server(UserId::new(), NodeId::new(), "by-id");
    repository.create(&stored).await.expect("create succeeds");

    assert_eq!(
        repository
            .find_by_id(stored.id())
            .await
            .expect("lookup succeeds"),
        Some(stored)
    );
}

async fn updates_an_existing_server(repository: &dyn ServerRepository) {
    let mut stored = server(UserId::new(), NodeId::new(), "update");
    repository.create(&stored).await.expect("create succeeds");

    stored.mark_running().expect("to running");
    repository.update(&stored).await.expect("update succeeds");

    let found = repository
        .find_by_id(stored.id())
        .await
        .expect("lookup succeeds")
        .expect("the server is present");

    assert_eq!(found.status(), crate::status::ServerStatus::Running);
}

async fn deletes_a_server(repository: &dyn ServerRepository) {
    let stored = server(UserId::new(), NodeId::new(), "delete");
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

async fn lists_by_node(repository: &dyn ServerRepository) {
    let node = NodeId::new();
    let on_node = server(UserId::new(), node, "on-node");
    let elsewhere = server(UserId::new(), NodeId::new(), "elsewhere");
    repository.create(&on_node).await.expect("create succeeds");
    repository
        .create(&elsewhere)
        .await
        .expect("create succeeds");

    let listed = repository.list_by_node(node).await.expect("list succeeds");

    assert_eq!(listed, vec![on_node]);
}

async fn lists_by_owner(repository: &dyn ServerRepository) {
    let owner = UserId::new();
    let mine = server(owner, NodeId::new(), "owned");
    let theirs = server(UserId::new(), NodeId::new(), "other");
    repository.create(&mine).await.expect("create succeeds");
    repository.create(&theirs).await.expect("create succeeds");

    let listed = repository
        .list_by_owner(owner)
        .await
        .expect("list succeeds");

    assert_eq!(listed, vec![mine]);
}

async fn lists_every_server(repository: &dyn ServerRepository) {
    let first = server(UserId::new(), NodeId::new(), "list-one");
    let second = server(UserId::new(), NodeId::new(), "list-two");
    repository.create(&first).await.expect("create succeeds");
    repository.create(&second).await.expect("create succeeds");

    let listed = repository.list().await.expect("list succeeds");

    assert_eq!(listed.len(), 2);
    assert!(listed.contains(&first));
    assert!(listed.contains(&second));
}

async fn reports_a_missing_server_as_absent(repository: &dyn ServerRepository) {
    assert_eq!(
        repository
            .find_by_id(ServerId::new())
            .await
            .expect("lookup succeeds"),
        None
    );
}

#[cfg(feature = "fakes")]
#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::InMemoryServerRepository;

    #[tokio::test]
    async fn in_memory_repository_honours_the_contract() {
        run_contract(|| Arc::new(InMemoryServerRepository::default())).await;
    }
}
