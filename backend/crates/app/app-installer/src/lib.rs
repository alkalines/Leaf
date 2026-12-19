//! `InstallerService`: the first-run installer flow.

use std::collections::BTreeSet;
use std::sync::Arc;

use app_access::AccessService;
use app_auth::{AuthService, RegisterInput};
use domain_installer::{
    CacheConfig, CatalogCategory, DatabaseConfig, DatabaseProvisioner, EggCatalog,
    EnvironmentConfig, EnvironmentWriter, InstallationMarker, InstallationOutcome,
    InstallationRequest, InstallerStep, QueueConfig, RequirementsProbe, RequirementsReport,
    SUPPORTED_LANGUAGES, SessionConfig,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::RoleId;
use tokio::sync::Mutex;

/// The ports the installer use cases need.
pub struct InstallerPorts {
    /// The installation marker.
    pub marker: Arc<dyn InstallationMarker>,
    /// The runtime requirement checks.
    pub requirements: Arc<dyn RequirementsProbe>,
    /// Database validation and migrations.
    pub database: Arc<dyn DatabaseProvisioner>,
    /// The environment configuration writer.
    pub environment: Arc<dyn EnvironmentWriter>,
    /// The egg catalog and egg installation.
    pub eggs: Arc<dyn EggCatalog>,
    /// Account creation for the first Root Admin.
    pub auth: Arc<AuthService>,
    /// Root Admin role assignment.
    pub access: Arc<AccessService>,
}

/// What the installer status reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallerStatus {
    /// The steps, in order.
    pub steps: Vec<InstallerStep>,
    /// The languages the installer offers.
    pub languages: Vec<String>,
    /// The current requirement check results.
    pub requirements: RequirementsReport,
}

/// The first-run installer use cases.
pub struct InstallerService {
    ports: InstallerPorts,
    demo_mode: bool,
    completion: Mutex<()>,
}

