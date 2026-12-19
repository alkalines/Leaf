//! Adapters for the first-run installer ports: the marker file, the runtime
//! requirements probe, Postgres validation and migrations, the environment
//! file, and the egg catalog document.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use app_access::AccessService;
use app_auth::AuthService;
use app_eggs::EggCatalogService;
use app_installer::{InstallerPorts, InstallerService};
use domain_installer::{
    CatalogCategory, CatalogEgg, DatabaseConfig, DatabaseProvisioner, EggCatalog,
    EnvironmentDocument, EnvironmentWriter, InstallationMarker, Requirement, RequirementsProbe,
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
    egg_catalog: Arc<EggCatalogService>,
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
            eggs: Arc::new(FileEggCatalog::new(catalog_path, egg_catalog)),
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
#[derive(Debug, Default, Deserialize)]
struct CatalogDocument {
    #[serde(default)]
    categories: Vec<CatalogCategoryDocument>,
}

#[derive(Debug, Deserialize)]
struct CatalogCategoryDocument {
    #[serde(default)]
    name: String,
    #[serde(default)]
    eggs: Vec<serde_json::Value>,
}

/// Reads the egg catalog from its JSON document and imports the chosen eggs
/// into the panel's egg library.
///
/// Each catalog entry is an egg document, an entry carrying an inline
/// `document`, a `path` relative to the catalog file, a `url`, or an `id`
/// reference into the configured egg catalog index.
pub struct FileEggCatalog {
    path: PathBuf,
    catalog: Arc<EggCatalogService>,
}

impl FileEggCatalog {
    /// Build the adapter over its catalog document path and the egg catalog
    /// service that stores imported eggs.
    #[must_use]
    pub fn new(path: PathBuf, catalog: Arc<EggCatalogService>) -> Self {
        Self { path, catalog }
    }

    async fn load(&self) -> Result<CatalogDocument, DomainError> {
        match tokio::fs::read_to_string(&self.path).await {
            Ok(contents) => serde_json::from_str(&contents)
                .map_err(|error| DomainError::validation("egg_catalog", error.to_string())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Ok(CatalogDocument::default())
            }
            Err(error) => Err(DomainError::unavailable(format!("egg catalog: {error}"))),
        }
    }

    async fn install_entry(
        &self,
        egg_id: &str,
        entry: &serde_json::Value,
    ) -> Result<(), DomainError> {
        if let Some(document) = entry.get("document") {
            let document = match document {
                serde_json::Value::String(text) => text.clone(),
                other => egg_document_text(egg_id, other)?,
            };
            return self
                .catalog
                .install_from_document(&document)
                .await
                .map(|_| ());
        }
        if let Some(path) = string_field(entry, "path") {
            let path = self.resolve_path(path);
            let document = tokio::fs::read_to_string(&path).await.map_err(|error| {
                DomainError::unavailable(format!("egg document {}: {error}", path.display()))
            })?;
            return self
                .catalog
                .install_from_document(&document)
                .await
                .map(|_| ());
        }
        if let Some(url) = string_field(entry, "url") {
            return self.catalog.install_from_url(url).await.map(|_| ());
        }
        if is_egg_document(entry) {
            let document = egg_document_text(egg_id, entry)?;
            return self
                .catalog
                .install_from_document(&document)
                .await
                .map(|_| ());
        }
        self.catalog.install_from_catalog(egg_id).await.map(|_| ())
    }

    fn resolve_path(&self, path: &str) -> PathBuf {
        let candidate = Path::new(path);
        if candidate.is_absolute() {
            return candidate.to_path_buf();
        }
        match self.path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.join(candidate),
            _ => candidate.to_path_buf(),
        }
    }
}

#[async_trait::async_trait]
impl EggCatalog for FileEggCatalog {
    async fn catalog(&self) -> Result<Vec<CatalogCategory>, DomainError> {
        let document = self.load().await?;
        Ok(document
            .categories
            .into_iter()
            .map(|category| CatalogCategory {
                name: category.name,
                eggs: category
                    .eggs
                    .iter()
                    .filter_map(|entry| {
                        let id = catalog_egg_id(entry)?;
                        Some(CatalogEgg {
                            id: id.to_owned(),
                            name: egg_display(entry, "name").unwrap_or(id).to_owned(),
                            description: egg_display(entry, "description")
                                .unwrap_or_default()
                                .to_owned(),
                        })
                    })
                    .collect(),
            })
            .collect())
    }

    async fn install(&self, egg_id: &str) -> Result<(), DomainError> {
        let document = self.load().await?;
        let entry = document
            .categories
            .iter()
            .flat_map(|category| category.eggs.iter())
            .find(|entry| catalog_egg_id(entry) == Some(egg_id))
            .ok_or_else(|| DomainError::not_found("catalog egg"))?;
        match self.install_entry(egg_id, entry).await {
            Ok(()) => {
                tracing::info!(egg_id, "installed a catalog egg into the egg library");
                Ok(())
            }
            Err(DomainError::Conflict(_)) => {
                tracing::info!(egg_id, "catalog egg is already in the egg library");
                Ok(())
            }
            Err(error) => Err(error),
        }
    }
}

