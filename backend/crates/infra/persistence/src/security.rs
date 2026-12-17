//! `Pg` adapters for auth settings and the tools tables: LDAP and login
//! throttling keys in `settings`, `VirtAI` settings, containers, files, SFTP
//! credentials, and installed applications.

use async_trait::async_trait;
use db_entities::parity::{
    installed_application, server_container, server_file, sftp_credential, virtai_override,
    virtai_setting,
};
use db_entities::settings;
use domain_platform::{
    ApplicationStore, Container, ContainerStore, FileEntry, FileStore, InstalledApplication,
    SftpCredential, SftpCredentialStore, VirtAiOverride, VirtAiSettings, VirtAiStore,
};
use domain_users::{AuthSettingsRepository, LdapSettings, LoginThrottle};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};
use sea_orm::{ActiveModelTrait, DatabaseConnection, EntityTrait, Set};

use crate::aggregate::{decode, encode};

/// The settings row key the LDAP configuration lives under.
const LDAP_KEY: &str = "ldap";
/// The settings row key the login throttling policy lives under.
const LOGIN_THROTTLE_KEY: &str = "login_throttle";

/// `settings` keys behind `AuthSettingsRepository`: LDAP and login throttling.
#[derive(Debug, Clone)]
pub struct PgAuthSettingsRepository {
    connection: DatabaseConnection,
}

impl PgAuthSettingsRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }

    async fn load_json(&self, key: &str) -> Result<Option<serde_json::Value>, DomainError> {
        let row = settings::Entity::find_by_id(key.to_owned())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(row.map(|row| row.value))
    }

    async fn save_json(&self, key: &str, value: serde_json::Value) -> Result<(), DomainError> {
        let existing = settings::Entity::find_by_id(key.to_owned())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        if existing.is_some() {
            let mut active = settings::ActiveModel {
                key: Set(key.to_owned()),
                value: Set(value),
            };
            active.key = sea_orm::Unchanged(key.to_owned());
            active
                .update(&self.connection)
                .await
                .map_err(crate::error::from_db_err)?;
        } else {
            settings::ActiveModel {
                key: Set(key.to_owned()),
                value: Set(value),
            }
            .insert(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        }
        Ok(())
    }
}

#[async_trait]
impl AuthSettingsRepository for PgAuthSettingsRepository {
    async fn load_ldap(&self) -> Result<Option<LdapSettings>, DomainError> {
        match self.load_json(LDAP_KEY).await? {
            Some(value) => serde_json::from_value(value)
                .map(Some)
                .map_err(|error| DomainError::validation("ldap", error.to_string())),
            None => Ok(None),
        }
    }

    async fn save_ldap(&self, settings: &LdapSettings) -> Result<(), DomainError> {
        let value = serde_json::to_value(settings)
            .map_err(|error| DomainError::validation("ldap", error.to_string()))?;
        self.save_json(LDAP_KEY, value).await
    }

    async fn load_login_throttle(&self) -> Result<LoginThrottle, DomainError> {
        match self.load_json(LOGIN_THROTTLE_KEY).await? {
            Some(value) => serde_json::from_value(value)
                .map_err(|error| DomainError::validation("login_throttle", error.to_string())),
            None => Ok(LoginThrottle::default()),
        }
    }

    async fn save_login_throttle(&self, throttle: &LoginThrottle) -> Result<(), DomainError> {
        let value = serde_json::to_value(throttle)
            .map_err(|error| DomainError::validation("login_throttle", error.to_string()))?;
        self.save_json(LOGIN_THROTTLE_KEY, value).await
    }
}

/// `virtai_settings` behind the single settings document.
#[derive(Debug, Clone)]
pub struct PgVirtAiSettingsRepository {
    connection: DatabaseConnection,
}

