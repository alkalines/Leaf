//! Storage ports for templates, ISOs, media groups, and distributions.

use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;

use crate::distribution::Distribution;
use crate::group::MediaGroup;
use crate::ids::{DistributionId, IsoId, MediaGroupId, TemplateId};
use crate::iso::Iso;
use crate::template::Template;

/// Storage for [`Template`] records.
#[async_trait]
pub trait TemplateRepository: Send + Sync {
    /// Store a new template.
    async fn create(&self, template: &Template) -> Result<(), DomainError>;

    /// Find a template by identifier.
    async fn find_by_id(&self, id: TemplateId) -> Result<Option<Template>, DomainError>;

    /// Replace the stored record of an existing template.
    async fn update(&self, template: &Template) -> Result<(), DomainError>;

    /// Remove a template.
    async fn delete(&self, id: TemplateId) -> Result<(), DomainError>;

    /// Every template.
    async fn list(&self) -> Result<Vec<Template>, DomainError>;

    /// Templates whose name matches exactly.
    async fn find_by_name(&self, name: &str) -> Result<Option<Template>, DomainError>;

    /// Every template whose distribution matches.
    async fn list_by_distribution(&self, distribution: &str) -> Result<Vec<Template>, DomainError>;

    /// Templates available on a node.
    async fn list_available_on(&self, node: NodeId) -> Result<Vec<Template>, DomainError>;
}

#[async_trait]

pub trait IsoRepository: Send + Sync {
    /// Store a new ISO.
    async fn create(&self, iso: &Iso) -> Result<(), DomainError>;

    /// Find an ISO by identifier.
    async fn find_by_id(&self, id: IsoId) -> Result<Option<Iso>, DomainError>;

    /// Replace the stored record of an existing ISO.
    async fn update(&self, iso: &Iso) -> Result<(), DomainError>;

    /// Remove an ISO.
    async fn delete(&self, id: IsoId) -> Result<(), DomainError>;

    /// Every ISO.
    async fn list(&self) -> Result<Vec<Iso>, DomainError>;
}

/// Storage for [`MediaGroup`] records.
#[async_trait]
pub trait MediaGroupRepository: Send + Sync {
    /// Store a new media group.
    async fn create(&self, group: &MediaGroup) -> Result<(), DomainError>;

    /// Find a media group by identifier.
    async fn find_by_id(&self, id: MediaGroupId) -> Result<Option<MediaGroup>, DomainError>;

    /// Replace the stored record of an existing media group.
    async fn update(&self, group: &MediaGroup) -> Result<(), DomainError>;

    /// Remove a media group.
    async fn delete(&self, id: MediaGroupId) -> Result<(), DomainError>;

    /// Every media group.
    async fn list(&self) -> Result<Vec<MediaGroup>, DomainError>;
}

/// Storage for [`Distribution`] records.
#[async_trait]
pub trait DistributionRepository: Send + Sync {
    /// Store a new distribution.
    async fn create(&self, distribution: &Distribution) -> Result<(), DomainError>;

    /// Find a distribution by identifier.
    async fn find_by_id(&self, id: DistributionId) -> Result<Option<Distribution>, DomainError>;

    /// Replace the stored record of an existing distribution.
    async fn update(&self, distribution: &Distribution) -> Result<(), DomainError>;

    /// Remove a distribution.
    async fn delete(&self, id: DistributionId) -> Result<(), DomainError>;

    /// Every distribution.
    async fn list(&self) -> Result<Vec<Distribution>, DomainError>;
}

/// Run the [`TemplateRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_template_contract(build: impl Fn() -> Arc<dyn TemplateRepository>) {
    let repository = build();
    let template = sample_template("contract-template");
    repository.create(&template).await.expect("create succeeds");
    assert_eq!(
        repository
            .find_by_id(template.id())
            .await
            .expect("lookup succeeds"),
        Some(template.clone())
    );
    assert_eq!(
        repository
            .find_by_name("contract-template")
            .await
            .expect("lookup succeeds"),
        Some(template.clone())
    );

    let mut updated = template.clone();
    updated.confirm_on(NodeId::new());
    repository.update(&updated).await.expect("update succeeds");
    let found = repository
        .find_by_id(template.id())
        .await
        .expect("lookup succeeds")
        .expect("present");
    assert!(found.status().is_available());

    let node = updated.available_on().iter().next().copied().expect("node");
    assert_eq!(
        repository
            .list_available_on(node)
            .await
            .expect("list succeeds"),
        vec![updated.clone()]
    );
    assert_eq!(
        repository
            .list_by_distribution("Ubuntu")
            .await
            .expect("list succeeds"),
        vec![updated]
    );

    repository
        .delete(template.id())
        .await
        .expect("delete succeeds");
    assert_eq!(
        repository
            .find_by_id(template.id())
            .await
            .expect("lookup succeeds"),
        None
    );
}

