//! Desired node configuration revisions: numbering, digests, pushes, and apply
//! status over fakes.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use app_nodes::{NewNode, NodeDeploymentPorts, NodeService};
use async_trait::async_trait;
use domain_audit::{AuditContext, AuditQuery, AuditScope};
use domain_nodes::config_revision::{
    ConfigApplyOutcome, ConfigApplyReport, ConfigFieldError, ConfigSubsystem,
    ConfigSubsystemStatus, ConfigSubsystemStatuses, DataRoot, DataRootPurpose, DesiredConfigDraft,
    FeaturesConfig, FirewallConfig, FirewallToggles, NetworkSpec, NodeConfigRevision, PoolSpec,
    RevisionApplyStatus, UpnpConfig,
};
use domain_nodes::config_revision_repository::NodeConfigRevisionRepository;
use domain_nodes::fakes::{
    FakeNodeCertificateAuthority, FakeNodeGateway, InMemoryNodeConfigRevisionRepository,
    InMemoryNodeRepository,
};
use domain_nodes::{Node, NodePqPublicKey, NodeRepository, NodeStatus};
use domain_servers::fakes::InMemoryServerRepository;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::fakes::ReverseCipher;
use leaf_kernel::id::{NodeId, UserId};

struct ManualClock {
    now: std::sync::Mutex<jiff::Timestamp>,
}

impl ManualClock {
    fn at(instant: &str) -> Arc<Self> {
        Arc::new(Self {
            now: std::sync::Mutex::new(instant.parse().expect("a valid instant")),
        })
    }

    fn advance(&self, seconds: i64) {
        let mut now = self.now.lock().expect("no test panics while holding it");
        *now += jiff::SignedDuration::from_secs(seconds);
    }
}

impl Clock for ManualClock {
    fn now(&self) -> jiff::Timestamp {
        *self.now.lock().expect("no test panics while holding it")
    }
}

struct Fixture {
    service: NodeService,
    gateway: Arc<FakeNodeGateway>,
    revisions: Arc<InMemoryNodeConfigRevisionRepository>,
    audit: domain_audit::AuditContract,
    clock: Arc<ManualClock>,
    node: Node,
}

const TEST_PQ_PUBLIC_KEY: &[u8] = &[7u8; 32];

async fn fixture(online: bool) -> Fixture {
    let revisions = Arc::new(InMemoryNodeConfigRevisionRepository::default());
    fixture_with_revisions(online, revisions).await
}

async fn fixture_with_revisions(
    online: bool,
    revisions: Arc<InMemoryNodeConfigRevisionRepository>,
) -> Fixture {
    fixture_setup(online, revisions, true).await
}

async fn fixture_without_pq_key(online: bool) -> Fixture {
    let revisions = Arc::new(InMemoryNodeConfigRevisionRepository::default());
    fixture_setup(online, revisions, false).await
}

