//! Adapters for the first-run installer ports: the marker file, the runtime
//! requirements probe, Postgres validation and migrations, the environment
//! file, and the egg catalog document.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use app_access::AccessService;
use app_auth::AuthService;
use app_installer::{InstallerPorts, InstallerService};
use domain_installer::{
    CatalogCategory, DatabaseConfig, DatabaseProvisioner, EggCatalog, EnvironmentDocument,
    EnvironmentWriter, InstallationMarker, Requirement, RequirementsProbe,
};
use leaf_config::ApiConfig;
use leaf_kernel::error::DomainError;
use sea_orm::ConnectionTrait as _;
use sea_orm_migration::MigratorTrait as _;
use serde::Deserialize;

/// Build the installer service over the file-backed adapters.
#[must_use]
pub fn build_installer(
    config: &ApiConfig,
    auth: Arc<AuthService>,
    access: Arc<AccessService>,
) -> InstallerService {
    let marker_path = PathBuf::from(&config.installer_marker_path);
    let environment_path = PathBuf::from(&config.installer_environment_file);
    let catalog_path = PathBuf::from(&config.installer_egg_catalog_file);
    let data_dir = parent_dir(&marker_path);
    let environment_dir = parent_dir(&environment_path);

    InstallerService::new(
        InstallerPorts {
            marker: Arc::new(FileInstallationMarker::new(marker_path)),
            requirements: Arc::new(RuntimeRequirementsProbe::new(
                data_dir,
                environment_dir,
                config.secret_key.clone(),
            )),
            database: Arc::new(PostgresDatabaseProvisioner),
            environment: Arc::new(FileEnvironmentWriter::new(environment_path)),
            eggs: Arc::new(FileEggCatalog::new(catalog_path)),
            auth,
            access,
        },
        config.demo_mode,
    )
}

fn parent_dir(path: &Path) -> PathBuf {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

/// The installation marker file: present once the panel is installed.
pub struct FileInstallationMarker {
    path: PathBuf,
}

impl FileInstallationMarker {
    /// Build the marker over its file path.
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

#[async_trait::async_trait]
impl InstallationMarker for FileInstallationMarker {
    async fn is_installed(&self) -> Result<bool, DomainError> {
        tokio::fs::try_exists(&self.path)
            .await
            .map_err(|error| DomainError::unavailable(format!("installation marker: {error}")))
    }

    async fn mark_installed(&self) -> Result<(), DomainError> {
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            tokio::fs::create_dir_all(parent).await.map_err(|error| {
                DomainError::unavailable(format!("installation marker: {error}"))
            })?;
        }
        match tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&self.path)
            .await
        {
            Ok(mut file) => {
                use tokio::io::AsyncWriteExt as _;

                file.write_all(b"installed\n").await.map_err(|error| {
                    DomainError::unavailable(format!("installation marker: {error}"))
                })?;
                Ok(())
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                Err(DomainError::conflict("the panel is already installed"))
            }
            Err(error) => Err(DomainError::unavailable(format!(
                "installation marker: {error}"
            ))),
        }
    }
}

/// The runtime requirements probe: writable data and environment locations
/// and a configured application key.
pub struct RuntimeRequirementsProbe {
    data_dir: PathBuf,
    environment_dir: PathBuf,
    application_key: String,
}

impl RuntimeRequirementsProbe {
    /// Build the probe over the directories and the configured key.
    #[must_use]
    pub fn new(data_dir: PathBuf, environment_dir: PathBuf, application_key: String) -> Self {
        Self {
            data_dir,
            environment_dir,
            application_key,
        }
    }
}

#[async_trait::async_trait]
impl RequirementsProbe for RuntimeRequirementsProbe {
    async fn check(&self) -> Result<Vec<Requirement>, DomainError> {
        let data = check_writable(
            "data_directory",
            "Data directory is writable",
            &self.data_dir,
        )
        .await;
        let environment = check_writable(
            "environment_file",
            "Environment file location is writable",
            &self.environment_dir,
        )
        .await;
        let key = if self.application_key.trim().is_empty() {
            Requirement::failed(
                "application_key",
                "Application encryption key is configured",
                "the application encryption key is empty",
            )
        } else {
            Requirement::passed(
                "application_key",
                "Application encryption key is configured",
            )
        };

        Ok(vec![data, environment, key])
    }
}

async fn check_writable(key: &str, label: &str, directory: &Path) -> Requirement {
    match probe_writable(directory).await {
        Ok(()) => Requirement::passed(key, label),
        Err(reason) => Requirement::failed(key, label, reason),
    }
}

