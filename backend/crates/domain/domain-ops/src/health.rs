//! Health check model, configuration, and the system probe port.

use async_trait::async_trait;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

/// One check the panel runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthCheckKind {
    /// Debug mode is enabled in production.
    DebugMode,
    /// The panel environment is configured.
    Environment,
    /// The panel cache answers.
    Cache,
    /// The panel database answers.
    Database,
    /// The database driver is available.
    DatabaseDriver,
    /// The runtime version and compiled extensions are adequate.
    Runtime,
    /// The job queue backend answers.
    Queue,
    /// The scheduler ran within its window.
    Scheduler,
    /// Used disk space is below the configured threshold.
    Disk,
    /// The panel's writable paths accept writes.
    WritablePaths,
    /// Every migration is applied.
    Migrations,
    /// The installation marker exists.
    InstallationMarker,
    /// An account holds the Root Admin role.
    RootAdmin,
    /// The panel has an application encryption key.
    EncryptionKey,
    /// The panel version is reported.
    Version,
    /// Every node reports a compatible software version.
    NodeVersions,
}

impl HealthCheckKind {
    /// Every check, in display order.
    pub const ALL: &'static [Self] = &[
        Self::DebugMode,
        Self::Environment,
        Self::Cache,
        Self::Database,
        Self::DatabaseDriver,
        Self::Runtime,
        Self::Queue,
        Self::Scheduler,
        Self::Disk,
        Self::WritablePaths,
        Self::Migrations,
        Self::InstallationMarker,
        Self::RootAdmin,
        Self::EncryptionKey,
        Self::Version,
        Self::NodeVersions,
    ];

    /// The stable wire identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DebugMode => "debug_mode",
            Self::Environment => "environment",
            Self::Cache => "cache",
            Self::Database => "database",
            Self::DatabaseDriver => "database_driver",
            Self::Runtime => "runtime",
            Self::Queue => "queue",
            Self::Scheduler => "scheduler",
            Self::Disk => "disk",
            Self::WritablePaths => "writable_paths",
            Self::Migrations => "migrations",
            Self::InstallationMarker => "installation_marker",
            Self::RootAdmin => "root_admin",
            Self::EncryptionKey => "encryption_key",
            Self::Version => "version",
            Self::NodeVersions => "node_versions",
        }
    }

    /// The human-readable title.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::DebugMode => "Debug mode",
            Self::Environment => "Environment",
            Self::Cache => "Cache",
            Self::Database => "Database",
            Self::DatabaseDriver => "Database driver",
            Self::Runtime => "Runtime",
            Self::Queue => "Queue",
            Self::Scheduler => "Scheduler",
            Self::Disk => "Disk space",
            Self::WritablePaths => "Writable paths",
            Self::Migrations => "Migrations",
            Self::InstallationMarker => "Installation marker",
            Self::RootAdmin => "Root admin",
            Self::EncryptionKey => "Encryption key",
            Self::Version => "Version",
            Self::NodeVersions => "Node versions",
        }
    }
}

/// The outcome of one check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthStatus {
    /// The check passed.
    Ok,
    /// The check passed with a warning.
    Warning,
    /// The check failed.
    Failed,
    /// The check did not apply.
    Skipped,
}

impl HealthStatus {
    /// The stable wire value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Warning => "warning",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
        }
    }
}

/// The result of one health check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthCheck {
    kind: HealthCheckKind,
    status: HealthStatus,
    message: String,
}

impl HealthCheck {
    /// Build a check result.
    #[must_use]
    pub fn new(kind: HealthCheckKind, status: HealthStatus, message: impl Into<String>) -> Self {
        Self {
            kind,
            status,
            message: message.into(),
        }
    }

    /// Build a passing check.
    #[must_use]
    pub fn ok(kind: HealthCheckKind, message: impl Into<String>) -> Self {
        Self::new(kind, HealthStatus::Ok, message)
    }

    /// Build a failing check.
    #[must_use]
    pub fn failed(kind: HealthCheckKind, message: impl Into<String>) -> Self {
        Self::new(kind, HealthStatus::Failed, message)
    }

    /// Build a skipped check.
    #[must_use]
    pub fn skipped(kind: HealthCheckKind, message: impl Into<String>) -> Self {
        Self::new(kind, HealthStatus::Skipped, message)
    }

    /// The check identifier.
    #[must_use]
    pub fn kind(&self) -> HealthCheckKind {
        self.kind
    }

    /// The check outcome.
    #[must_use]
    pub fn status(&self) -> HealthStatus {
        self.status
    }

