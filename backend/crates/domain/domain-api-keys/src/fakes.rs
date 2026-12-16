//! In-memory doubles for the ports this crate owns, behind the `fakes` feature.

use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::ApiKeyId;

use crate::key::{ApiKey, KeyOwner};
use crate::repository::ApiKeyRepository;

/// A [`ApiKeyRepository`] that keeps keys in memory.
#[derive(Debug, Default)]
pub struct InMemoryApiKeyRepository {
    keys: Mutex<Vec<ApiKey>>,
}

impl InMemoryApiKeyRepository {
    fn lock(&self) -> MutexGuard<'_, Vec<ApiKey>> {
        self.keys.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl ApiKeyRepository for InMemoryApiKeyRepository {
    async fn create(&self, key: &ApiKey) -> Result<(), DomainError> {
        self.lock().push(key.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: ApiKeyId) -> Result<Option<ApiKey>, DomainError> {
        Ok(self.lock().iter().find(|key| key.id() == id).cloned())
    }

    async fn find_by_prefix(&self, prefix: &str) -> Result<Option<ApiKey>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .find(|key| key.prefix() == prefix)
            .cloned())
    }

    async fn update(&self, key: &ApiKey) -> Result<(), DomainError> {
        let mut keys = self.lock();
        let stored = keys
            .iter_mut()
            .find(|stored| stored.id() == key.id())
            .ok_or_else(|| DomainError::not_found("api key"))?;
        *stored = key.clone();
        Ok(())
    }

    async fn list(&self) -> Result<Vec<ApiKey>, DomainError> {
        Ok(self.lock().clone())
    }

    async fn list_by_owner(&self, owner: KeyOwner) -> Result<Vec<ApiKey>, DomainError> {
        Ok(self
            .lock()
            .iter()
            .filter(|key| key.owner() == owner)
            .cloned()
            .collect())
    }
}