impl PgVirtAiSettingsRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }

    /// Load the settings, when stored.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn load(&self) -> Result<Option<VirtAiSettings>, DomainError> {
        let row = virtai_setting::Entity::find()
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    /// Store the settings.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn save(&self, settings: &VirtAiSettings) -> Result<(), DomainError> {
        let existing = virtai_setting::Entity::find()
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        match existing {
            Some(row) => {
                let mut active: virtai_setting::ActiveModel = row.into();
                active.payload = Set(encode(settings)?);
                active
                    .update(&self.connection)
                    .await
                    .map_err(crate::error::from_db_err)?;
            }
            None => {
                virtai_setting::ActiveModel {
                    id: Set(uuid::Uuid::now_v7()),
                    payload: Set(encode(settings)?),
                }
                .insert(&self.connection)
                .await
                .map_err(crate::error::from_db_err)?;
            }
        }
        Ok(())
    }
}

/// `virtai_overrides` behind per-user overrides.
#[derive(Debug, Clone)]
pub struct PgVirtAiOverrideRepository {
    connection: DatabaseConnection,
}

impl PgVirtAiOverrideRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }

    /// Find one user's override.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn find_by_user(
        &self,
        user_id: UserId,
    ) -> Result<Option<VirtAiOverride>, DomainError> {
        let rows = virtai_override::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        for row in rows {
            let stored: VirtAiOverride = decode(&row.payload)?;
            if stored.user_id() == user_id {
                return Ok(Some(stored));
            }
        }
        Ok(None)
    }

    /// Store or replace a user's override.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn save(&self, settings: &VirtAiOverride) -> Result<(), DomainError> {
        let rows = virtai_override::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        for row in rows {
            let stored: VirtAiOverride = decode(&row.payload)?;
            if stored.user_id() == settings.user_id() {
                let mut active: virtai_override::ActiveModel = row.into();
                active.payload = Set(encode(settings)?);
                active
                    .update(&self.connection)
                    .await
                    .map_err(crate::error::from_db_err)?;
                return Ok(());
            }
        }
        virtai_override::ActiveModel {
            id: Set(uuid::Uuid::now_v7()),
            payload: Set(encode(settings)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }
}

/// `server_containers` behind the container list.
#[derive(Debug, Clone)]
pub struct PgContainerRepository {
    connection: DatabaseConnection,
}

impl PgContainerRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }

    /// Store a new container.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn create(&self, container: &Container) -> Result<(), DomainError> {
        server_container::ActiveModel {
            id: Set(container.id()),
            payload: Set(encode(container)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    /// Replace a stored container.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn update(&self, container: &Container) -> Result<(), DomainError> {
        let existing = server_container::Entity::find_by_id(container.id())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("container"))?;
        let mut active: server_container::ActiveModel = existing.into();
        active.payload = Set(encode(container)?);
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    /// Every container on a server.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_by_server(&self, server_id: ServerId) -> Result<Vec<Container>, DomainError> {
        let rows = server_container::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        let mut containers = Vec::new();
        for row in rows {
            let stored: Container = decode(&row.payload)?;
            if stored.server_id() == server_id {
                containers.push(stored);
            }
        }
        Ok(containers)
    }
}

/// `server_files` behind the file manager.
#[derive(Debug, Clone)]
pub struct PgFileRepository {
    connection: DatabaseConnection,
}

impl PgFileRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }

    /// Every file entry recorded for a server.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_for_server(
        &self,
        server_id: ServerId,
    ) -> Result<Vec<(uuid::Uuid, FileEntry)>, DomainError> {
        let rows = server_file::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        let mut entries = Vec::new();
        for row in rows {
            let stored: FileEntry = decode(&row.payload)?;
            if stored.path.starts_with(&format!("/servers/{server_id}/")) {
                entries.push((row.id, stored));
            }
        }
        Ok(entries)
    }

    /// Store a new file entry row.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn create(&self, id: uuid::Uuid, entry: &FileEntry) -> Result<(), DomainError> {
        server_file::ActiveModel {
            id: Set(id),
            payload: Set(encode(entry)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    /// Replace a stored file entry.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn update(&self, id: uuid::Uuid, entry: &FileEntry) -> Result<(), DomainError> {
        let existing = server_file::Entity::find_by_id(id)
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("file"))?;
        let mut active: server_file::ActiveModel = existing.into();
        active.payload = Set(encode(entry)?);
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    /// Remove a stored file entry.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn delete(&self, id: uuid::Uuid) -> Result<(), DomainError> {
        server_file::Entity::delete_by_id(id)
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }
}