    /// The explanation shown beside the check.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

/// The complete health report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthReport {
    status: HealthStatus,
    checks: Vec<HealthCheck>,
    checked_at: Timestamp,
}

impl HealthReport {
    /// Combine check results into one report, failing the whole report when
    /// any check failed.
    #[must_use]
    pub fn new(checks: Vec<HealthCheck>, checked_at: Timestamp) -> Self {
        let status = if checks
            .iter()
            .any(|check| check.status == HealthStatus::Failed)
        {
            HealthStatus::Failed
        } else if checks
            .iter()
            .any(|check| check.status == HealthStatus::Warning)
        {
            HealthStatus::Warning
        } else {
            HealthStatus::Ok
        };
        Self {
            status,
            checks,
            checked_at,
        }
    }

    /// The overall status.
    #[must_use]
    pub fn status(&self) -> HealthStatus {
        self.status
    }

    /// Every check result.
    #[must_use]
    pub fn checks(&self) -> &[HealthCheck] {
        &self.checks
    }

    /// When the checks ran.
    #[must_use]
    pub fn checked_at(&self) -> Timestamp {
        self.checked_at
    }
}

/// Disk capacity reported for the panel's data directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskSpace {
    /// Total bytes on the filesystem.
    pub total_bytes: u64,
    /// Free bytes available to the panel.
    pub free_bytes: u64,
}

impl DiskSpace {
    /// The free percentage, rounded down.
    #[must_use]
    pub fn free_percent(&self) -> u8 {
        if self.total_bytes == 0 {
            return 0;
        }
        let free = u128::from(self.free_bytes.min(self.total_bytes));
        let total = u128::from(self.total_bytes);
        u8::try_from(free * 100 / total).unwrap_or(u8::MAX)
    }
}

/// What the panel runtime reports about itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeInfo {
    /// The runtime version.
    pub version: String,
    /// The extensions or capabilities compiled into the runtime.
    pub extensions: Vec<String>,
}

/// The panel configuration the health checks compare against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthConfig {
    /// The panel environment (`production`, `local`, ...).
    pub environment: String,
    /// Whether debug mode is enabled.
    pub debug: bool,
    /// Whether an application encryption key is configured.
    pub encryption_key_present: bool,
    /// The panel version.
    pub panel_version: String,
    /// The oldest node software version accepted.
    pub minimum_node_version: String,
    /// The oldest runtime version accepted.
    pub minimum_runtime_version: String,
    /// Extensions the runtime must include.
    pub required_extensions: Vec<String>,
    /// How long the scheduler may stay silent, in seconds.
    pub scheduler_window_seconds: i64,
    /// The lowest acceptable free disk percentage.
    pub disk_free_percent_threshold: u8,
}

impl Default for HealthConfig {
    fn default() -> Self {
        Self {
            environment: "production".to_owned(),
            debug: false,
            encryption_key_present: true,
            panel_version: env!("CARGO_PKG_VERSION").to_owned(),
            minimum_node_version: "0.0.0".to_owned(),
            minimum_runtime_version: "0.0.0".to_owned(),
            required_extensions: vec!["postgres".to_owned()],
            scheduler_window_seconds: 300,
            disk_free_percent_threshold: 5,
        }
    }
}

/// System probes behind the health checks.
///
/// Each method returns a user-facing failure message on `Err`, so the service
/// can show the adapter's reason without leaking types.
#[async_trait]
pub trait HealthProbe: Send + Sync {
    /// Round-trip a value through the panel cache.
    async fn cache(&self) -> Result<(), String>;

    /// Ping the panel database.
    async fn database(&self) -> Result<(), String>;

    /// Report the database driver in use.
    async fn database_driver(&self) -> Result<String, String>;

    /// Check the job queue backend.
    async fn queue(&self) -> Result<(), String>;

    /// When the scheduler last ran, when known.
    async fn scheduler_last_run(&self) -> Result<Option<Timestamp>, String>;

    /// Read the disk capacity of the panel's data directory.
    async fn disk(&self) -> Result<DiskSpace, String>;

    /// Check that every configured writable path accepts writes.
    async fn writable_paths(&self) -> Result<(), String>;

    /// Check that every migration is applied.
    async fn migrations(&self) -> Result<(), String>;

    /// Whether the installation marker exists.
    async fn installation_marker(&self) -> Result<bool, String>;

    /// Report the runtime version and compiled extensions.
    async fn runtime(&self) -> Result<RuntimeInfo, String>;
}
