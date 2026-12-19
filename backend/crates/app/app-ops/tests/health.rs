//! Service tests for panel health checks over fake probes and repositories.

use std::sync::Arc;

use app_ops::health::{HealthPorts, HealthService};
use domain_access::fakes::InMemoryRoleRepository;
use domain_access::{ROOT_ADMIN_ROLE_NAME, Role, RoleRepository};
use domain_nodes::fakes::{FakeNodeGateway, InMemoryNodeRepository};
use domain_nodes::{Node, NodeRepository, NodeStatus};
use domain_ops::fakes::FakeHealthProbe;
use domain_ops::{HealthCheck, HealthCheckKind, HealthConfig, HealthReport, HealthStatus};
use leaf_kernel::clock::Clock;
use leaf_kernel::fakes::FixedClock;
use leaf_kernel::id::{NodeId, RoleId, UserId};

const NOW: &str = "2026-12-15T10:00:00Z";

fn at(text: &str) -> jiff::Timestamp {
    text.parse().expect("a valid timestamp")
}

fn healthy_config() -> HealthConfig {
    HealthConfig {
        environment: "production".to_owned(),
        debug: false,
        encryption_key_present: true,
        panel_version: "1.0.0".to_owned(),
        minimum_node_version: "1.0.0".to_owned(),
        minimum_runtime_version: "1.0.0".to_owned(),
        required_extensions: vec!["postgres".to_owned()],
        scheduler_window_seconds: 300,
        disk_free_percent_threshold: 5,
    }
}

struct Parts {
    probe: Arc<FakeHealthProbe>,
    nodes: Arc<InMemoryNodeRepository>,
    gateway: Arc<FakeNodeGateway>,
    roles: Arc<InMemoryRoleRepository>,
    clock: Arc<dyn Clock>,
    config: HealthConfig,
}

impl Parts {
    async fn healthy() -> Self {
        let now = at(NOW);
        let node = NodeId::new();
        let roles = Arc::new(InMemoryRoleRepository::default());
        let role = Role::root_admin(RoleId::new());
        roles.create(&role).await.expect("creates the role");
        roles
            .assign(UserId::new(), role.id())
            .await
            .expect("assigns the role");
        Self {
            probe: Arc::new(FakeHealthProbe::healthy(now)),
            nodes: Arc::new(InMemoryNodeRepository::default()),
            gateway: Arc::new(FakeNodeGateway::answering_for(node)),
            roles,
            clock: Arc::new(FixedClock::new(now)),
            config: healthy_config(),
        }
    }

    fn service(&self) -> HealthService {
        HealthService::new(HealthPorts {
            probe: self.probe.clone(),
            nodes: self.nodes.clone(),
            gateway: self.gateway.clone(),
            roles: self.roles.clone(),
            clock: self.clock.clone(),
            config: self.config.clone(),
        })
    }

    async fn add_node(&self) -> NodeId {
        let node_id = NodeId::new();
        let node = Node::new(
            node_id,
            "node-1".to_owned(),
            "10.0.0.5".to_owned(),
            9090,
            "rack-a".to_owned(),
            NodeStatus::Online,
        )
        .expect("a valid node");
        self.nodes.create(&node).await.expect("stores the node");
        node_id
    }
}

fn check(report: &HealthReport, kind: HealthCheckKind) -> &HealthCheck {
    report
        .checks()
        .iter()
        .find(|check| check.kind() == kind)
        .expect("the check ran")
}

#[tokio::test]
async fn a_healthy_installation_passes_every_check_and_skips_nodes() {
    let parts = Parts::healthy().await;
    let report = parts.service().run().await;

    assert_eq!(report.status(), HealthStatus::Ok);
    assert_eq!(report.checks().len(), HealthCheckKind::ALL.len());
    assert_eq!(report.checked_at(), at(NOW));

    for kind in HealthCheckKind::ALL {
        let status = check(&report, *kind).status();
        if *kind == HealthCheckKind::NodeVersions {
            assert_eq!(status, HealthStatus::Skipped, "no nodes are registered");
        } else {
            assert_eq!(status, HealthStatus::Ok, "{kind:?}");
        }
    }
}

#[tokio::test]
async fn a_database_failure_fails_the_database_check() {
    let parts = Parts::healthy().await;
    parts.probe.set_database_error(Some("connection refused"));

    let report = parts.service().run().await;

    assert_eq!(report.status(), HealthStatus::Failed);
    let database = check(&report, HealthCheckKind::Database);
    assert_eq!(database.status(), HealthStatus::Failed);
    assert!(
        database.message().contains("connection refused"),
        "{}",
        database.message()
    );
}

#[tokio::test]
async fn an_old_node_is_reported_as_incompatible() {
    let parts = Parts::healthy().await;
    let node_id = parts.add_node().await;
    let parts = Parts {
        gateway: Arc::new(FakeNodeGateway::answering_for(node_id).with_version("0.9.0")),
        ..parts
    };

    let report = parts.service().run().await;

    assert_eq!(report.status(), HealthStatus::Failed);
    let nodes = check(&report, HealthCheckKind::NodeVersions);
    assert_eq!(nodes.status(), HealthStatus::Failed);
    assert!(nodes.message().contains("node-1"), "{}", nodes.message());
    assert!(nodes.message().contains("0.9.0"), "{}", nodes.message());
    assert!(nodes.message().contains("1.0.0"), "{}", nodes.message());
}

