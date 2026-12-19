//! In-memory doubles for the database ports, behind the `fakes` feature.

use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::ServerId;

use crate::database::ServerDatabase;
use crate::host::DatabaseHost as HostRecord;
use crate::ids::{DatabaseHostId, ServerDatabaseId};
use crate::ports::{DatabaseHost, DatabaseHostRepository, ServerDatabaseRepository};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A [`DatabaseHostRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryDatabaseHostRepository {
    hosts: Mutex<Vec<HostRecord>>,
}

#[async_trait]
impl DatabaseHostRepository for InMemoryDatabaseHostRepository {
    async fn create(&self, host: &HostRecord) -> Result<(), DomainError> {
        let mut hosts = lock(&self.hosts);
        if hosts.iter().any(|stored| stored.id() == host.id()) {
            return Err(DomainError::conflict("database host already exists"));
        }
        hosts.push(host.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: DatabaseHostId) -> Result<Option<HostRecord>, DomainError> {
        Ok(lock(&self.hosts)
            .iter()
            .find(|host| host.id() == id)
            .cloned())
    }

    async fn update(&self, host: &HostRecord) -> Result<(), DomainError> {
        let mut hosts = lock(&self.hosts);
        let stored = hosts
            .iter_mut()
            .find(|stored| stored.id() == host.id())
            .ok_or_else(|| DomainError::not_found("database host"))?;
        *stored = host.clone();
        Ok(())
    }

    async fn delete(&self, id: DatabaseHostId) -> Result<(), DomainError> {
        lock(&self.hosts).retain(|host| host.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<HostRecord>, DomainError> {
        Ok(lock(&self.hosts).clone())
    }
}

/// A [`ServerDatabaseRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryServerDatabaseRepository {
    databases: Mutex<Vec<ServerDatabase>>,
}

#[async_trait]
impl ServerDatabaseRepository for InMemoryServerDatabaseRepository {
    async fn create(&self, database: &ServerDatabase) -> Result<(), DomainError> {
        let mut databases = lock(&self.databases);
        if databases.iter().any(|stored| stored.id() == database.id()) {
            return Err(DomainError::conflict("database already exists"));
        }
        databases.push(database.clone());
        Ok(())
    }

    async fn find_by_id(
        &self,
        id: ServerDatabaseId,
    ) -> Result<Option<ServerDatabase>, DomainError> {
        Ok(lock(&self.databases)
            .iter()
            .find(|database| database.id() == id)
            .cloned())
    }

    async fn update(&self, database: &ServerDatabase) -> Result<(), DomainError> {
        let mut databases = lock(&self.databases);
        let stored = databases
            .iter_mut()
            .find(|stored| stored.id() == database.id())
            .ok_or_else(|| DomainError::not_found("database"))?;
        *stored = database.clone();
        Ok(())
    }

    async fn delete(&self, id: ServerDatabaseId) -> Result<(), DomainError> {
        lock(&self.databases).retain(|database| database.id() != id);
        Ok(())
    }

    async fn list_by_server(
        &self,
        server_id: ServerId,
    ) -> Result<Vec<ServerDatabase>, DomainError> {
        Ok(lock(&self.databases)
            .iter()
            .filter(|database| database.server_id() == server_id)
            .cloned()
            .collect())
    }

    async fn list_by_host(
        &self,
        host_id: DatabaseHostId,
    ) -> Result<Vec<ServerDatabase>, DomainError> {
        Ok(lock(&self.databases)
            .iter()
            .filter(|database| database.host_id() == host_id)
            .cloned()
            .collect())
    }
}

/// One user the fake remote host remembers.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FakeUser {
    host_id: DatabaseHostId,
    username: String,
    remote: String,
    password: String,
    max_connections: Option<u32>,
}

/// The in-memory state behind [`FakeDatabaseHost`].
#[derive(Debug, Default)]
struct HostStore {
    databases: Vec<(DatabaseHostId, String)>,
    users: Vec<FakeUser>,
    calls: Vec<String>,
    rotation_failure: Option<String>,
}

/// A [`DatabaseHost`] port double that records the remote objects in memory.
#[derive(Debug, Default)]
pub struct FakeDatabaseHost {
    store: Mutex<HostStore>,
}

impl FakeDatabaseHost {
    /// Make every password rotation fail with `reason`, leaving the old
    /// password in place; `None` clears the failure.
    pub fn fail_rotations(&self, reason: Option<String>) {
        lock(&self.store).rotation_failure = reason;
    }

    /// Whether the database exists on the fake host.
    #[must_use]
    pub fn database_exists(&self, host_id: DatabaseHostId, name: &str) -> bool {
        lock(&self.store)
            .databases
            .iter()
            .any(|(stored_host, stored_name)| *stored_host == host_id && stored_name == name)
    }