/// `sftp_credentials` behind the SFTP credential store.
#[derive(Debug, Clone)]
pub struct PgSftpCredentialRepository {
    connection: DatabaseConnection,
}

impl PgSftpCredentialRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }

    /// Store or replace a server's credentials for a user.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn save(&self, credential: &SftpCredential) -> Result<(), DomainError> {
        let rows = sftp_credential::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        for row in rows {
            let stored: SftpCredential = decode(&row.payload)?;
            if stored.server_id() == credential.server_id()
                && stored.user_id() == credential.user_id()
            {
                let mut active: sftp_credential::ActiveModel = row.into();
                active.payload = Set(encode(credential)?);
                active
                    .update(&self.connection)
                    .await
                    .map_err(crate::error::from_db_err)?;
                return Ok(());
            }
        }
        sftp_credential::ActiveModel {
            id: Set(uuid::Uuid::now_v7()),
            payload: Set(encode(credential)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    /// Find a server's credentials for a user.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn find(
        &self,
        server_id: ServerId,
        user_id: UserId,
    ) -> Result<Option<SftpCredential>, DomainError> {
        let rows = sftp_credential::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        for row in rows {
            let stored: SftpCredential = decode(&row.payload)?;
            if stored.server_id() == server_id && stored.user_id() == user_id {
                return Ok(Some(stored));
            }
        }
        Ok(None)
    }

    /// Find every credential whose generated username matches.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn find_all_by_username(
        &self,
        username: &str,
    ) -> Result<Vec<SftpCredential>, DomainError> {
        let rows = sftp_credential::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        let mut matching = Vec::new();
        for row in rows {
            let stored: SftpCredential = decode(&row.payload)?;
            if stored.username() == username {
                matching.push(stored);
            }
        }
        Ok(matching)
    }

    /// Delete a user's credentials on a server.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn revoke_credential(
        &self,
        server_id: ServerId,
        user_id: UserId,
    ) -> Result<(), DomainError> {
        let rows = sftp_credential::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        for row in rows {
            let stored: SftpCredential = decode(&row.payload)?;
            if stored.server_id() == server_id && stored.user_id() == user_id {
                sftp_credential::Entity::delete_by_id(row.id)
                    .exec(&self.connection)
                    .await
                    .map_err(crate::error::from_db_err)?;
            }
        }
        Ok(())
    }
}

/// `installed_applications` behind the installed application list.
#[derive(Debug, Clone)]
pub struct PgInstalledApplicationRepository {
    connection: DatabaseConnection,
}

impl PgInstalledApplicationRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }

    /// Record an installed application.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn create(&self, application: &InstalledApplication) -> Result<(), DomainError> {
        installed_application::ActiveModel {
            id: Set(uuid::Uuid::now_v7()),
            payload: Set(encode(application)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    /// Every application installed on a server.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_for_server(
        &self,
        server_id: ServerId,
    ) -> Result<Vec<InstalledApplication>, DomainError> {
        let rows = installed_application::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        let mut applications = Vec::new();
        for row in rows {
            let stored: InstalledApplication = decode(&row.payload)?;
            if stored.server_id == server_id {
                applications.push(stored);
            }
        }
        Ok(applications)
    }
}

#[async_trait]
impl ContainerStore for PgContainerRepository {
    async fn create(&self, container: &Container) -> Result<(), DomainError> {
        PgContainerRepository::create(self, container).await
    }

    async fn update(&self, container: &Container) -> Result<(), DomainError> {
        PgContainerRepository::update(self, container).await
    }