/// Run the [`IsoRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_iso_contract(build: impl Fn() -> Arc<dyn IsoRepository>) {
    let repository = build();
    let iso = sample_iso("contract.iso");
    repository.create(&iso).await.expect("create succeeds");
    assert_eq!(
        repository
            .find_by_id(iso.id())
            .await
            .expect("lookup succeeds"),
        Some(iso.clone())
    );

    let mut updated = iso.clone();
    updated.confirm_on(NodeId::new(), 512);
    repository.update(&updated).await.expect("update succeeds");
    assert_eq!(
        repository
            .find_by_id(iso.id())
            .await
            .expect("lookup succeeds"),
        Some(updated)
    );
    assert_eq!(repository.list().await.expect("list succeeds").len(), 1);

    repository.delete(iso.id()).await.expect("delete succeeds");
    assert_eq!(
        repository
            .find_by_id(iso.id())
            .await
            .expect("lookup succeeds"),
        None
    );
}

/// Run the [`MediaGroupRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_media_group_contract(build: impl Fn() -> Arc<dyn MediaGroupRepository>) {
    let repository = build();
    let group = MediaGroup::new(MediaGroupId::new(), "staff".to_owned()).expect("valid");
    repository.create(&group).await.expect("create succeeds");
    assert_eq!(
        repository
            .find_by_id(group.id())
            .await
            .expect("lookup succeeds"),
        Some(group.clone())
    );

    let mut updated = group.clone();
    updated.rename("support".to_owned()).expect("valid rename");
    repository.update(&updated).await.expect("update succeeds");
    assert_eq!(
        repository.list().await.expect("list succeeds"),
        vec![updated]
    );

    repository
        .delete(group.id())
        .await
        .expect("delete succeeds");
    assert_eq!(
        repository
            .find_by_id(group.id())
            .await
            .expect("lookup succeeds"),
        None
    );
}

/// Run the [`DistributionRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_distribution_contract(build: impl Fn() -> Arc<dyn DistributionRepository>) {
    let repository = build();
    let distribution = Distribution::new(
        DistributionId::new(),
        "Ubuntu".to_owned(),
        "26.04".to_owned(),
        "debian".to_owned(),
        crate::architecture::Architecture::X86_64,
    )
    .expect("valid");
    repository
        .create(&distribution)
        .await
        .expect("create succeeds");
    assert_eq!(
        repository
            .find_by_id(distribution.id())
            .await
            .expect("lookup succeeds"),
        Some(distribution.clone())
    );

    let mut updated = distribution.clone();
    updated
        .edit(
            "Ubuntu".to_owned(),
            "26.10".to_owned(),
            "debian".to_owned(),
            crate::architecture::Architecture::X86_64,
        )
        .expect("valid edit");
    repository.update(&updated).await.expect("update succeeds");
    assert_eq!(
        repository.list().await.expect("list succeeds"),
        vec![updated]
    );

    repository
        .delete(distribution.id())
        .await
        .expect("delete succeeds");
    assert_eq!(
        repository
            .find_by_id(distribution.id())
            .await
            .expect("lookup succeeds"),
        None
    );
}

fn sample_template(name: &str) -> Template {
    Template::new(
        TemplateId::new(),
        name.to_owned(),
        "Ubuntu".to_owned(),
        "26.04".to_owned(),
        crate::architecture::Architecture::X86_64,
        crate::architecture::TemplateFormat::Qcow2,
        crate::template::TemplateKind::Vm,
        crate::architecture::MediaSource::url("https://example.test/template.qcow2".to_owned())
            .expect("valid url"),
    )
    .expect("valid template")
}

fn sample_iso(name: &str) -> Iso {
    Iso::new(
        IsoId::new(),
        name.to_owned(),
        crate::architecture::MediaSource::url("https://example.test/image.iso".to_owned())
            .expect("valid url"),
        "Debian".to_owned(),
        crate::architecture::Architecture::X86_64,
    )
    .expect("valid iso")
}
