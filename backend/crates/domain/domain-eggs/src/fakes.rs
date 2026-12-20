//! In-memory doubles for the egg repository ports, behind the `fakes` feature.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{EggId, EggVariableId};

use crate::catalog::CachedCatalog;
use crate::egg::Egg;
use crate::ports::{
    EggCatalogCache, EggCatalogSource, EggRepository, EggUpdateSource, EggUsage,
    EggVariableRepository,
};
use crate::variable::EggVariable;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An [`EggRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryEggRepository {
    eggs: Mutex<Vec<Egg>>,
}

#[async_trait]
impl EggRepository for InMemoryEggRepository {
    async fn create(&self, egg: &Egg) -> Result<(), DomainError> {
        let mut eggs = lock(&self.eggs);
        if eggs.iter().any(|stored| stored.id() == egg.id()) {
            return Err(DomainError::conflict("egg already exists"));
        }
        if eggs
            .iter()
            .any(|stored| stored.identifier() == egg.identifier())
        {
            return Err(DomainError::conflict("egg identifier already exists"));
        }
        eggs.push(egg.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: EggId) -> Result<Option<Egg>, DomainError> {
        Ok(lock(&self.eggs).iter().find(|egg| egg.id() == id).cloned())
    }

    async fn find_by_identifier(&self, identifier: &str) -> Result<Option<Egg>, DomainError> {
        Ok(lock(&self.eggs)
            .iter()
            .find(|egg| egg.identifier() == identifier)
            .cloned())
    }

    async fn update(&self, egg: &Egg) -> Result<(), DomainError> {
        let mut eggs = lock(&self.eggs);
        let stored = eggs
            .iter_mut()
            .find(|stored| stored.id() == egg.id())
            .ok_or_else(|| DomainError::not_found("egg"))?;
        *stored = egg.clone();
        Ok(())
    }

    async fn delete(&self, id: EggId) -> Result<(), DomainError> {
        lock(&self.eggs).retain(|egg| egg.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Egg>, DomainError> {
        Ok(lock(&self.eggs).clone())
    }
}

/// An [`EggVariableRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryEggVariableRepository {
    variables: Mutex<Vec<EggVariable>>,
}

#[async_trait]
impl EggVariableRepository for InMemoryEggVariableRepository {
    async fn create(&self, variable: &EggVariable) -> Result<(), DomainError> {
        let mut variables = lock(&self.variables);
        if variables.iter().any(|stored| stored.id() == variable.id()) {
            return Err(DomainError::conflict("variable already exists"));
        }
        variables.push(variable.clone());
        Ok(())
    }

    async fn find_by_id(
        &self,
        egg_id: EggId,
        id: EggVariableId,
    ) -> Result<Option<EggVariable>, DomainError> {
        Ok(lock(&self.variables)
            .iter()
            .find(|variable| variable.egg_id() == egg_id && variable.id() == id)
            .cloned())
    }

    async fn find_by_env(
        &self,
        egg_id: EggId,
        env_variable: &str,
    ) -> Result<Option<EggVariable>, DomainError> {
        Ok(lock(&self.variables)
            .iter()
            .find(|variable| variable.egg_id() == egg_id && variable.env_variable() == env_variable)
            .cloned())
    }

    async fn update(&self, variable: &EggVariable) -> Result<(), DomainError> {
        let mut variables = lock(&self.variables);
        let stored = variables
            .iter_mut()
            .find(|stored| stored.egg_id() == variable.egg_id() && stored.id() == variable.id())
            .ok_or_else(|| DomainError::not_found("variable"))?;
        *stored = variable.clone();
        Ok(())
    }

    async fn delete(&self, egg_id: EggId, id: EggVariableId) -> Result<(), DomainError> {
        lock(&self.variables)
            .retain(|variable| !(variable.egg_id() == egg_id && variable.id() == id));
        Ok(())
    }

    async fn delete_by_egg(&self, egg_id: EggId) -> Result<(), DomainError> {
        lock(&self.variables).retain(|variable| variable.egg_id() != egg_id);
        Ok(())
    }

    async fn list_by_egg(&self, egg_id: EggId) -> Result<Vec<EggVariable>, DomainError> {
        Ok(lock(&self.variables)
            .iter()
            .filter(|variable| variable.egg_id() == egg_id)
            .cloned()
            .collect())
    }
}

/// An [`EggUsage`] double whose server counts a test sets directly.
#[derive(Debug, Default)]
pub struct InMemoryEggUsage {
    counts: Mutex<HashMap<EggId, u64>>,
}

impl InMemoryEggUsage {
    /// Record how many servers use an egg.
    pub fn set_servers(&self, egg_id: EggId, count: u64) {
        lock(&self.counts).insert(egg_id, count);
    }
}

#[async_trait]
impl EggUsage for InMemoryEggUsage {
    async fn servers_using(&self, egg_id: EggId) -> Result<u64, DomainError> {
        Ok(lock(&self.counts).get(&egg_id).copied().unwrap_or(0))
    }
}

/// An [`EggCatalogSource`] double whose index and documents a test sets.
#[derive(Debug, Default)]
pub struct FakeEggCatalogSource {
    state: Mutex<CatalogSourceState>,
}

#[derive(Debug, Default)]
struct CatalogSourceState {
    index: Option<Result<String, DomainError>>,
    indexes: HashMap<String, Result<String, DomainError>>,
    documents: HashMap<String, Result<String, DomainError>>,
    repositories: HashMap<String, Result<Vec<crate::catalog::RepositoryDocument>, DomainError>>,
}

impl FakeEggCatalogSource {
    /// Serve this catalog index document.
    pub fn set_index(&self, document: impl Into<String>) {
        lock(&self.state).index = Some(Ok(document.into()));
    }

    /// Fail the catalog index fetch with this error.
    pub fn set_index_error(&self, error: DomainError) {
        lock(&self.state).index = Some(Err(error));
    }

    /// Serve this index document for a specific repository URL.
    pub fn set_index_at(&self, url: &str, document: impl Into<String>) {
        lock(&self.state)
            .indexes
            .insert(url.to_owned(), Ok(document.into()));
    }

    /// Fail the index fetch for a specific repository URL.
    pub fn set_index_error_at(&self, url: &str, error: DomainError) {
        lock(&self.state).indexes.insert(url.to_owned(), Err(error));
    }

    /// Serve this document for a URL.
    pub fn set_document(&self, url: &str, document: impl Into<String>) {
        lock(&self.state)
            .documents
            .insert(url.to_owned(), Ok(document.into()));
    }

    /// Fail the document fetch for a URL with this error.
    pub fn set_document_error(&self, url: &str, error: DomainError) {
        lock(&self.state)
            .documents
            .insert(url.to_owned(), Err(error));
    }

    /// Serve these candidate documents for a repository URL.
    pub fn set_repository_documents(
        &self,
        url: &str,
        documents: Vec<crate::catalog::RepositoryDocument>,
    ) {
        lock(&self.state)
            .repositories
            .insert(url.to_owned(), Ok(documents));
    }

    /// Fail the repository crawl for a URL with this error.
    pub fn set_repository_error(&self, url: &str, error: DomainError) {
        lock(&self.state)
            .repositories
            .insert(url.to_owned(), Err(error));
    }
}
/// An [`EggUpdateSource`] whose advertised versions tests set directly.
#[derive(Debug, Default)]
pub struct InMemoryEggUpdateSource {
    versions: Mutex<BTreeMap<String, String>>,
}

impl InMemoryEggUpdateSource {
    /// Advertise `version` at `url`.
    pub fn advertise(&self, url: &str, version: &str) {
        lock(&self.versions).insert(url.to_owned(), version.to_owned());
    }
}

#[async_trait]
impl EggCatalogSource for FakeEggCatalogSource {
    async fn fetch_index(&self) -> Result<String, DomainError> {
        match &lock(&self.state).index {
            Some(result) => result.clone(),
            None => Err(DomainError::unavailable("egg catalog")),
        }
    }

    async fn fetch_index_from(&self, url: &str) -> Result<String, DomainError> {
        let state = lock(&self.state);
        if let Some(result) = state.indexes.get(url) {
            return result.clone();
        }
        match &state.index {
            Some(result) => result.clone(),
            None => Err(DomainError::unavailable("egg catalog")),
        }
    }

    async fn fetch_document(&self, url: &str) -> Result<String, DomainError> {
        match lock(&self.state).documents.get(url) {
            Some(result) => result.clone(),
            None => Err(DomainError::unavailable(format!("egg document {url}"))),
        }
    }

    async fn fetch_repository_documents(
        &self,
        url: &str,
    ) -> Result<Vec<crate::catalog::RepositoryDocument>, DomainError> {
        match lock(&self.state).repositories.get(url) {
            Some(result) => result.clone(),
            None => Err(DomainError::unavailable(format!("egg repository {url}"))),
        }
    }
}

/// An [`EggCatalogCache`] that keeps the last catalog in memory.
#[derive(Debug, Default)]
pub struct InMemoryEggCatalogCache {
    catalog: Mutex<Option<CachedCatalog>>,
}

impl InMemoryEggCatalogCache {
    /// The cached catalog, when one was stored.
    #[must_use]
    pub fn snapshot(&self) -> Option<CachedCatalog> {
        lock(&self.catalog).clone()
    }
}

#[async_trait]
impl EggCatalogCache for InMemoryEggCatalogCache {
    async fn load(&self) -> Result<Option<CachedCatalog>, DomainError> {
        Ok(lock(&self.catalog).clone())
    }

    async fn store(&self, catalog: &CachedCatalog) -> Result<(), DomainError> {
        *lock(&self.catalog) = Some(catalog.clone());
        Ok(())
    }
}
#[async_trait]
impl EggUpdateSource for InMemoryEggUpdateSource {
    async fn latest_version(&self, url: &str) -> Result<Option<String>, DomainError> {
        Ok(lock(&self.versions).get(url).cloned())
    }
}