    async fn list_by_server(&self, server_id: ServerId) -> Result<Vec<Container>, DomainError> {
        PgContainerRepository::list_by_server(self, server_id).await
    }
}

#[async_trait]
impl FileStore for PgFileRepository {
    async fn create(
        &self,
        server_id: ServerId,
        entry: &FileEntry,
    ) -> Result<uuid::Uuid, DomainError> {
        let id = uuid::Uuid::now_v7();
        let mut scoped = entry.clone();
        scoped.path = format!("/servers/{server_id}{}", entry.path);
        PgFileRepository::create(self, id, &scoped).await?;
        Ok(id)
    }

    async fn update(&self, id: uuid::Uuid, entry: &FileEntry) -> Result<(), DomainError> {
        PgFileRepository::update(self, id, entry).await
    }

    async fn delete(&self, id: uuid::Uuid) -> Result<(), DomainError> {
        PgFileRepository::delete(self, id).await
    }

    async fn list_for_server(
        &self,
        server_id: ServerId,
    ) -> Result<Vec<(uuid::Uuid, FileEntry)>, DomainError> {
        let prefix = format!("/servers/{server_id}");
        let entries = PgFileRepository::list_for_server(self, server_id).await?;
        Ok(entries
            .into_iter()
            .map(|(id, mut entry)| {
                if let Some(stripped) = entry.path.strip_prefix(&prefix) {
                    entry.path = stripped.to_owned();
                }
                (id, entry)
            })
            .collect())
    }
}

#[async_trait]
impl SftpCredentialStore for PgSftpCredentialRepository {
    async fn save(&self, credential: &SftpCredential) -> Result<(), DomainError> {
        PgSftpCredentialRepository::save(self, credential).await
    }

    async fn find(
        &self,
        server_id: ServerId,
        user_id: UserId,
    ) -> Result<Option<SftpCredential>, DomainError> {
        PgSftpCredentialRepository::find(self, server_id, user_id).await
    }

    async fn find_all_by_username(
        &self,
        username: &str,
    ) -> Result<Vec<SftpCredential>, DomainError> {
        PgSftpCredentialRepository::find_all_by_username(self, username).await
    }

    async fn revoke_credential(
        &self,
        server_id: ServerId,
        user_id: UserId,
    ) -> Result<(), DomainError> {
        PgSftpCredentialRepository::revoke_credential(self, server_id, user_id).await
    }
}

#[async_trait]
impl ApplicationStore for PgInstalledApplicationRepository {
    async fn create(&self, application: &InstalledApplication) -> Result<(), DomainError> {
        PgInstalledApplicationRepository::create(self, application).await
    }

    async fn list_for_server(
        &self,
        server_id: ServerId,
    ) -> Result<Vec<InstalledApplication>, DomainError> {
        PgInstalledApplicationRepository::list_for_server(self, server_id).await
    }
}

/// `virtai_settings` and `virtai_overrides` behind `VirtAiStore`.
#[derive(Debug, Clone)]
pub struct PgVirtAiStore {
    settings: PgVirtAiSettingsRepository,
    overrides: PgVirtAiOverrideRepository,
}

impl PgVirtAiStore {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self {
            settings: PgVirtAiSettingsRepository::new(connection.clone()),
            overrides: PgVirtAiOverrideRepository::new(connection),
        }
    }
}

#[async_trait]
impl VirtAiStore for PgVirtAiStore {
    async fn load_settings(&self) -> Result<Option<VirtAiSettings>, DomainError> {
        self.settings.load().await
    }

    async fn save_settings(&self, settings: &VirtAiSettings) -> Result<(), DomainError> {
        self.settings.save(settings).await
    }

    async fn find_override(&self, user_id: UserId) -> Result<Option<VirtAiOverride>, DomainError> {
        self.overrides.find_by_user(user_id).await
    }

    async fn save_override(&self, settings: &VirtAiOverride) -> Result<(), DomainError> {
        self.overrides.save(settings).await
    }
}
