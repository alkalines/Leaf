//! Installer values: the steps the installer walks, the configuration each step
//! validates, and the environment document completion writes.

use std::str::FromStr;

use domain_users::{Email, Username};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;
use serde::{Deserialize, Serialize};
use url::Url;

/// The languages the installer offers as the installation default.
pub const SUPPORTED_LANGUAGES: &[&str] = leaf_kernel::language::SUPPORTED_LANGUAGES;

/// The longest panel name the installer accepts.
const MAX_PANEL_NAME_LENGTH: usize = 100;
/// The longest a session may live, in minutes (one year).
const MAX_SESSION_LIFETIME_MINUTES: u32 = 525_600;
/// The default Redis port when the cache or queue driver names no port.
const DEFAULT_REDIS_PORT: u16 = 6379;

/// One step in the installer's walk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallerStep {
    /// Runtime checks that must pass before the installer advances.
    Requirements,
    /// Panel name, URL, environment, timezone, and language.
    Environment,
    /// Database connection settings, validated by connecting.
    Database,
    /// Eggs to install from the catalog.
    Content,
    /// Cache driver configuration.
    Cache,
    /// Queue driver configuration.
    Queue,
    /// Session driver configuration.
    Session,
    /// The first Root Admin account.
    Admin,
}

impl InstallerStep {
    /// Every step, in the order the installer walks them.
    pub const ALL: [Self; 8] = [
        Self::Requirements,
        Self::Environment,
        Self::Database,
        Self::Content,
        Self::Cache,
        Self::Queue,
        Self::Session,
        Self::Admin,
    ];

    /// The step's stable identifier, as the API names it.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Requirements => "requirements",
            Self::Environment => "environment",
            Self::Database => "database",
            Self::Content => "content",
            Self::Cache => "cache",
            Self::Queue => "queue",
            Self::Session => "session",
            Self::Admin => "admin",
        }
    }

    /// The step's human-readable title.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Requirements => "Requirements",
            Self::Environment => "Environment",
            Self::Database => "Database",
            Self::Content => "Initial content",
            Self::Cache => "Cache",
            Self::Queue => "Queue",
            Self::Session => "Session",
            Self::Admin => "Administrator",
        }
    }
}

/// One runtime requirement check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Requirement {
    /// The check's stable identifier.
    pub key: String,
    /// The human-readable description.
    pub label: String,
    /// Whether the check passed.
    pub passed: bool,
    /// What is missing when the check failed.
    pub detail: Option<String>,
}

impl Requirement {
    /// A requirement that passed.
    #[must_use]
    pub fn passed(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            passed: true,
            detail: None,
        }
    }

    /// A requirement that failed, naming what is missing.
    #[must_use]
    pub fn failed(
        key: impl Into<String>,
        label: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            passed: false,
            detail: Some(detail.into()),
        }
    }
}

/// The outcome of running every requirement check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequirementsReport {
    /// Every check, in the order the probe reported them.
    pub requirements: Vec<Requirement>,
}

impl RequirementsReport {
    /// Wrap the probe's checks.
    #[must_use]
    pub fn new(requirements: Vec<Requirement>) -> Self {
        Self { requirements }
    }

    /// Whether every check passed.
    #[must_use]
    pub fn passed(&self) -> bool {
        self.requirements
            .iter()
            .all(|requirement| requirement.passed)
    }

    /// The failing checks.
    #[must_use]
    pub fn missing(&self) -> Vec<&Requirement> {
        self.requirements
            .iter()
            .filter(|requirement| !requirement.passed)
            .collect()
    }

    /// The keys of the failing checks.
    #[must_use]
    pub fn missing_keys(&self) -> Vec<String> {
        self.missing()
            .into_iter()
            .map(|requirement| requirement.key.clone())
            .collect()
    }
}

/// The environment step's configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvironmentConfig {
    panel_name: String,
    panel_url: String,
    environment: String,
    debug: bool,
    timezone: String,
    language: String,
}