#[tokio::test]
async fn a_non_version_node_value_is_treated_as_current() {
    let parts = Parts::healthy().await;
    let node_id = parts.add_node().await;
    let parts = Parts {
        gateway: Arc::new(FakeNodeGateway::answering_for(node_id).with_version("fake-agent/0.1.0")),
        ..parts
    };

    let report = parts.service().run().await;

    assert_eq!(report.status(), HealthStatus::Ok);
    assert_eq!(
        check(&report, HealthCheckKind::NodeVersions).status(),
        HealthStatus::Ok
    );
}

#[tokio::test]
async fn no_nodes_skips_the_node_check() {
    let parts = Parts::healthy().await;

    let report = parts.service().run().await;

    assert_eq!(
        check(&report, HealthCheckKind::NodeVersions).status(),
        HealthStatus::Skipped
    );
    assert_eq!(report.status(), HealthStatus::Ok);
}

#[tokio::test]
async fn a_missing_root_admin_fails_the_admin_check() {
    let parts = Parts::healthy().await;
    let parts = Parts {
        roles: Arc::new(InMemoryRoleRepository::default()),
        ..parts
    };

    let report = parts.service().run().await;

    assert_eq!(report.status(), HealthStatus::Failed);
    let admin = check(&report, HealthCheckKind::RootAdmin);
    assert_eq!(admin.status(), HealthStatus::Failed);
    assert!(
        admin.message().contains(ROOT_ADMIN_ROLE_NAME),
        "{}",
        admin.message()
    );
}

#[tokio::test]
async fn an_unwritable_path_fails_the_writable_paths_check() {
    let parts = Parts::healthy().await;
    parts
        .probe
        .set_writable_error(Some("data directory is read-only"));

    let report = parts.service().run().await;

    let writable = check(&report, HealthCheckKind::WritablePaths);
    assert_eq!(writable.status(), HealthStatus::Failed);
    assert!(
        writable.message().contains("read-only"),
        "{}",
        writable.message()
    );
}

#[tokio::test]
async fn a_missing_encryption_key_fails_the_key_check() {
    let parts = Parts::healthy().await;
    let parts = Parts {
        config: HealthConfig {
            encryption_key_present: false,
            ..parts.config
        },
        ..parts
    };

    let report = parts.service().run().await;

    let key = check(&report, HealthCheckKind::EncryptionKey);
    assert_eq!(key.status(), HealthStatus::Failed);
    assert_eq!(report.status(), HealthStatus::Failed);
}

#[tokio::test]
async fn a_stale_scheduler_fails_the_scheduler_check() {
    let parts = Parts::healthy().await;
    let now = at(NOW);
    parts
        .probe
        .set_scheduler_last_run(Some(now - jiff::SignedDuration::from_secs(600)));

    let report = parts.service().run().await;

    let scheduler = check(&report, HealthCheckKind::Scheduler);
    assert_eq!(scheduler.status(), HealthStatus::Failed);
    assert!(
        scheduler.message().contains("scheduler"),
        "{}",
        scheduler.message()
    );
}

#[tokio::test]
async fn refresh_runs_the_checks_again() {
    let parts = Parts::healthy().await;
    let service = parts.service();

    assert_eq!(service.run().await.status(), HealthStatus::Ok);

    parts.probe.set_database_error(Some("database is down"));
    let failed = service.run().await;
    assert_eq!(failed.status(), HealthStatus::Failed);
    assert_eq!(
        check(&failed, HealthCheckKind::Database).status(),
        HealthStatus::Failed
    );

    parts.probe.set_database_error(None);
    assert_eq!(service.run().await.status(), HealthStatus::Ok);
}

#[tokio::test]
async fn debug_mode_in_production_fails_the_debug_check() {
    let parts = Parts::healthy().await;
    let parts = Parts {
        config: HealthConfig {
            debug: true,
            ..parts.config
        },
        ..parts
    };

    let report = parts.service().run().await;

    assert_eq!(
        check(&report, HealthCheckKind::DebugMode).status(),
        HealthStatus::Failed
    );
}

#[tokio::test]
async fn runtime_and_disk_and_marker_and_migration_failures_are_reported() {
    let parts = Parts::healthy().await;
    parts.probe.set_runtime("1.0.0", &["tls"]);
    parts.probe.set_disk(1_000, 10);
    parts.probe.set_installation_marker(false);
    parts
        .probe
        .set_migrations_error(Some("2 pending migrations"));

    let report = parts.service().run().await;

    assert_eq!(
        check(&report, HealthCheckKind::Runtime).status(),
        HealthStatus::Failed
    );
    assert_eq!(
        check(&report, HealthCheckKind::Disk).status(),
        HealthStatus::Failed
    );
    assert_eq!(
        check(&report, HealthCheckKind::InstallationMarker).status(),
        HealthStatus::Failed
    );
    assert_eq!(
        check(&report, HealthCheckKind::Migrations).status(),
        HealthStatus::Failed
    );
    assert_eq!(report.status(), HealthStatus::Failed);
}
