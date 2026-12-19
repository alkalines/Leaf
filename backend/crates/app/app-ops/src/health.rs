//! `HealthService`: runs every panel health check and builds the report.

use std::sync::Arc;

use domain_access::{ROOT_ADMIN_ROLE_NAME, RoleRepository};
use domain_nodes::NodeRepository;
use domain_nodes::gateway::NodeGateway;
use domain_ops::{
    HealthCheck, HealthCheckKind, HealthConfig, HealthProbe, HealthReport, RuntimeInfo, Version,
};
use leaf_kernel::clock::Clock;

/// The ports the health checks read.
pub struct HealthPorts {
    /// System probes for cache, database, queue, disk, files, and runtime.
    pub probe: Arc<dyn HealthProbe>,
    /// Registered nodes.
    pub nodes: Arc<dyn NodeRepository>,
    /// Node agent calls, for each node's reported software version.
    pub gateway: Arc<dyn NodeGateway>,
    /// Roles, for the Root Admin check.
    pub roles: Arc<dyn RoleRepository>,
    /// The panel clock.
    pub clock: Arc<dyn Clock>,
    /// Configuration the checks compare against.
    pub config: HealthConfig,
}

/// Runs the panel health checks.
pub struct HealthService {
    ports: HealthPorts,
}

impl HealthService {
    /// Assemble the service over its ports.
    #[must_use]
    pub fn new(ports: HealthPorts) -> Self {
        Self { ports }
    }

    /// Run every check once and return the combined report.
    pub async fn run(&self) -> HealthReport {
        let now = self.ports.clock.now();
        let checks = vec![
            self.debug_mode_check(),
            self.environment_check(),
            self.cache_check().await,
            self.database_check().await,
            self.database_driver_check().await,
            self.runtime_check().await,
            self.queue_check().await,
            self.scheduler_check(now).await,
            self.disk_check().await,
            self.writable_paths_check().await,
            self.migrations_check().await,
            self.installation_marker_check().await,
            self.root_admin_check().await,
            self.encryption_key_check(),
            self.version_check(),
            self.node_versions_check().await,
        ];
        HealthReport::new(checks, now)
    }

    fn debug_mode_check(&self) -> HealthCheck {
        let config = &self.ports.config;
        if config.environment.eq_ignore_ascii_case("production") && config.debug {
            HealthCheck::failed(
                HealthCheckKind::DebugMode,
                "debug mode is enabled in production",
            )
        } else if config.debug {
            HealthCheck::ok(
                HealthCheckKind::DebugMode,
                "debug mode is enabled outside production",
            )
        } else {
            HealthCheck::ok(HealthCheckKind::DebugMode, "debug mode is disabled")
        }
    }

    fn environment_check(&self) -> HealthCheck {
        let environment = self.ports.config.environment.trim();
        if environment.is_empty() {
            HealthCheck::failed(
                HealthCheckKind::Environment,
                "the panel environment is not configured",
            )
        } else {
            HealthCheck::ok(
                HealthCheckKind::Environment,
                format!("environment: {environment}"),
            )
        }
    }

    async fn cache_check(&self) -> HealthCheck {
        match self.ports.probe.cache().await {
            Ok(()) => HealthCheck::ok(HealthCheckKind::Cache, "cache answers"),
            Err(message) => HealthCheck::failed(HealthCheckKind::Cache, message),
        }
    }

    async fn database_check(&self) -> HealthCheck {
        match self.ports.probe.database().await {
            Ok(()) => HealthCheck::ok(HealthCheckKind::Database, "database answers"),
            Err(message) => HealthCheck::failed(HealthCheckKind::Database, message),
        }
    }

    async fn database_driver_check(&self) -> HealthCheck {
        match self.ports.probe.database_driver().await {
            Ok(driver) => {
                HealthCheck::ok(HealthCheckKind::DatabaseDriver, format!("driver: {driver}"))
            }
            Err(message) => HealthCheck::failed(HealthCheckKind::DatabaseDriver, message),
        }
    }