impl EnvironmentConfig {
    /// Validate the environment configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank name, an invalid URL, an
    /// unknown environment, an unknown timezone, or a language without a
    /// catalog.
    pub fn new(
        panel_name: impl Into<String>,
        panel_url: impl Into<String>,
        environment: impl Into<String>,
        debug: bool,
        timezone: impl Into<String>,
        language: impl Into<String>,
    ) -> Result<Self, DomainError> {
        let panel_name = panel_name.into().trim().to_owned();
        if panel_name.is_empty() {
            return Err(DomainError::validation("panel_name", "blank"));
        }
        if panel_name.chars().count() > MAX_PANEL_NAME_LENGTH {
            return Err(DomainError::validation(
                "panel_name",
                format!("longer than {MAX_PANEL_NAME_LENGTH} characters"),
            ));
        }

        let panel_url = panel_url.into().trim().to_owned();
        let parsed = Url::parse(&panel_url)
            .map_err(|error| DomainError::validation("panel_url", error.to_string()))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(DomainError::validation(
                "panel_url",
                "must use http or https",
            ));
        }
        if parsed.host_str().is_none() {
            return Err(DomainError::validation("panel_url", "missing host"));
        }

        let environment = environment.into().trim().to_lowercase();
        if !matches!(environment.as_str(), "production" | "development") {
            return Err(DomainError::validation(
                "environment",
                "must be production or development",
            ));
        }

        let timezone = timezone.into().trim().to_owned();
        if timezone.is_empty() {
            return Err(DomainError::validation("timezone", "blank"));
        }
        jiff::tz::TimeZone::get(&timezone)
            .map_err(|_| DomainError::validation("timezone", "unknown timezone"))?;

        let language = language.into().trim().to_owned();
        if !leaf_kernel::language::is_supported_language(&language) {
            return Err(DomainError::validation(
                "language",
                format!("no catalog for `{language}`"),
            ));
        }

        Ok(Self {
            panel_name,
            panel_url,
            environment,
            debug,
            timezone,
            language,
        })
    }

    /// Re-check the invariants of an existing configuration, including one
    /// built through deserialization rather than [`EnvironmentConfig::new`].
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for the same failures as
    /// [`EnvironmentConfig::new`].
    pub fn validate(&self) -> Result<(), DomainError> {
        Self::new(
            self.panel_name.clone(),
            self.panel_url.clone(),
            self.environment.clone(),
            self.debug,
            self.timezone.clone(),
            self.language.clone(),
        )
        .map(|_| ())
    }

    /// The panel name.
    #[must_use]
    pub fn panel_name(&self) -> &str {
        &self.panel_name
    }

    /// The panel's public URL.
    #[must_use]
    pub fn panel_url(&self) -> &str {
        &self.panel_url
    }

    /// `production` or `development`.
    #[must_use]
    pub fn environment(&self) -> &str {
        &self.environment
    }

    /// Whether debug mode is on.
    #[must_use]
    pub fn debug(&self) -> bool {
        self.debug
    }

    /// The IANA timezone.
    #[must_use]
    pub fn timezone(&self) -> &str {
        &self.timezone
    }

    /// The installation default language.
    #[must_use]
    pub fn language(&self) -> &str {
        &self.language
    }
}

/// The database step's connection settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatabaseConfig {
    host: String,
    port: u16,
    database: String,
    username: String,
    password: String,
}

impl DatabaseConfig {
    /// Validate the database connection settings.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank host, database, or
    /// username, a port of zero, or a database name with characters a
    /// connection URL cannot carry safely.
    pub fn new(
        host: impl Into<String>,
        port: u16,
        database: impl Into<String>,
        username: impl Into<String>,
        password: impl Into<String>,
    ) -> Result<Self, DomainError> {
        let host = host.into().trim().to_owned();
        if host.is_empty() || host.chars().any(char::is_whitespace) || host.contains('/') {
            return Err(DomainError::validation("host", "invalid database host"));
        }
        if port == 0 {
            return Err(DomainError::validation("port", "must not be zero"));
        }
        let database = database.into().trim().to_owned();
        if database.is_empty()
            || !database
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            return Err(DomainError::validation(
                "database",
                "only letters, digits, underscores, and hyphens",
            ));
        }
        let username = username.into().trim().to_owned();
        if username.is_empty() {
            return Err(DomainError::validation("username", "blank"));
        }
        let password = password.into();

        let config = Self {
            host,
            port,
            database,
            username,
            password,
        };
        config.build_url()?;

