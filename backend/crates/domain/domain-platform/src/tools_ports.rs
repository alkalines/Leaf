//! Ports for `VirtAI` settings and VPS tools, with in-memory fakes.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};
use uuid::Uuid;

use crate::tools::{Container, FileEntry, InstalledApplication, SftpCredential};
use crate::workloads::{VirtAiOverride, VirtAiSettings};

/// The container store.
#[async_trait]
pub trait ContainerStore: Send + Sync {
    /// Store a new container.
    async fn create(&self, container: &Container) -> Result<(), DomainError>;
    /// Replace a container.
    async fn update(&self, container: &Container) -> Result<(), DomainError>;
    /// Every container on a server.
    async fn list_by_server(&self, server_id: ServerId) -> Result<Vec<Container>, DomainError>;
}

/// The file manager store.
#[async_trait]
pub trait FileStore: Send + Sync {
    /// Store a new file entry for a server, returning its row id.
    async fn create(&self, server_id: ServerId, entry: &FileEntry) -> Result<Uuid, DomainError>;
    /// Replace a file entry.
    async fn update(&self, id: Uuid, entry: &FileEntry) -> Result<(), DomainError>;
    /// Delete a file entry.
    async fn delete(&self, id: Uuid) -> Result<(), DomainError>;
    /// Every file entry for a server.
    async fn list_for_server(
        &self,
        server_id: ServerId,
    ) -> Result<Vec<(Uuid, FileEntry)>, DomainError>;
}

/// The SFTP credential store.
#[async_trait]
pub trait SftpCredentialStore: Send + Sync {
    /// Store or replace credentials.
    async fn save(&self, credential: &SftpCredential) -> Result<(), DomainError>;
    /// Find credentials for a user on a server.
    async fn find(
        &self,
        server_id: ServerId,
        user_id: UserId,
    ) -> Result<Option<SftpCredential>, DomainError>;
    /// Every credential whose generated username matches.
    async fn find_all_by_username(
        &self,
        username: &str,
    ) -> Result<Vec<SftpCredential>, DomainError>;
    /// Delete a user's credentials on a server, so they cannot log in again.
    async fn revoke_credential(
        &self,
        server_id: ServerId,
        user_id: UserId,
    ) -> Result<(), DomainError>;
}

/// The installed application store.
#[async_trait]
pub trait ApplicationStore: Send + Sync {
    /// Record an installed application.
    async fn create(&self, application: &InstalledApplication) -> Result<(), DomainError>;
    /// Every application on a server.
    async fn list_for_server(
        &self,
        server_id: ServerId,
    ) -> Result<Vec<InstalledApplication>, DomainError>;
}

/// The `VirtAI` settings store.
#[async_trait]
pub trait VirtAiStore: Send + Sync {
    /// Load the administrator settings.
    async fn load_settings(&self) -> Result<Option<VirtAiSettings>, DomainError>;
    /// Store the administrator settings.
    async fn save_settings(&self, settings: &VirtAiSettings) -> Result<(), DomainError>;
    /// Find a user's override.
    async fn find_override(&self, user_id: UserId) -> Result<Option<VirtAiOverride>, DomainError>;
    /// Store a user's override.
    async fn save_override(&self, settings: &VirtAiOverride) -> Result<(), DomainError>;
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// In-memory container storage.
#[derive(Debug, Default)]
pub struct InMemoryContainerStore {
    containers: Mutex<Vec<Container>>,
}

#[async_trait]
impl ContainerStore for InMemoryContainerStore {
    async fn create(&self, container: &Container) -> Result<(), DomainError> {
        lock(&self.containers).push(container.clone());
        Ok(())
    }

    async fn update(&self, container: &Container) -> Result<(), DomainError> {
        let mut containers = lock(&self.containers);
        let stored = containers
            .iter_mut()
            .find(|stored| stored.id() == container.id())
            .ok_or_else(|| DomainError::not_found("container"))?;
        *stored = container.clone();
        Ok(())
    }

    async fn list_by_server(&self, server_id: ServerId) -> Result<Vec<Container>, DomainError> {
        Ok(lock(&self.containers)
            .iter()
            .filter(|container| container.server_id() == server_id)
            .cloned()
            .collect())
    }
}

/// In-memory file storage.
#[derive(Debug, Default)]
pub struct InMemoryFileStore {
    files: Mutex<Vec<(Uuid, ServerId, FileEntry)>>,
}

#[async_trait]
impl FileStore for InMemoryFileStore {
    async fn create(&self, server_id: ServerId, entry: &FileEntry) -> Result<Uuid, DomainError> {
        let id = Uuid::now_v7();
        lock(&self.files).push((id, server_id, entry.clone()));
        Ok(id)
    }

