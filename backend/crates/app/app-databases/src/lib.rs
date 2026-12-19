//! `DatabaseService`: database hosts and server database provisioning,
//! listing, password rotation, and deletion.

use std::collections::BTreeSet;
use std::sync::Arc;

use domain_audit::{
    AuditContext, AuditEvent, AuditOutcome, AuditSink, AuditSubject, field_changes,
};
use domain_databases::host::DatabaseHost;
use domain_databases::ids::{DatabaseHostId, ServerDatabaseId};
use domain_databases::naming::{prefixed_identifier, validate_database_name, validate_remote};
use domain_databases::ports::DatabaseHost as DatabaseHostPort;
use domain_databases::{DatabaseHostRepository, ServerDatabase, ServerDatabaseRepository};
use domain_servers::{Server, ServerRepository};
use leaf_kernel::archive::BackupArchiveStore;
use leaf_kernel::cipher::SecretCipher;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ApiKeyId, NodeId, ServerId, UserId};
use rand::RngExt;
use rand::distr::{Alphanumeric, SampleString};

/// What an administrator supplies to register a database host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewDatabaseHost {
    /// The display name.
    pub name: String,
    /// The host name or address.
    pub hostname: String,
    /// The TCP port.
    pub port: u16,
    /// The administrator user name.
    pub username: String,
    /// The plaintext administrator password, encrypted before storage.
    pub password: String,
    /// The maximum database count; zero means unlimited.
    pub max_databases: u32,
    /// The nodes associated with the host; empty makes it global.
    pub nodes: Vec<NodeId>,
}

/// What an administrator changes about a database host.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpdateDatabaseHost {
    /// A new display name.
    pub name: Option<String>,
    /// A new host name or address.
    pub hostname: Option<String>,
    /// A new TCP port.
    pub port: Option<u16>,
    /// A new administrator user name.
    pub username: Option<String>,
    /// A new plaintext password to encrypt; absent keeps the stored one.
    pub password: Option<String>,
    /// A new maximum database count.
    pub max_databases: Option<u32>,
    /// Replacement node associations.
    pub nodes: Option<Vec<NodeId>>,
}

/// A host together with the count and fullness derived from its databases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostSummary {
    /// The host record, with its encrypted credentials.
    pub host: DatabaseHost,
    /// How many databases currently live on the host.
    pub database_count: u32,
    /// Whether the host reached its maximum database count.
    pub full: bool,
}

/// What a caller supplies to create a server database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewServerDatabase {
    /// The host to provision on; absent selects a linked host.
    pub host_id: Option<DatabaseHostId>,
    /// The user-supplied name, without the server prefix; absent generates a
    /// name when random host selection is enabled.
    pub name: Option<String>,
    /// The remote access pattern.
    pub remote: String,
    /// The connection limit, when set.
    pub max_connections: Option<u32>,
}

/// A server database together with its decrypted password, when revealed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatabaseWithPassword {
    /// The database record, with its encrypted password.
    pub database: ServerDatabase,
    /// The plaintext password when the caller may see it.
    pub password: Option<String>,
}

/// A server database dump written to an archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatabaseBackup {
    /// The database that was dumped.
    pub database_id: ServerDatabaseId,
    /// Where the archive was written.
    pub location: String,
    /// The archive size in bytes.
    pub size_bytes: u64,
}

/// Database host administration and server database use cases.
pub struct DatabaseService {
    hosts: Arc<dyn DatabaseHostRepository>,
    databases: Arc<dyn ServerDatabaseRepository>,
    port: Arc<dyn DatabaseHostPort>,
    servers: Arc<dyn ServerRepository>,
    cipher: Arc<dyn SecretCipher>,
    audit: Arc<dyn AuditSink>,
    archive: Option<Arc<dyn BackupArchiveStore>>,
}