        Ok(config)
    }

    fn build_url(&self) -> Result<Url, DomainError> {
        let mut url = Url::parse("postgres://localhost")
            .map_err(|error| DomainError::validation("database", error.to_string()))?;
        url.set_username(&self.username)
            .map_err(|()| DomainError::validation("username", "invalid database username"))?;
        url.set_password(if self.password.is_empty() {
            None
        } else {
            Some(&self.password)
        })
        .map_err(|()| DomainError::validation("password", "invalid database password"))?;
        url.set_host(Some(&self.host))
            .map_err(|_| DomainError::validation("host", "invalid database host"))?;
        url.set_port(Some(self.port))
            .map_err(|()| DomainError::validation("port", "invalid database port"))?;
        url.set_path(&format!("/{}", self.database));

        Ok(url)
    }

    /// The Postgres connection URL, with credentials percent-encoded.
    #[must_use]
    pub fn connection_url(&self) -> String {
        self.build_url()
            .map_or_else(|_| String::new(), |url| url.to_string())
    }

    /// The database host.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The database port.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The database name.
    #[must_use]
    pub fn database(&self) -> &str {
        &self.database
    }

    /// The database username.
    #[must_use]
    pub fn username(&self) -> &str {
        &self.username
    }
}

/// The cache step's configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheConfig {
    driver: String,
    host: Option<String>,
    port: Option<u16>,
}

impl CacheConfig {
    /// Validate the cache configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unknown driver, a Redis
    /// driver without a host, or a port of zero.
    pub fn new(
        driver: impl Into<String>,
        host: Option<String>,
        port: Option<u16>,
    ) -> Result<Self, DomainError> {
        let driver = driver.into();
        let driver = normalize_driver("driver", &driver, &["database", "file", "memory", "redis"])?;
        let host = host
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        let port = if driver == "redis" {
            if host.is_none() {
                return Err(DomainError::validation("host", "redis needs a host"));
            }
            Some(validated_port(port.unwrap_or(DEFAULT_REDIS_PORT))?)
        } else {
            None
        };

        Ok(Self { driver, host, port })
    }

    /// Re-check the invariants of an existing configuration, including one
    /// built through deserialization rather than [`CacheConfig::new`].
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for the same failures as
    /// [`CacheConfig::new`].
    pub fn validate(&self) -> Result<(), DomainError> {
        Self::new(self.driver.clone(), self.host.clone(), self.port).map(|_| ())
    }

    /// The cache driver.
    #[must_use]
    pub fn driver(&self) -> &str {
        &self.driver
    }

    /// The Redis host, when the driver is Redis.
    #[must_use]
    pub fn host(&self) -> Option<&str> {
        self.host.as_deref()
    }

    /// The Redis port, when the driver is Redis.
    #[must_use]
    pub fn port(&self) -> Option<u16> {
        self.port
    }
}

/// The queue step's configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueConfig {
    driver: String,
    host: Option<String>,
    port: Option<u16>,
}

impl QueueConfig {
    /// Validate the queue configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unknown driver, a Redis
    /// driver without a host, or a port of zero.
    pub fn new(
        driver: impl Into<String>,
        host: Option<String>,
        port: Option<u16>,
    ) -> Result<Self, DomainError> {
        let driver = driver.into();
        let driver = normalize_driver("driver", &driver, &["database", "redis", "sync"])?;
        let host = host
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        let port = if driver == "redis" {
            if host.is_none() {
                return Err(DomainError::validation("host", "redis needs a host"));
            }
            Some(validated_port(port.unwrap_or(DEFAULT_REDIS_PORT))?)
        } else {
            None
        };

        Ok(Self { driver, host, port })
    }

    /// Re-check the invariants of an existing configuration, including one
    /// built through deserialization rather than [`QueueConfig::new`].
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for the same failures as
    /// [`QueueConfig::new`].
    pub fn validate(&self) -> Result<(), DomainError> {
        Self::new(self.driver.clone(), self.host.clone(), self.port).map(|_| ())
    }

    /// The queue driver.
    #[must_use]
    pub fn driver(&self) -> &str {
        &self.driver
    }

    /// The Redis host, when the driver is Redis.
    #[must_use]
    pub fn host(&self) -> Option<&str> {
        self.host.as_deref()
    }

    /// The Redis port, when the driver is Redis.
    #[must_use]
    pub fn port(&self) -> Option<u16> {
        self.port
    }
}

/// The session step's configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionConfig {
    driver: String,
    lifetime_minutes: u32,
}