    async fn update(&self, id: Uuid, entry: &FileEntry) -> Result<(), DomainError> {
        let mut files = lock(&self.files);
        let stored = files
            .iter_mut()
            .find(|(stored, _, _)| *stored == id)
            .ok_or_else(|| DomainError::not_found("file"))?;
        stored.2 = entry.clone();
        Ok(())
    }

    async fn delete(&self, id: Uuid) -> Result<(), DomainError> {
        lock(&self.files).retain(|(stored, _, _)| *stored != id);
        Ok(())
    }

    async fn list_for_server(
        &self,
        server_id: ServerId,
    ) -> Result<Vec<(Uuid, FileEntry)>, DomainError> {
        Ok(lock(&self.files)
            .iter()
            .filter(|(_, server, _)| *server == server_id)
            .map(|(id, _, entry)| (*id, entry.clone()))
            .collect())
    }
}

/// In-memory SFTP credential storage.
#[derive(Debug, Default)]
pub struct InMemorySftpCredentialStore {
    credentials: Mutex<Vec<SftpCredential>>,
}

#[async_trait]
impl SftpCredentialStore for InMemorySftpCredentialStore {
    async fn save(&self, credential: &SftpCredential) -> Result<(), DomainError> {
        let mut credentials = lock(&self.credentials);
        credentials.retain(|stored| {
            !(stored.server_id() == credential.server_id()
                && stored.user_id() == credential.user_id())
        });
        credentials.push(credential.clone());
        Ok(())
    }

    async fn find(
        &self,
        server_id: ServerId,
        user_id: UserId,
    ) -> Result<Option<SftpCredential>, DomainError> {
        Ok(lock(&self.credentials)
            .iter()
            .find(|stored| stored.server_id() == server_id && stored.user_id() == user_id)
            .cloned())
    }

    async fn find_all_by_username(
        &self,
        username: &str,
    ) -> Result<Vec<SftpCredential>, DomainError> {
        Ok(lock(&self.credentials)
            .iter()
            .filter(|stored| stored.username() == username)
            .cloned()
            .collect())
    }

    async fn revoke_credential(
        &self,
        server_id: ServerId,
        user_id: UserId,
    ) -> Result<(), DomainError> {
        lock(&self.credentials)
            .retain(|stored| !(stored.server_id() == server_id && stored.user_id() == user_id));
        Ok(())
    }
}

/// In-memory installed application storage.
#[derive(Debug, Default)]
pub struct InMemoryApplicationStore {
    applications: Mutex<Vec<InstalledApplication>>,
}

#[async_trait]
impl ApplicationStore for InMemoryApplicationStore {
    async fn create(&self, application: &InstalledApplication) -> Result<(), DomainError> {
        lock(&self.applications).push(application.clone());
        Ok(())
    }

    async fn list_for_server(
        &self,
        server_id: ServerId,
    ) -> Result<Vec<InstalledApplication>, DomainError> {
        Ok(lock(&self.applications)
            .iter()
            .filter(|application| application.server_id == server_id)
            .cloned()
            .collect())
    }
}

/// In-memory `VirtAI` storage.
#[derive(Debug, Default)]
pub struct InMemoryVirtAiStore {
    settings: Mutex<Option<VirtAiSettings>>,
    overrides: Mutex<Vec<VirtAiOverride>>,
}

#[async_trait]
impl VirtAiStore for InMemoryVirtAiStore {
    async fn load_settings(&self) -> Result<Option<VirtAiSettings>, DomainError> {
        Ok(lock(&self.settings).clone())
    }

    async fn save_settings(&self, settings: &VirtAiSettings) -> Result<(), DomainError> {
        *lock(&self.settings) = Some(settings.clone());
        Ok(())
    }

    async fn find_override(&self, user_id: UserId) -> Result<Option<VirtAiOverride>, DomainError> {
        Ok(lock(&self.overrides)
            .iter()
            .find(|stored| stored.user_id() == user_id)
            .cloned())
    }

    async fn save_override(&self, settings: &VirtAiOverride) -> Result<(), DomainError> {
        let mut overrides = lock(&self.overrides);
        overrides.retain(|stored| stored.user_id() != settings.user_id());
        overrides.push(settings.clone());
        Ok(())
    }
}

/// The shared in-memory stores a test harness can hold.
#[must_use]
pub fn in_memory_virtai_store() -> Arc<dyn VirtAiStore> {
    Arc::new(InMemoryVirtAiStore::default())
}