    /// The current password of a user, when it exists.
    #[must_use]
    pub fn user_password(&self, host_id: DatabaseHostId, username: &str) -> Option<String> {
        lock(&self.store)
            .users
            .iter()
            .find(|user| user.host_id == host_id && user.username == username)
            .map(|user| user.password.clone())
    }

    /// Whether the user exists on the fake host.
    #[must_use]
    pub fn user_exists(&self, host_id: DatabaseHostId, username: &str) -> bool {
        lock(&self.store)
            .users
            .iter()
            .any(|user| user.host_id == host_id && user.username == username)
    }

    /// The connection limit stored for a user.
    #[must_use]
    pub fn user_max_connections(
        &self,
        host_id: DatabaseHostId,
        username: &str,
    ) -> Option<Option<u32>> {
        lock(&self.store)
            .users
            .iter()
            .find(|user| user.host_id == host_id && user.username == username)
            .map(|user| user.max_connections)
    }

    /// Every port call recorded, for asserting that nothing reached the host.
    #[must_use]
    pub fn calls(&self) -> Vec<String> {
        lock(&self.store).calls.clone()
    }

    /// How many databases the fake host holds.
    #[must_use]
    pub fn database_count(&self, host_id: DatabaseHostId) -> usize {
        lock(&self.store)
            .databases
            .iter()
            .filter(|(stored_host, _)| *stored_host == host_id)
            .count()
    }

    fn record_call(&self, call: impl Into<String>) {
        lock(&self.store).calls.push(call.into());
    }
}

#[async_trait]
impl DatabaseHost for FakeDatabaseHost {
    async fn create_database(
        &self,
        host: &HostRecord,
        _admin_password: &str,
        database: &str,
    ) -> Result<(), DomainError> {
        self.record_call(format!("create_database:{database}"));
        lock(&self.store)
            .databases
            .push((host.id(), database.to_owned()));
        Ok(())
    }

    async fn create_user(
        &self,
        host: &HostRecord,
        _admin_password: &str,
        username: &str,
        remote: &str,
        password: &str,
    ) -> Result<(), DomainError> {
        self.record_call(format!("create_user:{username}"));
        lock(&self.store).users.push(FakeUser {
            host_id: host.id(),
            username: username.to_owned(),
            remote: remote.to_owned(),
            password: password.to_owned(),
            max_connections: None,
        });
        Ok(())
    }

    async fn set_connection_limit(
        &self,
        host: &HostRecord,
        _admin_password: &str,
        username: &str,
        _remote: &str,
        max_connections: Option<u32>,
    ) -> Result<(), DomainError> {
        self.record_call(format!("set_connection_limit:{username}"));
        let mut store = lock(&self.store);
        let user = store
            .users
            .iter_mut()
            .find(|user| user.host_id == host.id() && user.username == username)
            .ok_or_else(|| DomainError::not_found("database user"))?;
        user.max_connections = max_connections;
        Ok(())
    }

    async fn grant(
        &self,
        host: &HostRecord,
        _admin_password: &str,
        database: &str,
        username: &str,
        _remote: &str,
    ) -> Result<(), DomainError> {
        self.record_call(format!("grant:{database}:{username}"));
        let _ = host;
        Ok(())
    }

    async fn rotate_password(
        &self,
        host: &HostRecord,
        _admin_password: &str,
        username: &str,
        _remote: &str,
        new_password: &str,
    ) -> Result<(), DomainError> {
        self.record_call(format!("rotate_password:{username}"));
        let mut store = lock(&self.store);
        if let Some(reason) = store.rotation_failure.clone() {
            return Err(DomainError::unavailable(reason));
        }
        let user = store
            .users
            .iter_mut()
            .find(|user| user.host_id == host.id() && user.username == username)
            .ok_or_else(|| DomainError::not_found("database user"))?;
        new_password.clone_into(&mut user.password);
        Ok(())
    }

    async fn drop_database(
        &self,
        host: &HostRecord,
        _admin_password: &str,
        database: &str,
    ) -> Result<(), DomainError> {
        self.record_call(format!("drop_database:{database}"));
        lock(&self.store)
            .databases
            .retain(|(stored_host, stored_name)| {
                !(*stored_host == host.id() && stored_name == database)
            });
        Ok(())
    }

    async fn drop_user(
        &self,
        host: &HostRecord,
        _admin_password: &str,
        username: &str,
        _remote: &str,
    ) -> Result<(), DomainError> {
        self.record_call(format!("drop_user:{username}"));
        lock(&self.store)
            .users
            .retain(|user| !(user.host_id == host.id() && user.username == username));
        Ok(())
    }

    async fn dump_database(
        &self,
        _host: &HostRecord,
        _admin_password: &str,
        database: &str,
    ) -> Result<Vec<u8>, DomainError> {
        self.record_call(format!("dump_database:{database}"));
        Ok(format!("-- dump of {database}\n").into_bytes())
    }
}