impl InstallerService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(ports: InstallerPorts, demo_mode: bool) -> Self {
        Self {
            ports,
            demo_mode,
            completion: Mutex::new(()),
        }
    }

    /// Whether the installer is reachable: the panel is not installed and not
    /// in demo mode.
    ///
    /// # Errors
    ///
    /// Propagates the marker read failure.
    pub async fn available(&self) -> Result<bool, DomainError> {
        if self.demo_mode {
            return Ok(false);
        }
        Ok(!self.ports.marker.is_installed().await?)
    }

    async fn ensure_available(&self) -> Result<(), DomainError> {
        if self.available().await? {
            Ok(())
        } else {
            Err(DomainError::not_found("installer"))
        }
    }

    /// The installer status: steps, languages, and the requirement results.
    ///
    /// # Errors
    ///
    /// Returns `404` once the panel is installed or in demo mode, and
    /// propagates the marker or probe failure.
    pub async fn status(&self) -> Result<InstallerStatus, DomainError> {
        self.ensure_available().await?;
        let requirements = self.requirements().await?;

        Ok(InstallerStatus {
            steps: InstallerStep::ALL.to_vec(),
            languages: SUPPORTED_LANGUAGES
                .iter()
                .map(|language| (*language).to_owned())
                .collect(),
            requirements,
        })
    }

    /// Run the requirement checks.
    ///
    /// # Errors
    ///
    /// Returns `404` once the panel is installed or in demo mode, and
    /// propagates the marker or probe failure.
    pub async fn requirements(&self) -> Result<RequirementsReport, DomainError> {
        self.ensure_available().await?;
        Ok(RequirementsReport::new(
            self.ports.requirements.check().await?,
        ))
    }

    /// Advance past the requirements step, refusing while a check fails.
    ///
    /// # Errors
    ///
    /// Returns `404` when unavailable and `422` listing the missing
    /// requirements.
    pub async fn advance_requirements(&self) -> Result<InstallerStep, DomainError> {
        let report = self.requirements().await?;
        ensure_requirements(&report)?;
        Ok(InstallerStep::Environment)
    }

    /// Validate the environment step.
    ///
    /// # Errors
    ///
    /// Returns `404` when unavailable and `422` for an invalid configuration.
    pub async fn validate_environment(
        &self,
        config: &EnvironmentConfig,
    ) -> Result<InstallerStep, DomainError> {
        self.ensure_available().await?;
        config.validate()?;
        Ok(InstallerStep::Database)
    }

    /// Validate the database step by connecting to the database.
    ///
    /// # Errors
    ///
    /// Returns `404` when unavailable and `422` when the connection fails.
    pub async fn validate_database(
        &self,
        config: &DatabaseConfig,
    ) -> Result<InstallerStep, DomainError> {
        self.ensure_available().await?;
        self.check_database(config).await?;
        Ok(InstallerStep::Content)
    }

    /// The egg catalog grouped by category.
    ///
    /// # Errors
    ///
    /// Returns `404` when unavailable and propagates the catalog failure.
    pub async fn catalog(&self) -> Result<Vec<CatalogCategory>, DomainError> {
        self.ensure_available().await?;
        self.ports.eggs.catalog().await
    }

    /// Validate the initial content step: every chosen egg must exist in the
    /// catalog.
    ///
    /// # Errors
    ///
    /// Returns `404` when unavailable, `422` for an unknown egg, and
    /// propagates the catalog failure.
    pub async fn validate_content(&self, egg_ids: &[String]) -> Result<InstallerStep, DomainError> {
        self.ensure_available().await?;
        self.check_eggs(egg_ids).await?;
        Ok(InstallerStep::Cache)
    }

    /// Validate the cache step.
    ///
    /// # Errors
    ///
    /// Returns `404` when unavailable and `422` for an invalid configuration.
    pub async fn validate_cache(&self, config: &CacheConfig) -> Result<InstallerStep, DomainError> {
        self.ensure_available().await?;
        config.validate()?;
        Ok(InstallerStep::Queue)
    }

    /// Validate the queue step.
    ///
    /// # Errors
    ///
    /// Returns `404` when unavailable and `422` for an invalid configuration.
    pub async fn validate_queue(&self, config: &QueueConfig) -> Result<InstallerStep, DomainError> {
        self.ensure_available().await?;
        config.validate()?;
        Ok(InstallerStep::Session)
    }

    /// Validate the session step.
    ///
    /// # Errors
    ///
    /// Returns `404` when unavailable and `422` for an invalid configuration.
    pub async fn validate_session(
        &self,
        config: &SessionConfig,
    ) -> Result<InstallerStep, DomainError> {
        self.ensure_available().await?;
        config.validate()?;
        Ok(InstallerStep::Admin)
    }

    /// Run the complete installation: write the environment configuration, run
    /// migrations, create the first Root Admin, start installing the chosen
    /// eggs, and only then mark the panel installed.
    ///
    /// # Errors
    ///
    /// Returns `404` once installed or in demo mode, `422` when a requirement,
    /// database connection, or chosen egg fails validation, and propagates any
    /// step failure. The panel stays uninstalled until the marker is written.
    pub async fn complete(
        &self,
        request: &InstallationRequest,
    ) -> Result<InstallationOutcome, DomainError> {
        let _guard = self.completion.lock().await;
        self.ensure_available().await?;

        request.environment.validate()?;
        request.cache.validate()?;
        request.queue.validate()?;
        request.session.validate()?;
        let report = self.requirements().await?;
        ensure_requirements(&report)?;
        self.check_database(&request.database).await?;
        self.check_eggs(&request.eggs).await?;

        self.ports
            .environment
            .write(&request.environment_document())
            .await?;
        self.ports.database.migrate(&request.database).await?;

        let user = self
            .ports
            .auth
            .register_account(RegisterInput {
                email: request.admin.email().to_owned(),
                username: request.admin.username().map(ToOwned::to_owned),
                password: request.admin.password().to_owned(),
                display_name: request.admin.display_name().map(ToOwned::to_owned),
                captcha_response: None,
            })
            .await?;
        let role = self.ports.access.ensure_root_admin(RoleId::new()).await?;
        self.ports
            .access
            .assign_root_admin(
                domain_audit::AuditContext::user(user.id()),
                user.id(),
                role.id(),
            )
            .await?;

        for egg_id in &request.eggs {
            self.ports.eggs.install(egg_id).await?;
        }

        self.ports.marker.mark_installed().await?;

        Ok(InstallationOutcome {
            admin_user_id: user.id(),
            eggs: request.eggs.clone(),
        })
    }

    async fn check_database(&self, config: &DatabaseConfig) -> Result<(), DomainError> {
        self.ports.database.validate(config).await.map_err(|error| {
            DomainError::validation("database", format!("connection failed: {error}"))
        })
    }

    async fn check_eggs(&self, egg_ids: &[String]) -> Result<(), DomainError> {
        if egg_ids.is_empty() {
            return Ok(());
        }
        let catalog = self.ports.eggs.catalog().await?;
        let known: BTreeSet<&str> = catalog
            .iter()
            .flat_map(|category| category.eggs.iter().map(|egg| egg.id.as_str()))
            .collect();
        for egg_id in egg_ids {
            if !known.contains(egg_id.as_str()) {
                return Err(DomainError::validation(
                    "eggs",
                    format!("unknown egg `{egg_id}`"),
                ));
            }
        }
        Ok(())
    }
}

fn ensure_requirements(report: &RequirementsReport) -> Result<(), DomainError> {
    if report.passed() {
        return Ok(());
    }

    Err(DomainError::validation(
        "requirements",
        format!("missing requirements: {}", report.missing_keys().join(", ")),
    ))
}