impl SessionConfig {
    /// Validate the session configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unknown driver or a lifetime
    /// outside one minute to one year.
    pub fn new(driver: impl Into<String>, lifetime_minutes: u32) -> Result<Self, DomainError> {
        let driver = driver.into();
        let driver = normalize_driver("driver", &driver, &["database", "file", "cookie", "redis"])?;
        if lifetime_minutes == 0 || lifetime_minutes > MAX_SESSION_LIFETIME_MINUTES {
            return Err(DomainError::validation(
                "lifetime_minutes",
                format!("must be between 1 and {MAX_SESSION_LIFETIME_MINUTES}"),
            ));
        }

        Ok(Self {
            driver,
            lifetime_minutes,
        })
    }

    /// Re-check the invariants of an existing configuration, including one
    /// built through deserialization rather than [`SessionConfig::new`].
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for the same failures as
    /// [`SessionConfig::new`].
    pub fn validate(&self) -> Result<(), DomainError> {
        Self::new(self.driver.clone(), self.lifetime_minutes).map(|_| ())
    }
    /// The session driver.
    #[must_use]
    pub fn driver(&self) -> &str {
        &self.driver
    }

    /// How long a session stays valid, in minutes.
    #[must_use]
    pub fn lifetime_minutes(&self) -> u32 {
        self.lifetime_minutes
    }
}

/// The first Root Admin account the installer creates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminAccount {
    email: String,
    username: Option<String>,
    password: String,
    display_name: Option<String>,
}

impl AdminAccount {
    /// Validate the account fields.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a malformed email or username,
    /// a blank password, or a blank display name.
    pub fn new(
        email: impl Into<String>,
        username: Option<String>,
        password: impl Into<String>,
        display_name: Option<String>,
    ) -> Result<Self, DomainError> {
        let email = Email::from_str(&email.into())?;
        let username = match username {
            Some(text) => Some(Username::from_str(&text)?.as_str().to_owned()),
            None => None,
        };
        let password = password.into();
        if password.is_empty() {
            return Err(DomainError::validation("password", "blank"));
        }
        let display_name = match display_name {
            Some(text) => {
                let trimmed = text.trim().to_owned();
                if trimmed.is_empty() {
                    return Err(DomainError::validation("display_name", "blank"));
                }
                Some(trimmed)
            }
            None => None,
        };

        Ok(Self {
            email: email.as_str().to_owned(),
            username,
            password,
            display_name,
        })
    }

    /// The account's email.
    #[must_use]
    pub fn email(&self) -> &str {
        &self.email
    }

    /// The account's username, when chosen.
    #[must_use]
    pub fn username(&self) -> Option<&str> {
        self.username.as_deref()
    }

    /// The password as typed.
    #[must_use]
    pub fn password(&self) -> &str {
        &self.password
    }

    /// The display name, when supplied.
    #[must_use]
    pub fn display_name(&self) -> Option<&str> {
        self.display_name.as_deref()
    }
}

/// One egg in the installer's catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogEgg {
    /// The catalog's stable egg identifier.
    pub id: String,
    /// The egg's name.
    pub name: String,
    /// The egg's description.
    pub description: String,
}

/// A category of catalog eggs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogCategory {
    /// The category name.
    pub name: String,
    /// The eggs in the category.
    pub eggs: Vec<CatalogEgg>,
}

/// The complete installation the installer runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallationRequest {
    /// The environment step's configuration.
    pub environment: EnvironmentConfig,
    /// The database step's configuration.
    pub database: DatabaseConfig,
    /// The chosen catalog egg identifiers.
    pub eggs: Vec<String>,
    /// The cache step's configuration.
    pub cache: CacheConfig,
    /// The queue step's configuration.
    pub queue: QueueConfig,
    /// The session step's configuration.
    pub session: SessionConfig,
    /// The first Root Admin account.
    pub admin: AdminAccount,
}

impl InstallationRequest {
    /// Assemble the installation, trimming the chosen egg identifiers.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a chosen egg identifier is
    /// blank.
    pub fn new(
        environment: EnvironmentConfig,
        database: DatabaseConfig,
        eggs: Vec<String>,
        cache: CacheConfig,
        queue: QueueConfig,
        session: SessionConfig,
        admin: AdminAccount,
    ) -> Result<Self, DomainError> {
        let mut selected = Vec::with_capacity(eggs.len());
        for egg in eggs {
            let trimmed = egg.trim().to_owned();
            if trimmed.is_empty() {
                return Err(DomainError::validation("eggs", "blank egg identifier"));
            }
            selected.push(trimmed);
        }

        Ok(Self {
            environment,
            database,
            eggs: selected,
            cache,
            queue,
            session,
            admin,
        })
    }

