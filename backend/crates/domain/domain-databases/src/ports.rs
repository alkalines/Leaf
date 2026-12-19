//! Repository ports, the [`DatabaseHost`] remote adapter port, and their
//! contract suites.

use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};

use crate::database::ServerDatabase;
use crate::host::DatabaseHost as HostRecord;
use crate::ids::{DatabaseHostId, ServerDatabaseId};

/// Storage for [`DatabaseHost`](HostRecord) records.
#[async_trait]
pub trait DatabaseHostRepository: Send + Sync {
    /// Store a new host.
    async fn create(&self, host: &HostRecord) -> Result<(), DomainError>;

    /// Find a host by identifier.
    async fn find_by_id(&self, id: DatabaseHostId) -> Result<Option<HostRecord>, DomainError>;

    /// Replace the stored record of an existing host.
    async fn update(&self, host: &HostRecord) -> Result<(), DomainError>;

    /// Remove a host.
    async fn delete(&self, id: DatabaseHostId) -> Result<(), DomainError>;

    /// Every host.
    async fn list(&self) -> Result<Vec<HostRecord>, DomainError>;
}

/// Storage for [`ServerDatabase`] records.
#[async_trait]
pub trait ServerDatabaseRepository: Send + Sync {
    /// Store a new database record.
    async fn create(&self, database: &ServerDatabase) -> Result<(), DomainError>;

    /// Find a database by identifier.
    async fn find_by_id(&self, id: ServerDatabaseId)
    -> Result<Option<ServerDatabase>, DomainError>;

    /// Replace the stored record of an existing database.
    async fn update(&self, database: &ServerDatabase) -> Result<(), DomainError>;

    /// Remove a database record.
    async fn delete(&self, id: ServerDatabaseId) -> Result<(), DomainError>;

    /// Every database of a server.
    async fn list_by_server(&self, server_id: ServerId)
    -> Result<Vec<ServerDatabase>, DomainError>;

    /// Every database on a host.
    async fn list_by_host(
        &self,
        host_id: DatabaseHostId,
    ) -> Result<Vec<ServerDatabase>, DomainError>;
}

/// The remote MySQL or MariaDB host the panel runs DDL against.
///
/// The panel owns the panel-side records; this port performs the remote
/// database, user, grant, password, and limit changes. Implementations quote
/// every identifier and literal, and must leave an existing account usable
/// when a password rotation fails.
#[async_trait]
pub trait DatabaseHost: Send + Sync {
    /// Create the database on the host.
    ///
    /// # Errors
    ///
    /// Returns the adapter's own failure.
    async fn create_database(
        &self,
        host: &HostRecord,
        admin_password: &str,
        database: &str,
    ) -> Result<(), DomainError>;

    /// Create the user with its initial password.
    ///
    /// # Errors
    ///
    /// Returns the adapter's own failure.
    async fn create_user(
        &self,
        host: &HostRecord,
        admin_password: &str,
        username: &str,
        remote: &str,
        password: &str,
    ) -> Result<(), DomainError>;

    /// Apply the connection limit to the user.
    ///
    /// # Errors
    ///
    /// Returns the adapter's own failure.
    async fn set_connection_limit(
        &self,
        host: &HostRecord,
        admin_password: &str,
        username: &str,
        remote: &str,
        max_connections: Option<u32>,
    ) -> Result<(), DomainError>;

    /// Grant the user full privileges on the database.
    ///
    /// # Errors
    ///
    /// Returns the adapter's own failure.
    async fn grant(
        &self,
        host: &HostRecord,
        admin_password: &str,
        database: &str,
        username: &str,
        remote: &str,
    ) -> Result<(), DomainError>;

    /// Change the user's password in one statement, leaving the old password
    /// in place when the change fails.
    ///
    /// # Errors
    ///
    /// Returns the adapter's own failure.
    async fn rotate_password(
        &self,
        host: &HostRecord,
        admin_password: &str,
        username: &str,
        remote: &str,
        new_password: &str,
    ) -> Result<(), DomainError>;

    /// Drop the database when it exists.
    ///
    /// # Errors
    ///
    /// Returns the adapter's own failure.
    async fn drop_database(
        &self,
        host: &HostRecord,
        admin_password: &str,
        database: &str,
    ) -> Result<(), DomainError>;

    /// Drop the user when it exists.
    ///
    /// # Errors
    ///
    /// Returns the adapter's own failure.
    async fn drop_user(
        &self,
        host: &HostRecord,
        admin_password: &str,
        username: &str,
        remote: &str,
    ) -> Result<(), DomainError>;

    /// Dump the database into a SQL archive.
    ///
    /// # Errors
    ///
    /// Returns the adapter's own failure.
    async fn dump_database(
        &self,
        host: &HostRecord,
        admin_password: &str,
        database: &str,
    ) -> Result<Vec<u8>, DomainError>;
}

/// Run the [`DatabaseHostRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_database_host_contract(build: impl Fn() -> Arc<dyn DatabaseHostRepository>) {
    let repository = build();
    let node = NodeId::new();
    let host = HostRecord::new(
        DatabaseHostId::new(),
        "primary".to_owned(),
        "db.internal".to_owned(),
        3306,
        "root".to_owned(),
        "ciphertext".to_owned(),
        10,
        vec![node],
    )
    .expect("valid host");
    repository.create(&host).await.expect("create succeeds");
    assert_eq!(
        repository.find_by_id(host.id()).await.expect("lookup"),
        Some(host.clone())
    );

    let mut updated = host.clone();
    updated.set_max_databases(20);
    updated.set_nodes(Vec::new());
    repository.update(&updated).await.expect("update succeeds");
    assert_eq!(repository.list().await.expect("list"), vec![updated]);

    repository.delete(host.id()).await.expect("delete succeeds");
    assert_eq!(
        repository.find_by_id(host.id()).await.expect("lookup"),
        None
    );
}

/// Run the [`ServerDatabaseRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_server_database_contract(build: impl Fn() -> Arc<dyn ServerDatabaseRepository>) {
    let repository = build();
    let server_id = ServerId::new();
    let host_id = DatabaseHostId::new();
    let database = ServerDatabase::new(
        ServerDatabaseId::new(),
        server_id,
        host_id,
        "abc12345_app".to_owned(),
        "abc12345_app".to_owned(),
        "ciphertext".to_owned(),
        "%".to_owned(),
        Some(50),
    )
    .expect("valid database");
    repository.create(&database).await.expect("create succeeds");
    assert_eq!(
        repository.find_by_id(database.id()).await.expect("lookup"),
        Some(database.clone())
    );
    assert_eq!(
        repository
            .list_by_server(server_id)
            .await
            .expect("list by server"),
        vec![database.clone()]
    );
    assert_eq!(
        repository
            .list_by_host(host_id)
            .await
            .expect("list by host"),
        vec![database.clone()]
    );

    let mut updated = database.clone();
    updated
        .set_password_ciphertext("rotated".to_owned())
        .expect("non-blank");
    repository.update(&updated).await.expect("update succeeds");
    assert_eq!(
        repository.list_by_server(server_id).await.expect("list"),
        vec![updated]
    );

    repository
        .delete(database.id())
        .await
        .expect("delete succeeds");
    assert_eq!(
        repository.find_by_id(database.id()).await.expect("lookup"),
        None
    );
}