async fn probe_writable(directory: &Path) -> Result<(), String> {
    tokio::fs::create_dir_all(directory)
        .await
        .map_err(|error| format!("cannot create {}: {error}", directory.display()))?;
    let probe = directory.join(format!(".installer-probe-{}", std::process::id()));
    tokio::fs::write(&probe, b"probe")
        .await
        .map_err(|error| format!("cannot write {}: {error}", directory.display()))?;
    tokio::fs::remove_file(&probe)
        .await
        .map_err(|error| format!("cannot remove {}: {error}", probe.display()))?;
    Ok(())
}

/// Validates Postgres connections and applies the panel migrations.
pub struct PostgresDatabaseProvisioner;

#[async_trait::async_trait]
impl DatabaseProvisioner for PostgresDatabaseProvisioner {
    async fn validate(&self, config: &DatabaseConfig) -> Result<(), DomainError> {
        let connection = sea_orm::Database::connect(&config.connection_url())
            .await
            .map_err(|error| DomainError::unavailable(format!("database: {error}")))?;
        connection
            .execute_unprepared("SELECT 1")
            .await
            .map_err(|error| DomainError::unavailable(format!("database: {error}")))?;
        connection
            .close()
            .await
            .map_err(|error| DomainError::unavailable(format!("database: {error}")))?;
        Ok(())
    }

    async fn migrate(&self, config: &DatabaseConfig) -> Result<(), DomainError> {
        let url = config.connection_url();
        let connection = sea_orm::Database::connect(&url)
            .await
            .map_err(|error| DomainError::unavailable(format!("database: {error}")))?;
        db_migration::Migrator::up(&connection, None)
            .await
            .map_err(|error| DomainError::unavailable(format!("migrations: {error}")))?;
        connection
            .close()
            .await
            .map_err(|error| DomainError::unavailable(format!("database: {error}")))?;

        let pool = sea_orm::sqlx::postgres::PgPoolOptions::new()
            .connect(&url)
            .await
            .map_err(|error| DomainError::unavailable(format!("database: {error}")))?;
        apalis_postgres::PostgresStorage::<()>::migrations()
            .run(&pool)
            .await
            .map_err(|error| DomainError::unavailable(format!("job migrations: {error}")))?;
        pool.close().await;
        Ok(())
    }
}

/// Writes the environment document to its dotenv file.
pub struct FileEnvironmentWriter {
    path: PathBuf,
}

impl FileEnvironmentWriter {
    /// Build the writer over its dotenv path.
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

#[async_trait::async_trait]
impl EnvironmentWriter for FileEnvironmentWriter {
    async fn write(&self, document: &EnvironmentDocument) -> Result<(), DomainError> {
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|error| DomainError::unavailable(format!("environment file: {error}")))?;
        }
        let file_name = self.path.file_name().map_or_else(
            || "environment".to_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
        let temp = parent_dir(&self.path).join(format!(".{file_name}.tmp-{}", std::process::id()));
        tokio::fs::write(&temp, document.to_dotenv())
            .await
            .map_err(|error| DomainError::unavailable(format!("environment file: {error}")))?;
        tokio::fs::rename(&temp, &self.path)
            .await
            .map_err(|error| DomainError::unavailable(format!("environment file: {error}")))?;
        Ok(())
    }
}

/// The JSON document the installer's content step offers.
#[derive(Debug, Deserialize)]
struct CatalogDocument {
    #[serde(default)]
    categories: Vec<CatalogCategory>,
}

/// Reads the egg catalog from its JSON document.
///
/// Installing a chosen egg is the integration point for the egg catalog
/// (task 6.2b): until that lands, the selection is recorded in the log and the
/// panel's egg library is untouched.
pub struct FileEggCatalog {
    path: PathBuf,
}

impl FileEggCatalog {
    /// Build the adapter over its catalog document path.
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

#[async_trait::async_trait]
impl EggCatalog for FileEggCatalog {
    async fn catalog(&self) -> Result<Vec<CatalogCategory>, DomainError> {
        match tokio::fs::read_to_string(&self.path).await {
            Ok(contents) => {
                let document: CatalogDocument = serde_json::from_str(&contents)
                    .map_err(|error| DomainError::validation("egg_catalog", error.to_string()))?;
                Ok(document.categories)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(DomainError::unavailable(format!("egg catalog: {error}"))),
        }
    }

    async fn install(&self, egg_id: &str) -> Result<(), DomainError> {
        tracing::info!(egg_id, "installer selected a catalog egg for installation");
        Ok(())
    }
}