    async fn runtime_check(&self) -> HealthCheck {
        match self.ports.probe.runtime().await {
            Ok(runtime) => self.evaluate_runtime(&runtime),
            Err(message) => HealthCheck::failed(HealthCheckKind::Runtime, message),
        }
    }

    fn evaluate_runtime(&self, runtime: &RuntimeInfo) -> HealthCheck {
        let config = &self.ports.config;
        if let Some(minimum) = Version::parse(&config.minimum_runtime_version) {
            let Some(actual) = Version::parse(&runtime.version) else {
                return HealthCheck::failed(
                    HealthCheckKind::Runtime,
                    format!(
                        "runtime version `{}` is not a dotted version",
                        runtime.version
                    ),
                );
            };
            if actual < minimum {
                return HealthCheck::failed(
                    HealthCheckKind::Runtime,
                    format!(
                        "runtime {} is older than {}",
                        runtime.version, config.minimum_runtime_version
                    ),
                );
            }
        }

        let missing: Vec<&str> = config
            .required_extensions
            .iter()
            .filter(|required| !runtime.extensions.contains(required))
            .map(String::as_str)
            .collect();
        if !missing.is_empty() {
            return HealthCheck::failed(
                HealthCheckKind::Runtime,
                format!("missing runtime extensions: {}", missing.join(", ")),
            );
        }

        let extensions = if runtime.extensions.is_empty() {
            "no extensions".to_owned()
        } else {
            runtime.extensions.join(", ")
        };
        HealthCheck::ok(
            HealthCheckKind::Runtime,
            format!("runtime {} with {extensions}", runtime.version),
        )
    }

    async fn queue_check(&self) -> HealthCheck {
        match self.ports.probe.queue().await {
            Ok(()) => HealthCheck::ok(HealthCheckKind::Queue, "queue answers"),
            Err(message) => HealthCheck::failed(HealthCheckKind::Queue, message),
        }
    }

    async fn scheduler_check(&self, now: jiff::Timestamp) -> HealthCheck {
        let window = self.ports.config.scheduler_window_seconds;
        match self.ports.probe.scheduler_last_run().await {
            Err(message) => HealthCheck::failed(HealthCheckKind::Scheduler, message),
            Ok(None) => HealthCheck::failed(HealthCheckKind::Scheduler, "scheduler has not run"),
            Ok(Some(last_run)) => {
                let age = now.as_second().saturating_sub(last_run.as_second()).max(0);
                if age > window {
                    HealthCheck::failed(
                        HealthCheckKind::Scheduler,
                        format!(
                            "scheduler last ran {age} seconds ago, beyond the {window} second window"
                        ),
                    )
                } else {
                    HealthCheck::ok(
                        HealthCheckKind::Scheduler,
                        format!("scheduler last ran {age} seconds ago"),
                    )
                }
            }
        }
    }

    async fn disk_check(&self) -> HealthCheck {
        let threshold = self.ports.config.disk_free_percent_threshold;
        match self.ports.probe.disk().await {
            Err(message) => HealthCheck::failed(HealthCheckKind::Disk, message),
            Ok(space) if space.total_bytes == 0 => {
                HealthCheck::failed(HealthCheckKind::Disk, "disk capacity is unknown")
            }
            Ok(space) => {
                let free = space.free_percent();
                if free < threshold {
                    HealthCheck::failed(
                        HealthCheckKind::Disk,
                        format!("{free}% free, below the {threshold}% threshold"),
                    )
                } else {
                    HealthCheck::ok(HealthCheckKind::Disk, format!("{free}% free"))
                }
            }
        }
    }

    async fn writable_paths_check(&self) -> HealthCheck {
        match self.ports.probe.writable_paths().await {
            Ok(()) => HealthCheck::ok(
                HealthCheckKind::WritablePaths,
                "every writable path accepts writes",
            ),
            Err(message) => HealthCheck::failed(HealthCheckKind::WritablePaths, message),
        }
    }

    async fn migrations_check(&self) -> HealthCheck {
        match self.ports.probe.migrations().await {
            Ok(()) => HealthCheck::ok(HealthCheckKind::Migrations, "every migration is applied"),
            Err(message) => HealthCheck::failed(HealthCheckKind::Migrations, message),
        }
    }