    /// The environment document completion writes.
    #[must_use]
    pub fn environment_document(&self) -> EnvironmentDocument {
        EnvironmentDocument {
            panel_name: self.environment.panel_name().to_owned(),
            panel_url: self.environment.panel_url().to_owned(),
            environment: self.environment.environment().to_owned(),
            debug: self.environment.debug(),
            timezone: self.environment.timezone().to_owned(),
            language: self.environment.language().to_owned(),
            database_url: self.database.connection_url(),
            cache_driver: self.cache.driver().to_owned(),
            cache_host: self.cache.host().map(ToOwned::to_owned),
            cache_port: self.cache.port(),
            queue_driver: self.queue.driver().to_owned(),
            queue_host: self.queue.host().map(ToOwned::to_owned),
            queue_port: self.queue.port(),
            session_driver: self.session.driver().to_owned(),
            session_lifetime_minutes: self.session.lifetime_minutes(),
        }
    }
}

/// What completion produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallationOutcome {
    /// The created Root Admin account.
    pub admin_user_id: UserId,
    /// The catalog eggs the installer started installing.
    pub eggs: Vec<String>,
}

/// The environment configuration written when the installer completes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvironmentDocument {
    /// The panel name.
    pub panel_name: String,
    /// The panel's public URL.
    pub panel_url: String,
    /// `production` or `development`.
    pub environment: String,
    /// Whether debug mode is on.
    pub debug: bool,
    /// The IANA timezone.
    pub timezone: String,
    /// The installation default language.
    pub language: String,
    /// The Postgres connection URL.
    pub database_url: String,
    /// The cache driver.
    pub cache_driver: String,
    /// The Redis host, when the cache uses Redis.
    pub cache_host: Option<String>,
    /// The Redis port, when the cache uses Redis.
    pub cache_port: Option<u16>,
    /// The queue driver.
    pub queue_driver: String,
    /// The Redis host, when the queue uses Redis.
    pub queue_host: Option<String>,
    /// The Redis port, when the queue uses Redis.
    pub queue_port: Option<u16>,
    /// The session driver.
    pub session_driver: String,
    /// How long a session stays valid, in minutes.
    pub session_lifetime_minutes: u32,
}

impl EnvironmentDocument {
    /// Render the document as `KEY=value` lines for a dotenv file.
    #[must_use]
    pub fn to_dotenv(&self) -> String {
        let mut lines = vec![
            "# Written by the Leaf installer.".to_owned(),
            format!("PANEL_NAME={}", dotenv_value(&self.panel_name)),
            format!("PANEL_URL={}", dotenv_value(&self.panel_url)),
            format!("APP_ENV={}", dotenv_value(&self.environment)),
            format!("APP_DEBUG={}", self.debug),
            format!("APP_TIMEZONE={}", dotenv_value(&self.timezone)),
            format!("APP_LANGUAGE={}", dotenv_value(&self.language)),
            format!("DATABASE_URL={}", dotenv_value(&self.database_url)),
            format!("API_DATABASE_URL={}", dotenv_value(&self.database_url)),
            format!("CACHE_DRIVER={}", dotenv_value(&self.cache_driver)),
            format!("QUEUE_DRIVER={}", dotenv_value(&self.queue_driver)),
            format!("SESSION_DRIVER={}", dotenv_value(&self.session_driver)),
            format!("SESSION_LIFETIME_MINUTES={}", self.session_lifetime_minutes),
        ];
        if let Some(host) = &self.cache_host {
            lines.push(format!("CACHE_HOST={}", dotenv_value(host)));
        }
        if let Some(port) = self.cache_port {
            lines.push(format!("CACHE_PORT={port}"));
        }
        if let Some(host) = &self.queue_host {
            lines.push(format!("QUEUE_HOST={}", dotenv_value(host)));
        }
        if let Some(port) = self.queue_port {
            lines.push(format!("QUEUE_PORT={port}"));
        }
        let mut rendered = lines.join("\n");
        rendered.push('\n');
        rendered
    }
}

