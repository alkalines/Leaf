//! Egg repository ports and their contract suites.

use std::sync::Arc;

use crate::catalog::CachedCatalog;
use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{EggId, EggVariableId};

use crate::egg::Egg;
use crate::variable::EggVariable;

/// Storage for [`Egg`] records.
#[async_trait]
pub trait EggRepository: Send + Sync {
    /// Store a new egg.
    async fn create(&self, egg: &Egg) -> Result<(), DomainError>;

    /// Find an egg by identifier.
    async fn find_by_id(&self, id: EggId) -> Result<Option<Egg>, DomainError>;

    /// Find an egg by its unique identifier slug.
    async fn find_by_identifier(&self, identifier: &str) -> Result<Option<Egg>, DomainError>;

    /// Replace the stored record of an existing egg.
    async fn update(&self, egg: &Egg) -> Result<(), DomainError>;

    /// Remove an egg.
    async fn delete(&self, id: EggId) -> Result<(), DomainError>;

    /// Every egg.
    async fn list(&self) -> Result<Vec<Egg>, DomainError>;
}

/// Storage for [`EggVariable`] records.
#[async_trait]
pub trait EggVariableRepository: Send + Sync {
    /// Store a new variable.
    async fn create(&self, variable: &EggVariable) -> Result<(), DomainError>;

    /// Find a variable of an egg by identifier.
    async fn find_by_id(
        &self,
        egg_id: EggId,
        id: EggVariableId,
    ) -> Result<Option<EggVariable>, DomainError>;

    /// Find a variable of an egg by environment name.
    async fn find_by_env(
        &self,
        egg_id: EggId,
        env_variable: &str,
    ) -> Result<Option<EggVariable>, DomainError>;

    /// Replace the stored record of an existing variable.
    async fn update(&self, variable: &EggVariable) -> Result<(), DomainError>;

    /// Remove one variable of an egg.
    async fn delete(&self, egg_id: EggId, id: EggVariableId) -> Result<(), DomainError>;

    /// Remove every variable of an egg.
    async fn delete_by_egg(&self, egg_id: EggId) -> Result<(), DomainError>;

    /// Every variable of an egg.
    async fn list_by_egg(&self, egg_id: EggId) -> Result<Vec<EggVariable>, DomainError>;
}

/// Resolves the version advertised at an egg's update URL.
#[async_trait]
pub trait EggUpdateSource: Send + Sync {
    /// Return the version advertised at `url`, or `None` when nothing is
    /// advertised.
    ///
    /// # Errors
    ///
    /// Returns an error when the source cannot be reached or its response is
    /// malformed.
    async fn latest_version(&self, url: &str) -> Result<Option<String>, DomainError>;
}

/// Reports how many servers use an egg, for deletion guards.
#[async_trait]
pub trait EggUsage: Send + Sync {
    /// The number of servers currently using the egg.
    async fn servers_using(&self, egg_id: EggId) -> Result<u64, DomainError>;
}

/// Fetches the configured catalog index and egg documents by URL.
#[async_trait]
pub trait EggCatalogSource: Send + Sync {
    /// The default index URL from configuration, when any.
    fn default_index_url(&self) -> Option<String> {
        None
    }

    /// Fetch the raw catalog index document.
    async fn fetch_index(&self) -> Result<String, DomainError>;

    /// Fetch the raw catalog index document from a specific URL.
    async fn fetch_index_from(&self, url: &str) -> Result<String, DomainError>;

    /// Fetch the raw egg document at a URL.
    async fn fetch_document(&self, url: &str) -> Result<String, DomainError>;

    /// Fetch every candidate document in a repository URL, each paired with
    /// the URL it came from.
    async fn fetch_repository_documents(
        &self,
        url: &str,
    ) -> Result<Vec<crate::catalog::RepositoryDocument>, DomainError>;
}