    async fn installation_marker_check(&self) -> HealthCheck {
        match self.ports.probe.installation_marker().await {
            Ok(true) => HealthCheck::ok(
                HealthCheckKind::InstallationMarker,
                "installation marker is present",
            ),
            Ok(false) => HealthCheck::failed(
                HealthCheckKind::InstallationMarker,
                "installation marker is missing",
            ),
            Err(message) => HealthCheck::failed(HealthCheckKind::InstallationMarker, message),
        }
    }

    async fn root_admin_check(&self) -> HealthCheck {
        match self.ports.roles.find_by_name(ROOT_ADMIN_ROLE_NAME).await {
            Err(error) => HealthCheck::failed(HealthCheckKind::RootAdmin, error.to_string()),
            Ok(None) => HealthCheck::failed(
                HealthCheckKind::RootAdmin,
                format!("the {ROOT_ADMIN_ROLE_NAME} role is missing"),
            ),
            Ok(Some(role)) => match self.ports.roles.assignment_count(role.id()).await {
                Err(error) => HealthCheck::failed(HealthCheckKind::RootAdmin, error.to_string()),
                Ok(0) => HealthCheck::failed(
                    HealthCheckKind::RootAdmin,
                    format!("no account holds {ROOT_ADMIN_ROLE_NAME}"),
                ),
                Ok(count) => HealthCheck::ok(
                    HealthCheckKind::RootAdmin,
                    format!("{count} account(s) hold {ROOT_ADMIN_ROLE_NAME}"),
                ),
            },
        }
    }

    fn encryption_key_check(&self) -> HealthCheck {
        if self.ports.config.encryption_key_present {
            HealthCheck::ok(
                HealthCheckKind::EncryptionKey,
                "application encryption key is configured",
            )
        } else {
            HealthCheck::failed(
                HealthCheckKind::EncryptionKey,
                "application encryption key is missing",
            )
        }
    }

    fn version_check(&self) -> HealthCheck {
        let version = self.ports.config.panel_version.trim();
        if version.is_empty() {
            HealthCheck::failed(HealthCheckKind::Version, "panel version is not configured")
        } else {
            HealthCheck::ok(HealthCheckKind::Version, format!("panel version {version}"))
        }
    }

    async fn node_versions_check(&self) -> HealthCheck {
        let nodes = match self.ports.nodes.list().await {
            Ok(nodes) => nodes,
            Err(error) => {
                return HealthCheck::failed(HealthCheckKind::NodeVersions, error.to_string());
            }
        };
        if nodes.is_empty() {
            return HealthCheck::skipped(HealthCheckKind::NodeVersions, "no nodes are registered");
        }

        let minimum = Version::parse(&self.ports.config.minimum_node_version);
        let mut incompatible = Vec::new();
        let mut unreachable = Vec::new();
        let mut compatible = 0usize;

        for node in &nodes {
            match self.ports.gateway.info(node.id()).await {
                Err(error) => unreachable.push(format!("{} ({error})", node.name())),
                Ok(info) => {
                    let reported = info.version.trim();
                    match Version::parse(reported) {
                        Some(actual) => {
                            if let Some(minimum) = &minimum
                                && actual < *minimum
                            {
                                incompatible.push(format!(
                                    "{} reports {reported} (minimum {})",
                                    node.name(),
                                    self.ports.config.minimum_node_version
                                ));
                                continue;
                            }
                            compatible += 1;
                        }
                        // A non-version software string is treated as current.
                        None => compatible += 1,
                    }
                }
            }
        }

        if incompatible.is_empty() && unreachable.is_empty() {
            return HealthCheck::ok(
                HealthCheckKind::NodeVersions,
                format!("{compatible} node(s) compatible"),
            );
        }

        let mut reasons = Vec::new();
        if !incompatible.is_empty() {
            reasons.push(format!("incompatible nodes: {}", incompatible.join(", ")));
        }
        if !unreachable.is_empty() {
            reasons.push(format!("unreachable nodes: {}", unreachable.join(", ")));
        }
        HealthCheck::failed(HealthCheckKind::NodeVersions, reasons.join("; "))
    }
}