/// Quote a dotenv value when it carries characters the line format cannot hold
/// verbatim.
fn dotenv_value(value: &str) -> String {
    let needs_quotes = value.is_empty()
        || value
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '#' | '"' | '\'' | '=' | '\\' | '$' | '`'));
    if !needs_quotes {
        return value.to_owned();
    }

    let mut quoted = String::with_capacity(value.len() + 2);
    quoted.push('"');
    for character in value.chars() {
        match character {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}

fn normalize_driver(
    field: &'static str,
    driver: &str,
    allowed: &[&str],
) -> Result<String, DomainError> {
    let driver = driver.trim().to_lowercase();
    if !allowed.contains(&driver.as_str()) {
        return Err(DomainError::validation(
            field,
            format!("unknown driver `{driver}`"),
        ));
    }
    Ok(driver)
}

fn validated_port(port: u16) -> Result<u16, DomainError> {
    if port == 0 {
        return Err(DomainError::validation("port", "must not be zero"));
    }
    Ok(port)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_steps_are_ordered_from_requirements_to_admin() {
        let ids: Vec<&str> = InstallerStep::ALL.iter().map(|step| step.id()).collect();

        assert_eq!(
            ids,
            [
                "requirements",
                "environment",
                "database",
                "content",
                "cache",
                "queue",
                "session",
                "admin"
            ]
        );
    }

    #[test]
    fn the_installer_offers_the_panel_language_catalogs() {
        assert_eq!(SUPPORTED_LANGUAGES, ["en-US", "pt-BR"]);
        for language in ["en-US", "pt-BR"] {
            assert!(
                EnvironmentConfig::new(
                    "Leaf",
                    "https://panel.example.com",
                    "production",
                    false,
                    "UTC",
                    language
                )
                .is_ok(),
                "{language}"
            );
        }
        assert!(
            EnvironmentConfig::new(
                "Leaf",
                "https://panel.example.com",
                "production",
                false,
                "UTC",
                "en"
            )
            .is_err()
        );
    }

    #[test]
    fn an_environment_rejects_a_malformed_url_and_unknown_timezone() {
        assert!(
            EnvironmentConfig::new("Leaf", "not a url", "production", false, "UTC", "en-US")
                .is_err()
        );
        assert!(
            EnvironmentConfig::new(
                "Leaf",
                "https://panel.example.com",
                "production",
                false,
                "Mars/Olympus",
                "en-US"
            )
            .is_err()
        );
        assert!(
            EnvironmentConfig::new(
                "Leaf",
                "https://panel.example.com",
                "production",
                false,
                "UTC",
                "xx"
            )
            .is_err()
        );
    }

    #[test]
    fn a_database_url_encodes_credentials() {
        let config = DatabaseConfig::new("db.example.com", 5432, "leaf", "user", "p@ss word")
            .expect("valid database");

        assert_eq!(
            config.connection_url(),
            "postgres://user:p%40ss%20word@db.example.com:5432/leaf"
        );
    }

    #[test]
    fn redis_drivers_require_a_host_and_default_the_port() {
        assert!(CacheConfig::new("redis", None, None).is_err());
        let cache = CacheConfig::new("redis", Some("cache.internal".to_owned()), None)
            .expect("valid redis cache");
        assert_eq!(cache.port(), Some(6379));
        assert!(QueueConfig::new("sync", None, None).is_ok());
    }

    #[test]
    fn the_dotenv_quotes_values_with_special_characters() {
        let document = EnvironmentDocument {
            panel_name: "Leaf Panel".to_owned(),
            panel_url: "https://panel.example.com".to_owned(),
            environment: "production".to_owned(),
            debug: false,
            timezone: "UTC".to_owned(),
            language: "en-US".to_owned(),
            database_url: "postgres://leaf:leaf@localhost:5432/leaf".to_owned(),
            cache_driver: "database".to_owned(),
            cache_host: None,
            cache_port: None,
            queue_driver: "database".to_owned(),
            queue_host: None,
            queue_port: None,
            session_driver: "database".to_owned(),
            session_lifetime_minutes: 120,
        };

        let rendered = document.to_dotenv();

        assert!(rendered.contains("PANEL_NAME=\"Leaf Panel\"\n"));
        assert!(rendered.contains("APP_DEBUG=false\n"));
        assert!(rendered.contains("SESSION_LIFETIME_MINUTES=120\n"));
        assert!(rendered.contains("APP_LANGUAGE=en-US\n"));
    }
}