/// Stores the last catalog fetched from the index.
#[async_trait]
pub trait EggCatalogCache: Send + Sync {
    /// The cached catalog, when one was stored.
    async fn load(&self) -> Result<Option<CachedCatalog>, DomainError>;

    /// Replace the cached catalog.
    async fn store(&self, catalog: &CachedCatalog) -> Result<(), DomainError>;
}

/// Run the [`EggRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_egg_contract(build: impl Fn() -> Arc<dyn EggRepository>) {
    let repository = build();
    let egg = Egg::new(
        EggId::new(),
        crate::egg::EggSpec {
            name: "Vanilla".to_owned(),
            identifier: "vanilla".to_owned(),
            docker_images: vec!["ghcr.io/example/java:21".to_owned()],
            startup_commands: vec!["java -jar server.jar".to_owned()],
            ..crate::egg::EggSpec::default()
        },
    )
    .expect("valid egg");

    repository.create(&egg).await.expect("create succeeds");
    assert_eq!(
        repository.find_by_id(egg.id()).await.expect("lookup"),
        Some(egg.clone())
    );
    assert_eq!(
        repository
            .find_by_identifier("vanilla")
            .await
            .expect("lookup"),
        Some(egg.clone())
    );
    assert_eq!(repository.list().await.expect("list"), vec![egg.clone()]);

    let mut updated = egg.clone();
    let mut spec = updated.to_spec();
    spec.stop_command = Some("stop".to_owned());
    updated = Egg::new(egg.id(), spec).expect("valid update");
    repository.update(&updated).await.expect("update succeeds");
    assert_eq!(repository.list().await.expect("list"), vec![updated]);

    repository.delete(egg.id()).await.expect("delete succeeds");
    assert_eq!(repository.find_by_id(egg.id()).await.expect("lookup"), None);
}

/// Run the [`EggVariableRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_egg_variable_contract(build: impl Fn() -> Arc<dyn EggVariableRepository>) {
    let repository = build();
    let egg_id = EggId::new();
    let variable = EggVariable::new(
        EggVariableId::new(),
        egg_id,
        crate::variable::VariableSpec {
            name: "Java Version".to_owned(),
            env_variable: "JAVA_VERSION".to_owned(),
            default_value: "21".to_owned(),
            ..crate::variable::VariableSpec::default()
        },
    )
    .expect("valid variable");

    repository.create(&variable).await.expect("create succeeds");
    assert_eq!(
        repository
            .find_by_id(egg_id, variable.id())
            .await
            .expect("lookup"),
        Some(variable.clone())
    );
    assert_eq!(
        repository
            .find_by_env(egg_id, "JAVA_VERSION")
            .await
            .expect("lookup"),
        Some(variable.clone())
    );
    assert_eq!(
        repository.list_by_egg(egg_id).await.expect("list"),
        vec![variable.clone()]
    );

    let mut spec = variable.to_spec();
    "17".clone_into(&mut spec.default_value);
    let updated = EggVariable::new(variable.id(), egg_id, spec).expect("valid update");
    repository.update(&updated).await.expect("update succeeds");
    assert_eq!(
        repository
            .find_by_id(egg_id, variable.id())
            .await
            .expect("lookup"),
        Some(updated)
    );

    let second = EggVariable::new(
        EggVariableId::new(),
        egg_id,
        crate::variable::VariableSpec {
            name: "Memory".to_owned(),
            env_variable: "JAVA_MEMORY".to_owned(),
            ..crate::variable::VariableSpec::default()
        },
    )
    .expect("valid variable");
    repository.create(&second).await.expect("create succeeds");
    repository
        .delete(egg_id, variable.id())
        .await
        .expect("delete succeeds");
    assert_eq!(
        repository.list_by_egg(egg_id).await.expect("list"),
        vec![second]
    );
    repository
        .delete_by_egg(egg_id)
        .await
        .expect("delete by egg succeeds");
    let remaining = repository.list_by_egg(egg_id).await.expect("list");
    assert_eq!(remaining, Vec::<EggVariable>::new());
}