async fn fixture_setup(
    online: bool,
    revisions: Arc<InMemoryNodeConfigRevisionRepository>,
    publish_pq_key: bool,
) -> Fixture {
    let clock = ManualClock::at("2026-12-21T10:00:00Z");
    let nodes = Arc::new(InMemoryNodeRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let gateway = Arc::new(FakeNodeGateway::answering_for(NodeId::new()));
    let audit = domain_audit::fakes::in_memory_contract();
    let service = NodeService::new(
        nodes,
        servers,
        gateway.clone(),
        clock.clone(),
        deployment_ports(),
        audit.sink.clone(),
    )
    .with_config_revisions(revisions.clone());
    let node = service
        .register(context(), new_node("node-a"))
        .await
        .expect("registers");
    gateway.also_answering_for(node.id());
    if publish_pq_key {
        service
            .publish_pq_public_key(node.id(), TEST_PQ_PUBLIC_KEY)
            .await
            .expect("publishes the node PQ public key");
    }
    let node = if online {
        service.heartbeat(node.id()).await.expect("heartbeat")
    } else {
        node
    };

    Fixture {
        service,
        gateway,
        revisions,
        audit,
        clock,
        node,
    }
}

fn deployment_ports() -> NodeDeploymentPorts {
    NodeDeploymentPorts {
        authority: Arc::new(FakeNodeCertificateAuthority::new()),
        cipher: Arc::new(ReverseCipher),
        panel_url: "https://panel.example.com".to_owned(),
    }
}

fn context() -> AuditContext {
    AuditContext::user(UserId::new())
}

fn new_node(name: &str) -> NewNode {
    NewNode {
        name: name.to_owned(),
        hostname: "10.0.0.5".to_owned(),
        port: 7171,
        location: "rack-a".to_owned(),
        scheme: None,
        behind_proxy: false,
        daemon_listen_port: None,
        daemon_connect_port: None,
        daemon_sftp_port: None,
        sftp_alias: None,
        base_directory: None,
        upload_size_bytes: None,
        public: None,
        description: None,
        tags: Vec::new(),
    }
}

fn draft_with_root(path: &str) -> DesiredConfigDraft {
    DesiredConfigDraft::new(
        vec![
            DataRoot::new("volumes", path, vec![DataRootPurpose::Volumes], None)
                .expect("a valid root"),
        ],
        vec![PoolSpec::new("default", "volumes", "dir").expect("a valid pool")],
        vec![
            NetworkSpec::new(
                "private",
                "10.10.0.0/24".parse().expect("a CIDR"),
                Some("10.10.0.1".parse().expect("an address")),
            )
            .expect("a valid network"),
        ],
        FirewallConfig::new("eth0", true, FirewallToggles::new(true, true))
            .expect("a valid firewall"),
        FeaturesConfig::new(UpnpConfig::new(false, 60).expect("valid upnp settings")),
    )
    .expect("a valid draft")
}

fn draft() -> DesiredConfigDraft {
    draft_with_root("/srv/volumes")
}

#[tokio::test]
async fn config_change_saves_numbered_revision_with_digest_and_pushes_latest() {
    let fixture = fixture(true).await;

    let outcome = fixture
        .service
        .update_desired_config(context(), fixture.node.id(), draft())
        .await
        .expect("the revision is saved");

    assert!(outcome.push_error.is_none(), "{:?}", outcome.push_error);
    assert_eq!(outcome.revision.revision(), 1);
    assert_eq!(
        outcome.revision.digest(),
        outcome.revision.document().digest()
    );
    assert_eq!(outcome.revision.digest().len(), 64);
    assert_eq!(outcome.revision.status(), &RevisionApplyStatus::Applied);
    assert_eq!(outcome.revision.applied_revision(), Some(1));

    let stored = fixture
        .revisions
        .latest_revision(fixture.node.id())
        .await
        .expect("lookup")
        .expect("a stored revision");
    assert_eq!(stored, outcome.revision);
    assert_eq!(
        fixture
            .revisions
            .applied_revision(fixture.node.id())
            .await
            .expect("lookup"),
        Some(1)
    );

    let pushed = fixture.gateway.pushed_desired_configs();
    assert_eq!(pushed.len(), 1);
    assert_eq!(pushed[0].revision(), 1);
    assert_eq!(pushed[0].digest(), outcome.revision.digest());
    assert_eq!(pushed[0], *outcome.revision.document());

    fixture.clock.advance(30);
    let second = fixture
        .service
        .update_desired_config(context(), fixture.node.id(), draft_with_root("/srv/other"))
        .await
        .expect("the second revision is saved");
    assert_eq!(second.revision.revision(), 2);
    assert_ne!(second.revision.digest(), outcome.revision.digest());
    assert_eq!(fixture.gateway.pushed_desired_configs().len(), 2);
    assert_eq!(
        fixture
            .revisions
            .list_revisions(fixture.node.id())
            .await
            .expect("history")
            .iter()
            .map(NodeConfigRevision::revision)
            .collect::<Vec<_>>(),
        vec![1, 2]
    );

    let entries = fixture
        .audit
        .repository
        .query(
            &AuditQuery::new(),
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("audit query")
        .entries()
        .to_vec();
    assert!(
        entries.iter().any(|entry| {
            entry.event() == domain_audit::AuditEvent::AdminNodeUpdated
                && entry.properties()["config_revision"] == serde_json::json!(1)
        }),
        "the first revision is audited: {entries:?}"
    );
    assert!(
        entries.iter().any(|entry| {
            entry.event() == domain_audit::AuditEvent::AdminNodeUpdated
                && entry.properties()["config_revision"] == serde_json::json!(2)
        }),
        "the second revision is audited"
    );
}

#[tokio::test]
async fn degraded_apply_is_recorded_with_its_reason() {
    let fixture = fixture(true).await;
    let document = draft().document(1);
    let reason = "rollback failed on network".to_owned();
    let statuses = ConfigSubsystemStatuses::all_applied().with_status(
        ConfigSubsystem::Network,
        ConfigSubsystemStatus::Degraded {
            reason: reason.clone(),
        },
    );
    fixture
        .gateway
        .set_config_apply_report(ConfigApplyReport::new(
            ConfigApplyOutcome::Failed {
                subsystem: ConfigSubsystem::Firewall,
                reason: "firewall refused the rule".to_owned(),
                rolled_back: vec![ConfigSubsystem::DataRoots, ConfigSubsystem::Pools],
                degraded: vec![ConfigSubsystem::Network],
            },
            0,
            document.digest().to_owned(),
            statuses,
            Vec::new(),
            true,
        ));

    let outcome = fixture
        .service
        .update_desired_config(context(), fixture.node.id(), draft())
        .await
        .expect("the revision is saved");

    assert_eq!(
        outcome.revision.status(),
        &RevisionApplyStatus::Degraded {
            reason: reason.clone()
        }
    );
    assert_eq!(outcome.revision.last_error(), Some(reason.as_str()));
    assert_eq!(outcome.revision.applied_revision(), None);
    assert!(outcome.push_error.is_none());
    let stored = fixture
        .revisions
        .latest_revision(fixture.node.id())
        .await
        .expect("lookup")
        .expect("stored");
    assert_eq!(stored.status(), outcome.revision.status());
}

#[tokio::test]
async fn restart_required_apply_is_recorded_with_its_reason() {
    let fixture = fixture(true).await;
    let document = draft().document(1);
    let field = ConfigFieldError::restart_required(
        "pools[0].driver",
        "changing the driver of pool `default` requires a restart",
    );
    fixture
        .gateway
        .set_config_apply_report(ConfigApplyReport::new(
            ConfigApplyOutcome::Rejected {
                errors: vec![field.clone()],
            },
            0,
            document.digest().to_owned(),
            ConfigSubsystemStatuses::all_applied(),
            vec![field],
            false,
        ));

    let outcome = fixture
        .service
        .update_desired_config(context(), fixture.node.id(), draft())
        .await
        .expect("the revision is saved");

    let RevisionApplyStatus::RestartRequired { reason } = outcome.revision.status() else {
        panic!(
            "expected restart required, got {:?}",
            outcome.revision.status()
        );
    };
    assert!(reason.contains("pools[0].driver"), "{reason}");
    assert_eq!(outcome.revision.last_error(), Some(reason.as_str()));
    assert_eq!(outcome.revision.applied_revision(), None);
}

#[tokio::test]
async fn push_failure_keeps_the_revision_pending_and_reports_the_error() {
    let fixture = fixture(true).await;
    fixture.gateway.refuse("agent unreachable");

    let outcome = fixture
        .service
        .update_desired_config(context(), fixture.node.id(), draft())
        .await
        .expect("the revision is saved despite the push failure");

    let error = outcome.push_error.expect("the push failure is reported");
    assert!(error.contains("agent unreachable"), "{error}");
    assert_eq!(outcome.revision.status(), &RevisionApplyStatus::Pending);
    assert_eq!(outcome.revision.applied_revision(), None);
    assert!(
        outcome
            .revision
            .last_error()
            .is_some_and(|last| last.contains("agent unreachable"))
    );
    let stored = fixture
        .revisions
        .latest_revision(fixture.node.id())
        .await
        .expect("lookup")
        .expect("stored");
    assert_eq!(stored.status(), &RevisionApplyStatus::Pending);
    assert_eq!(
        fixture
            .revisions
            .applied_revision(fixture.node.id())
            .await
            .expect("lookup"),
        None
    );
}

#[tokio::test]
async fn offline_changes_coalesce_to_the_latest_revision_on_reconnect() {
    let fixture = fixture(false).await;

    let first = fixture
        .service
        .update_desired_config(context(), fixture.node.id(), draft_with_root("/srv/one"))
        .await
        .expect("the first revision is saved");
    fixture.clock.advance(10);
    let second = fixture
        .service
        .update_desired_config(context(), fixture.node.id(), draft_with_root("/srv/two"))
        .await
        .expect("the second revision is saved");

    assert_eq!(first.revision.revision(), 1);
    assert_eq!(second.revision.revision(), 2);
    assert_eq!(first.revision.status(), &RevisionApplyStatus::Pending);
    assert_eq!(second.revision.status(), &RevisionApplyStatus::Pending);
    assert!(first.push_error.is_none());
    assert!(second.push_error.is_none());
    assert_eq!(fixture.gateway.pushed_desired_configs(), Vec::new());

    let reconnected = fixture
        .service
        .heartbeat(fixture.node.id())
        .await
        .expect("the node reports again");
    assert_eq!(reconnected.status(), NodeStatus::Online);

    let pushed = fixture.gateway.pushed_desired_configs();
    assert_eq!(pushed.len(), 1, "only the latest revision is pushed");
    assert_eq!(pushed[0].revision(), 2);
    assert_eq!(
        pushed[0].data_roots()[0].path().to_string_lossy(),
        "/srv/two"
    );

    let history = fixture
        .revisions
        .list_revisions(fixture.node.id())
        .await
        .expect("history");
    assert_eq!(history.len(), 2);
    assert_eq!(
        history[0].status(),
        &RevisionApplyStatus::Pending,
        "earlier pending revisions stay as history with applied revision untouched"
    );
    assert_eq!(history[0].applied_revision(), None);
    assert_eq!(history[1].status(), &RevisionApplyStatus::Applied);
    assert_eq!(history[1].applied_revision(), Some(2));
}

#[tokio::test]
async fn pushing_pending_config_sends_only_the_latest_pending_revision() {
    let fixture = fixture(false).await;
    for path in ["/srv/one", "/srv/two"] {
        fixture
            .service
            .update_desired_config(context(), fixture.node.id(), draft_with_root(path))
            .await
            .expect("saved");
    }

    let pushed = fixture
        .service
        .push_pending_config(fixture.node.id())
        .await
        .expect("pushed")
        .expect("a pending revision");
    assert_eq!(pushed.revision.revision(), 2);
    assert_eq!(pushed.revision.status(), &RevisionApplyStatus::Applied);
    assert_eq!(fixture.gateway.pushed_desired_configs().len(), 1);

    let nothing = fixture
        .service
        .push_pending_config(fixture.node.id())
        .await
        .expect("lookup");
    assert!(nothing.is_none(), "no pending revision remains");
}

#[tokio::test]
async fn stale_conflict_records_the_node_revision_and_refreshes_the_applied_view() {
    let fixture = fixture(true).await;
    fixture
        .service
        .update_desired_config(context(), fixture.node.id(), draft_with_root("/srv/one"))
        .await
        .expect("the first revision applies");
    assert_eq!(
        fixture
            .revisions
            .applied_revision(fixture.node.id())
            .await
            .expect("lookup"),
        Some(1)
    );

    fixture
        .gateway
        .set_config_apply_report(ConfigApplyReport::stale(2, 5));
    let outcome = fixture
        .service
        .update_desired_config(context(), fixture.node.id(), draft_with_root("/srv/two"))
        .await
        .expect("the revision is saved");

    let RevisionApplyStatus::Failed { reason } = outcome.revision.status() else {
        panic!(
            "expected a failed revision, got {:?}",
            outcome.revision.status()
        );
    };
    assert!(reason.contains("stale revision 2"), "{reason}");
    assert!(reason.contains("revision 5"), "{reason}");
    assert_eq!(outcome.revision.applied_revision(), Some(5));
    assert!(
        outcome
            .revision
            .last_error()
            .is_some_and(|last| last.contains("revision 5"))
    );
    assert_eq!(
        fixture
            .revisions
            .applied_revision(fixture.node.id())
            .await
            .expect("lookup"),
        Some(5),
        "the panel refreshes its view of the node's applied revision"
    );
}

struct RacingRepository {
    inner: Arc<InMemoryNodeConfigRevisionRepository>,
    barrier: Arc<tokio::sync::Barrier>,
    reads: AtomicUsize,
}

#[async_trait]
impl NodeConfigRevisionRepository for RacingRepository {
    async fn latest_revision(
        &self,
        node_id: NodeId,
    ) -> Result<Option<NodeConfigRevision>, DomainError> {
        let read = self.reads.fetch_add(1, Ordering::SeqCst);
        let latest = self.inner.latest_revision(node_id).await?;
        // The first two concurrent updates read the same latest revision before
        // either saves, forcing one CAS conflict and its retry.
        if read < 2 {
            self.barrier.wait().await;
        }
        Ok(latest)
    }

    async fn list_revisions(
        &self,
        node_id: NodeId,
    ) -> Result<Vec<NodeConfigRevision>, DomainError> {
        self.inner.list_revisions(node_id).await
    }

    async fn save_revision(&self, revision: &NodeConfigRevision) -> Result<(), DomainError> {
        self.inner.save_revision(revision).await
    }

    async fn record_apply_status(
        &self,
        node_id: NodeId,
        revision: u64,
        status: RevisionApplyStatus,
        applied_revision: Option<u64>,
        last_error: Option<String>,
        at: jiff::Timestamp,
    ) -> Result<NodeConfigRevision, DomainError> {
        self.inner
            .record_apply_status(node_id, revision, status, applied_revision, last_error, at)
            .await
    }

    async fn applied_revision(&self, node_id: NodeId) -> Result<Option<u64>, DomainError> {
        self.inner.applied_revision(node_id).await
    }
}

#[tokio::test]
async fn concurrent_updates_retry_a_cas_conflict_without_losing_a_revision() {
    let inner = Arc::new(InMemoryNodeConfigRevisionRepository::default());
    let racing = Arc::new(RacingRepository {
        inner: inner.clone(),
        barrier: Arc::new(tokio::sync::Barrier::new(2)),
        reads: AtomicUsize::new(0),
    });
    let clock = ManualClock::at("2026-12-21T10:00:00Z");
    let nodes = Arc::new(InMemoryNodeRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let mut node = Node::new(
        NodeId::new(),
        "node-a".to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        NodeStatus::Offline,
    )
    .expect("a valid node");
    node.record_report(clock.as_ref());
    nodes.create(&node).await.expect("stored");
    let gateway = Arc::new(FakeNodeGateway::answering_for(node.id()));
    let audit = domain_audit::fakes::in_memory_contract();
    let service = NodeService::new(
        nodes,
        servers,
        gateway,
        clock,
        deployment_ports(),
        audit.sink.clone(),
    )
    .with_config_revisions(racing);
    service
        .publish_pq_public_key(node.id(), TEST_PQ_PUBLIC_KEY)
        .await
        .expect("publishes the node PQ public key");

    let (first, second) = tokio::join!(
        service.update_desired_config(context(), node.id(), draft_with_root("/srv/one")),
        service.update_desired_config(context(), node.id(), draft_with_root("/srv/two")),
    );
    let first = first.expect("the first update succeeds");
    let second = second.expect("the second update succeeds");

    let revisions = inner.list_revisions(node.id()).await.expect("history");
    assert_eq!(
        revisions
            .iter()
            .map(NodeConfigRevision::revision)
            .collect::<Vec<_>>(),
        vec![1, 2],
        "both updates are recorded"
    );
    let mut outcomes = [first.revision.revision(), second.revision.revision()];
    outcomes.sort_unstable();
    assert_eq!(outcomes, [1, 2]);
}

#[tokio::test]
async fn push_passes_the_verified_node_pq_public_key_to_the_gateway() {
    let fixture = fixture(true).await;

    let outcome = fixture
        .service
        .update_desired_config(context(), fixture.node.id(), draft())
        .await
        .expect("the revision is saved");

    assert!(outcome.push_error.is_none(), "{:?}", outcome.push_error);
    assert_eq!(
        fixture.gateway.pushed_config_keys(),
        vec![NodePqPublicKey::from_bytes(TEST_PQ_PUBLIC_KEY.to_vec()).expect("a key")]
    );
}

#[tokio::test]
async fn push_without_a_published_pq_key_reports_it_and_stays_pending() {
    let fixture = fixture_without_pq_key(true).await;

    let outcome = fixture
        .service
        .update_desired_config(context(), fixture.node.id(), draft())
        .await
        .expect("the revision is saved");

    let error = outcome.push_error.expect("the push failure is reported");
    assert!(error.contains("post-quantum public key"), "{error}");
    assert_eq!(outcome.revision.status(), &RevisionApplyStatus::Pending);
    assert_eq!(fixture.gateway.pushed_desired_configs(), Vec::new());
}
