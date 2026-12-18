//! Mount repository port and its contract suite.

use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;

use crate::mount::{Mount, MountId};

/// Storage for mounts and their associations.
#[async_trait]
pub trait MountRepository: Send + Sync {
    /// Store a new mount, rejecting a duplicate name.
    async fn create(&self, mount: &Mount) -> Result<(), DomainError>;

    /// Find a mount by identifier.
    async fn find_by_id(&self, id: MountId) -> Result<Option<Mount>, DomainError>;

    /// Replace the stored record of an existing mount.
    async fn update(&self, mount: &Mount) -> Result<(), DomainError>;

    /// Remove a mount and its associations.
    async fn delete(&self, id: MountId) -> Result<(), DomainError>;

    /// Every mount.
    async fn list(&self) -> Result<Vec<Mount>, DomainError>;
}

/// Run the [`MountRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_mount_contract(build: impl Fn() -> Arc<dyn MountRepository>) {
    let repository = build();
    let created = Mount::new(
        MountId::new(),
        "shared".to_owned(),
        Some("a shared volume".to_owned()),
        "/srv/shared",
        "/mnt/shared",
        false,
        true,
    )
    .expect("valid mount");
    repository.create(&created).await.expect("create succeeds");
    assert_eq!(
        repository.find_by_id(created.id()).await.expect("lookup"),
        Some(created.clone())
    );

    let duplicate = Mount::new(
        MountId::new(),
        "shared".to_owned(),
        None,
        "/srv/other",
        "/mnt/other",
        false,
        false,
    )
    .expect("valid mount");
    assert!(
        matches!(
            repository.create(&duplicate).await,
            Err(DomainError::Conflict(_))
        ),
        "a duplicate name is a conflict"
    );

    let mut updated = created.clone();
    updated
        .update(
            "shared".to_owned(),
            None,
            "/srv/shared",
            "/mnt/other",
            true,
            false,
        )
        .expect("valid update");
    updated.add_node(NodeId::new());
    repository.update(&updated).await.expect("update succeeds");
    assert_eq!(
        repository.list().await.expect("list"),
        vec![updated.clone()]
    );

    repository
        .delete(created.id())
        .await
        .expect("delete succeeds");
    assert_eq!(
        repository.find_by_id(created.id()).await.expect("lookup"),
        None
    );
}