impl DatabaseService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        hosts: Arc<dyn DatabaseHostRepository>,
        databases: Arc<dyn ServerDatabaseRepository>,
        port: Arc<dyn DatabaseHostPort>,
        servers: Arc<dyn ServerRepository>,
        cipher: Arc<dyn SecretCipher>,
        audit: Arc<dyn AuditSink>,
    ) -> Self {
        Self {
            hosts,
            databases,
            port,
            servers,
            cipher,
            audit,
            archive: None,
        }
    }

    /// Attach the store that writes database backup archives.
    #[must_use]
    pub fn with_archive_store(mut self, archive: Arc<dyn BackupArchiveStore>) -> Self {
        self.archive = Some(archive);
        self
    }

    // --- Host administration -------------------------------------------------

    /// Register a database host, encrypting its administrator password.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when a node-restricted administrator
    /// names a node outside their scope, and [`DomainError::Validation`] when
    /// a field is malformed.
    pub async fn create_host(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        new: NewDatabaseHost,
        allowed_nodes: Option<&BTreeSet<NodeId>>,
    ) -> Result<HostSummary, DomainError> {
        check_nodes_allowed(&new.nodes, allowed_nodes)?;
        if new.password.trim().is_empty() {
            return Err(DomainError::validation("password", "blank"));
        }
        let ciphertext = self.cipher.encrypt(&new.password)?;
        let host = DatabaseHost::new(
            DatabaseHostId::new(),
            new.name,
            new.hostname,
            new.port,
            new.username,
            ciphertext,
            new.max_databases,
            new.nodes,
        )?;
        self.hosts.create(&host).await?;
        self.record_admin_activity(
            actor,
            access_token,
            AuditEvent::AdminDatabaseHostCreated,
            serde_json::json!({
                "host": host.id().to_string(),
                "name": host.name(),
            }),
        )
        .await?;
        Ok(HostSummary {
            host,
            database_count: 0,
            full: false,
        })
    }

    /// List the hosts an administrator may see.
    ///
    /// A node-restricted administrator sees hosts associated with their nodes
    /// and global hosts.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_hosts(
        &self,
        allowed_nodes: Option<&BTreeSet<NodeId>>,
    ) -> Result<Vec<HostSummary>, DomainError> {
        let mut summaries = Vec::new();
        for host in self.hosts.list().await? {
            if host.is_visible_to(allowed_nodes) {
                summaries.push(self.summary(host).await?);
            }
        }
        Ok(summaries)
    }

    /// Load one host the administrator may see.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the host does not exist or is
    /// outside a node-restricted administrator's scope.
    pub async fn host(
        &self,
        id: DatabaseHostId,
        allowed_nodes: Option<&BTreeSet<NodeId>>,
    ) -> Result<HostSummary, DomainError> {
        let host = self.visible_host(id, allowed_nodes).await?;
        self.summary(host).await
    }

    /// Change a database host, re-encrypting the password when supplied.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the host is invisible,
    /// [`DomainError::Forbidden`] when a restricted administrator names an
    /// inaccessible node, and [`DomainError::Validation`] for malformed fields.
    pub async fn update_host(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        id: DatabaseHostId,
        update: UpdateDatabaseHost,
        allowed_nodes: Option<&BTreeSet<NodeId>>,
    ) -> Result<HostSummary, DomainError> {
        let mut host = self.visible_host(id, allowed_nodes).await?;
        let before = database_host_audit_json(&host);
        if let Some(name) = update.name {
            host.set_name(name)?;
        }
        if let Some(hostname) = update.hostname {
            host.set_hostname(hostname)?;
        }
        if let Some(port) = update.port {
            host.set_port(port)?;
        }
        if let Some(username) = update.username {
            host.set_admin_username(username)?;
        }
        if let Some(password) = update.password {
            if password.trim().is_empty() {
                return Err(DomainError::validation("password", "blank"));
            }
            let ciphertext = self.cipher.encrypt(&password)?;
            host.set_password_ciphertext(ciphertext)?;
        }
        if let Some(max_databases) = update.max_databases {
            host.set_max_databases(max_databases);
        }
        if let Some(nodes) = update.nodes {
            check_nodes_allowed(&nodes, allowed_nodes)?;
            host.set_nodes(nodes);
        }
        self.hosts.update(&host).await?;
        let after = database_host_audit_json(&host);
        let changes = field_changes(&before, &after);
        if !changes.is_empty() {
            let draft = Self::admin_context(actor, access_token)
                .draft(AuditEvent::AdminDatabaseHostUpdated, jiff::Timestamp::now())
                .with_outcome(AuditOutcome::Success)
                .with_subject(AuditSubject::user(actor, None))
                .with_changes(changes)
                .with_properties(serde_json::json!({
                    "host": host.id().to_string(),
                    "name": host.name(),
                }));
            self.audit.append(&draft).await?;
        }
        self.summary(host).await
    }

    /// Remove a database host that holds no databases.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the host is invisible and
    /// [`DomainError::Conflict`] when databases still live on it.
    pub async fn delete_host(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        id: DatabaseHostId,
        allowed_nodes: Option<&BTreeSet<NodeId>>,
    ) -> Result<(), DomainError> {
        let host = self.visible_host(id, allowed_nodes).await?;
        if !self.databases.list_by_host(host.id()).await?.is_empty() {
            return Err(DomainError::conflict("database host still holds databases"));
        }
        self.hosts.delete(host.id()).await?;
        self.record_admin_activity(
            actor,
            access_token,
            AuditEvent::AdminDatabaseHostDeleted,
            serde_json::json!({ "host": host.id().to_string() }),
        )
        .await
    }

    fn admin_context(actor: UserId, access_token: Option<ApiKeyId>) -> AuditContext {
        match access_token {
            Some(token) => AuditContext::from_actor(domain_audit::Actor::user_with_token(
                actor,
                actor.to_string(),
                None,
                token,
            )),
            None => AuditContext::user(actor),
        }
    }

    async fn record_admin_activity(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        event: AuditEvent,
        properties: serde_json::Value,
    ) -> Result<(), DomainError> {
        let draft = Self::admin_context(actor, access_token)
            .draft(event, jiff::Timestamp::now())
            .with_outcome(AuditOutcome::Success)
            .with_subject(AuditSubject::user(actor, None))
            .with_properties(properties);
        self.audit.append(&draft).await?;
        Ok(())
    }

    // --- Server databases ----------------------------------------------------

    /// Provision a database, user, and grant on a host linked to the server's
    /// node, within the server and host limits.
    ///
    /// The requested name and the remote pattern are validated before any
    /// remote call, so a rejected request never reaches the host. When
    /// `allow_random` is set, an omitted host is chosen from the linked and
    /// global hosts that still have room, and an omitted name is generated
    /// from the server prefix. Without random selection the name is required
    /// and an omitted host resolves to the linked host with the lowest id.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an invalid or missing name or
    /// an invalid remote, [`DomainError::NotFound`] for an unknown server or
    /// host, [`DomainError::Conflict`] when a limit is reached or no usable
    /// host is available, and the port's failure when provisioning fails.
    pub async fn create_database(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        server_id: ServerId,
        request: NewServerDatabase,
        allow_random: bool,
    ) -> Result<DatabaseWithPassword, DomainError> {
        if let Some(name) = &request.name {
            validate_database_name(name)?;
        } else if !allow_random {
            return Err(DomainError::validation("name", "required"));
        }
        validate_remote(&request.remote)?;

        let server = self
            .servers
            .find_by_id(server_id)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;

        let existing = self.databases.list_by_server(server_id).await?;
        let limit = server.feature_limits().databases();
        let count = u32::try_from(existing.len()).unwrap_or(u32::MAX);
        if limit == 0 || count >= limit {
            return Err(DomainError::conflict("server database limit reached"));
        }

        let host = self
            .select_host(&server, request.host_id, allow_random)
            .await?;
        let host_count =
            u32::try_from(self.databases.list_by_host(host.id()).await?.len()).unwrap_or(u32::MAX);
        if host.is_full(host_count) {
            return Err(DomainError::conflict("database host is full"));
        }

        let name = match request.name {
            Some(requested) => prefixed_identifier(server.short_id(), &requested)?,
            None => generate_database_name(server.short_id(), &existing)?,
        };
        let username = name.clone();
        let password = generate_password();
        let admin_password = self.cipher.decrypt(host.password_ciphertext())?;

        self.provision_remote(
            &host,
            &admin_password,
            &name,
            &username,
            &request.remote,
            &password,
            request.max_connections,
        )
        .await?;

        let ciphertext = self.cipher.encrypt(&password)?;
        let database = ServerDatabase::new(
            ServerDatabaseId::new(),
            server_id,
            host.id(),
            name.clone(),
            username,
            ciphertext,
            request.remote,
            request.max_connections,
        )?;
        self.databases.create(&database).await?;
        let draft = Self::admin_context(actor, access_token)
            .activity(AuditEvent::ServerDatabaseCreate, jiff::Timestamp::now())
            .with_server(server_id)
            .with_subject(AuditSubject::server(server_id, None))
            .with_properties(serde_json::json!({
                "database": name,
                "host": host.id().to_string(),
            }));
        self.audit.append_activity(&draft).await?;

        Ok(DatabaseWithPassword {
            database,
            password: Some(password),
        })
    }

    /// Provision the database, user, optional connection limit, and grant on
    /// the host, cleaning up the earlier objects when a later step fails.
    #[expect(
        clippy::too_many_arguments,
        reason = "provisioning needs the host, credentials, identifiers, password, and limit"
    )]
    async fn provision_remote(
        &self,
        host: &DatabaseHost,
        admin_password: &str,
        name: &str,
        username: &str,
        remote: &str,
        password: &str,
        max_connections: Option<u32>,
    ) -> Result<(), DomainError> {
        self.port
            .create_database(host, admin_password, name)
            .await?;
        if let Err(error) = self
            .port
            .create_user(host, admin_password, username, remote, password)
            .await
        {
            let _ = self.port.drop_database(host, admin_password, name).await;
            return Err(error);
        }
        if let Some(limit) = max_connections
            && let Err(error) = self
                .port
                .set_connection_limit(host, admin_password, username, remote, Some(limit))
                .await
        {
            let _ = self
                .port
                .drop_user(host, admin_password, username, remote)
                .await;
            let _ = self.port.drop_database(host, admin_password, name).await;
            return Err(error);
        }
        if let Err(error) = self
            .port
            .grant(host, admin_password, name, username, remote)
            .await
        {
            let _ = self
                .port
                .drop_user(host, admin_password, username, remote)
                .await;
            let _ = self.port.drop_database(host, admin_password, name).await;
            return Err(error);
        }
        Ok(())
    }

    /// List a server's databases, revealing passwords only when permitted.
    ///
    /// # Errors
    ///
    /// Propagates storage and decryption failures.
    pub async fn list_databases(
        &self,
        server_id: ServerId,
        reveal_passwords: bool,
    ) -> Result<Vec<DatabaseWithPassword>, DomainError> {
        let databases = self.databases.list_by_server(server_id).await?;
        let mut entries = Vec::with_capacity(databases.len());
        for database in databases {
            let password = if reveal_passwords {
                Some(self.cipher.decrypt(database.password_ciphertext())?)
            } else {
                None
            };
            entries.push(DatabaseWithPassword { database, password });
        }
        Ok(entries)
    }

    /// Rotate a database user's password, updating the stored ciphertext only
    /// after the host accepted the change.
    ///
    /// A failed rotation leaves the existing account usable and the stored
    /// ciphertext unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown database or host, the
    /// port's failure when the rotation fails, and storage failures.
    pub async fn rotate_password(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        server_id: ServerId,
        database_id: ServerDatabaseId,
    ) -> Result<DatabaseWithPassword, DomainError> {
        let mut database = self.database_of_server(server_id, database_id).await?;
        let host = self.host_of(&database).await?;
        let admin_password = self.cipher.decrypt(host.password_ciphertext())?;
        let password = generate_password();

        self.port
            .rotate_password(
                &host,
                &admin_password,
                database.username(),
                database.remote(),
                &password,
            )
            .await?;

        let ciphertext = self.cipher.encrypt(&password)?;
        database.set_password_ciphertext(ciphertext)?;
        self.databases.update(&database).await?;
        let draft = Self::admin_context(actor, access_token)
            .activity(AuditEvent::ServerDatabaseRotate, jiff::Timestamp::now())
            .with_server(server_id)
            .with_subject(AuditSubject::server(server_id, None))
            .with_properties(serde_json::json!({
                "database": database.name(),
                "host": host.id().to_string(),
            }));
        self.audit.append_activity(&draft).await?;

        Ok(DatabaseWithPassword {
            database,
            password: Some(password),
        })
    }

    /// Dump a server database into an archive and report its location.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown database or host,
    /// [`DomainError::Unavailable`] when no archive store is configured, the
    /// port's failure when the dump fails, and storage failures.
    pub async fn backup_database(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        server_id: ServerId,
        database_id: ServerDatabaseId,
    ) -> Result<DatabaseBackup, DomainError> {
        let archive = self.archive.as_ref().ok_or_else(|| {
            DomainError::unavailable("database backup archive store is unavailable")
        })?;
        let database = self.database_of_server(server_id, database_id).await?;
        let host = self.host_of(&database).await?;
        let admin_password = self.cipher.decrypt(host.password_ciphertext())?;
        let bytes = self
            .port
            .dump_database(&host, &admin_password, database.name())
            .await?;
        let size_bytes = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        let name = format!(
            "database-{}-{}.sql",
            database.name(),
            ServerDatabaseId::new()
        );
        let location = archive.store(&name, &bytes).await?;
        let draft = Self::admin_context(actor, access_token)
            .activity(AuditEvent::ServerDatabaseBackup, jiff::Timestamp::now())
            .with_server(server_id)
            .with_subject(AuditSubject::server(server_id, None))
            .with_properties(serde_json::json!({
                "database": database.name(),
                "host": host.id().to_string(),
                "location": &location,
                "size_bytes": size_bytes,
            }));
        self.audit.append_activity(&draft).await?;
        Ok(DatabaseBackup {
            database_id: database.id(),
            location,
            size_bytes,
        })
    }

    /// Drop every database a server holds from its host and remove the
    /// panel-side records.
    ///
    /// # Errors
    ///
    /// Returns the port's failure when a host rejects a drop and propagates
    /// storage failures.
    pub async fn delete_for_server(&self, server_id: ServerId) -> Result<(), DomainError> {
        for database in self.databases.list_by_server(server_id).await? {
            let host = self.host_of(&database).await?;
            self.drop_remote(&host, &database).await?;
            self.databases.delete(database.id()).await?;
        }
        Ok(())
    }

    /// Delete a database and its user from the host, then remove the record.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown database or host, the
    /// port's failure when the host rejects the drop, and storage failures.
    pub async fn delete_database(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        server_id: ServerId,
        database_id: ServerDatabaseId,
    ) -> Result<(), DomainError> {
        let database = self.database_of_server(server_id, database_id).await?;
        let host = self.host_of(&database).await?;
        self.drop_remote(&host, &database).await?;
        self.databases.delete(database.id()).await?;
        let draft = Self::admin_context(actor, access_token)
            .activity(AuditEvent::ServerDatabaseDelete, jiff::Timestamp::now())
            .with_server(server_id)
            .with_subject(AuditSubject::server(server_id, None))
            .with_properties(serde_json::json!({
                "database": database.name(),
                "host": host.id().to_string(),
            }));
        self.audit.append_activity(&draft).await?;

        Ok(())
    }

    /// Drop a database and its user on the host.
    async fn drop_remote(
        &self,
        host: &DatabaseHost,
        database: &ServerDatabase,
    ) -> Result<(), DomainError> {
        let admin_password = self.cipher.decrypt(host.password_ciphertext())?;
        self.port
            .drop_database(host, &admin_password, database.name())
            .await?;
        self.port
            .drop_user(
                host,
                &admin_password,
                database.username(),
                database.remote(),
            )
            .await
    }

    async fn select_host(
        &self,
        server: &Server,
        requested: Option<DatabaseHostId>,
        allow_random: bool,
    ) -> Result<DatabaseHost, DomainError> {
        let hosts = self.hosts.list().await?;
        if let Some(id) = requested {
            let host = hosts
                .into_iter()
                .find(|host| host.id() == id)
                .ok_or_else(|| DomainError::not_found("database host"))?;
            if host.is_eligible_for(server.node_id(), allow_random) {
                return Ok(host);
            }
            if host.is_global() {
                return Err(DomainError::conflict(
                    "a global database host requires random host selection",
                ));
            }
            return Err(DomainError::conflict(
                "database host is not linked to the server's node",
            ));
        }

        let mut available = Vec::new();
        let mut had_candidate = false;
        for host in hosts {
            let candidate = host.is_eligible_for(server.node_id(), allow_random);
            if !candidate {
                continue;
            }
            had_candidate = true;
            let count = u32::try_from(self.databases.list_by_host(host.id()).await?.len())
                .unwrap_or(u32::MAX);
            if !host.is_full(count) {
                available.push(host);
            }
        }
        if !had_candidate {
            return Err(DomainError::conflict(
                "no database host is linked to the server's node",
            ));
        }
        if available.is_empty() {
            return Err(DomainError::conflict(
                "every eligible database host is full",
            ));
        }
        if allow_random {
            let index = rand::rng().random_range(0..available.len());
            return Ok(available.swap_remove(index));
        }
        available
            .into_iter()
            .min_by_key(DatabaseHost::id)
            .ok_or_else(|| DomainError::conflict("no database host is available"))
    }

    async fn visible_host(
        &self,
        id: DatabaseHostId,
        allowed_nodes: Option<&BTreeSet<NodeId>>,
    ) -> Result<DatabaseHost, DomainError> {
        let host = self
            .hosts
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("database host"))?;
        if !host.is_visible_to(allowed_nodes) {
            return Err(DomainError::not_found("database host"));
        }
        Ok(host)
    }

    async fn summary(&self, host: DatabaseHost) -> Result<HostSummary, DomainError> {
        let count =
            u32::try_from(self.databases.list_by_host(host.id()).await?.len()).unwrap_or(u32::MAX);
        let full = host.is_full(count);
        Ok(HostSummary {
            host,
            database_count: count,
            full,
        })
    }

    async fn database_of_server(
        &self,
        server_id: ServerId,
        database_id: ServerDatabaseId,
    ) -> Result<ServerDatabase, DomainError> {
        let database = self
            .databases
            .find_by_id(database_id)
            .await?
            .ok_or_else(|| DomainError::not_found("database"))?;
        if database.server_id() != server_id {
            return Err(DomainError::not_found("database"));
        }
        Ok(database)
    }

    async fn host_of(&self, database: &ServerDatabase) -> Result<DatabaseHost, DomainError> {
        self.hosts
            .find_by_id(database.host_id())
            .await?
            .ok_or_else(|| DomainError::not_found("database host"))
    }
}