fn string_field<'a>(entry: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    entry
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn egg_display<'a>(entry: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    string_field(entry, key).or_else(|| {
        entry
            .get("document")
            .and_then(|document| string_field(document, key))
    })
}

fn catalog_egg_id(entry: &serde_json::Value) -> Option<&str> {
    string_field(entry, "id").or_else(|| egg_display(entry, "identifier"))
}

fn is_egg_document(entry: &serde_json::Value) -> bool {
    ["docker_images", "startup_commands", "startup"]
        .iter()
        .any(|key| entry.get(*key).is_some())
}

fn egg_document_text(egg_id: &str, document: &serde_json::Value) -> Result<String, DomainError> {
    let mut document = document.clone();
    if let Some(object) = document.as_object_mut() {
        object
            .entry("identifier")
            .or_insert_with(|| serde_json::Value::String(egg_id.to_owned()));
    }
    serde_json::to_string(&document)
        .map_err(|error| DomainError::validation("egg_catalog", error.to_string()))
}
#[cfg(test)]
mod tests {
    use super::*;
    use app_installer::InstallerPorts;
    use domain_installer::{
        AdminAccount, CacheConfig, DatabaseConfig, EnvironmentConfig, InstallationRequest,
        QueueConfig, Requirement, SessionConfig,
    };
    use http_core::testing::Harness;
    use leaf_kernel::id::NodeId;

    fn catalog_document() -> serde_json::Value {
        serde_json::json!({
            "categories": [{
                "name": "Minecraft",
                "eggs": [{
                    "id": "vanilla",
                    "name": "Vanilla",
                    "description": "Official Minecraft server",
                    "document": {
                        "name": "Vanilla",
                        "identifier": "vanilla",
                        "author": "support",
                        "description": "Official Minecraft server",
                        "docker_images": ["ghcr.io/pelican-eggs/yolks:java_21"],
                        "startup_commands": ["java -jar server.jar"],
                        "variables": [{
                            "name": "Java Version",
                            "description": "The Java runtime",
                            "env_variable": "JAVA_VERSION",
                            "default_value": "21",
                            "rules": "required|numeric",
                            "sort_order": 1,
                            "user_viewable": true,
                            "user_editable": true
                        }]
                    }
                }]
            }]
        })
    }

    fn installation_request() -> InstallationRequest {
        InstallationRequest::new(
            EnvironmentConfig::new(
                "Leaf Panel",
                "https://panel.example.com",
                "production",
                false,
                "UTC",
                "en-US",
            )
            .expect("valid environment"),
            DatabaseConfig::new("db.example.com", 5432, "leaf", "leaf", "secret")
                .expect("valid database"),
            vec!["vanilla".to_owned()],
            CacheConfig::new("database", None, None).expect("valid cache"),
            QueueConfig::new("database", None, None).expect("valid queue"),
            SessionConfig::new("database", 120).expect("valid session"),
            AdminAccount::new(
                "admin@example.com",
                Some("admin".to_owned()),
                "pw",
                Some("Root Admin".to_owned()),
            )
            .expect("valid admin"),
        )
        .expect("valid request")
    }

    #[tokio::test]
    async fn completion_imports_the_chosen_catalog_egg_into_the_egg_library() {
        let temp = tempfile::tempdir().expect("temp dir");
        let catalog_path = temp.path().join("egg-catalog.json");
        tokio::fs::write(&catalog_path, catalog_document().to_string())
            .await
            .expect("writes the catalog");

        let harness = Harness::new(NodeId::new());
        harness.installer_requirements.set(vec![
            Requirement::passed("data_directory", "Data directory is writable"),
            Requirement::passed(
                "application_key",
                "Application encryption key is configured",
            ),
        ]);
        let installer = InstallerService::new(
            InstallerPorts {
                marker: harness.installer_marker.clone(),
                requirements: harness.installer_requirements.clone(),
                database: harness.installer_database.clone(),
                environment: harness.installer_environment.clone(),
                eggs: Arc::new(FileEggCatalog::new(
                    catalog_path.clone(),
                    harness.state.egg_catalog.clone(),
                )),
                auth: harness.state.auth.clone(),
                access: harness.state.access.clone(),
            },
            false,
        );

        let outcome = installer
            .complete(&installation_request())
            .await
            .expect("the installation completes");
        assert_eq!(outcome.eggs, ["vanilla"]);

        let eggs = harness.state.eggs.list_eggs().await.expect("lists eggs");
        assert_eq!(eggs.len(), 1, "the chosen egg is in the egg library");
        assert_eq!(eggs[0].identifier(), "vanilla");
        let variables = harness
            .state
            .eggs
            .list_variables(eggs[0].id())
            .await
            .expect("lists variables");
        assert_eq!(variables.len(), 1);
        assert_eq!(variables[0].env_variable(), "JAVA_VERSION");

        FileEggCatalog::new(catalog_path, harness.state.egg_catalog.clone())
            .install("vanilla")
            .await
            .expect("re-running the catalog install is idempotent");
        assert_eq!(
            harness
                .state
                .eggs
                .list_eggs()
                .await
                .expect("lists eggs")
                .len(),
            1,
            "re-running does not duplicate the egg"
        );
    }
}