fn check_nodes_allowed(
    nodes: &[NodeId],
    allowed_nodes: Option<&BTreeSet<NodeId>>,
) -> Result<(), DomainError> {
    let Some(allowed) = allowed_nodes else {
        return Ok(());
    };
    if nodes.iter().any(|node| !allowed.contains(node)) {
        return Err(DomainError::Forbidden);
    }
    Ok(())
}

fn database_host_audit_json(host: &DatabaseHost) -> serde_json::Value {
    serde_json::json!({
        "name": host.name(),
        "hostname": host.hostname(),
        "port": host.port(),
        "username": host.admin_username(),
        "password": host.password_ciphertext(),
        "max_databases": host.max_databases(),
        "nodes": host.nodes().iter().map(ToString::to_string).collect::<Vec<_>>(),
    })
}

fn generate_password() -> String {
    Alphanumeric.sample_string(&mut rand::rng(), 24)
}

/// Longest generated user-supplied name suffix.
const GENERATED_NAME_LENGTH: usize = 10;
/// How many generated names to try before reporting a conflict.
const GENERATED_NAME_ATTEMPTS: u32 = 32;

/// Generate a prefixed database name that no database of the server uses.
fn generate_database_name(
    short_id: &str,
    existing: &[ServerDatabase],
) -> Result<String, DomainError> {
    for _ in 0..GENERATED_NAME_ATTEMPTS {
        let candidate = Alphanumeric.sample_string(&mut rand::rng(), GENERATED_NAME_LENGTH);
        let name = prefixed_identifier(short_id, &candidate)?;
        if existing.iter().all(|database| database.name() != name) {
            return Ok(name);
        }
    }
    Err(DomainError::conflict(
        "could not generate a unique database name",
    ))
}
