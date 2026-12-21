use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use ipnet::IpNet;
use jiff::Timestamp;
use node_config::{
    ApplyEngine, ApplyResult, BootstrapConfig, ConfigError, ConfigHandle, DataRoot,
    DataRootPurpose, DesiredConfig, FeaturesConfig, FieldErrorKind, FirewallConfig,
    FirewallToggles, NetworkSpec, NodeConfigStore, PoolSpec, ProviderEndpoints, Subsystem,
    SubsystemApplier, SubsystemAppliers, SubsystemFailure, SubsystemStatus, UpnpConfig,
};
use tokio::sync::Notify;

fn bootstrap() -> BootstrapConfig {
    BootstrapConfig::new(
        "node-1",
        "0.0.0.0:7171",
        "/etc/leaf/pki",
        "/var/lib/leaf",
        "https://panel.example.com",
        "/etc/leaf/node-credential",
        ProviderEndpoints::new(
            "/var/run/incus.sock",
            "http://127.0.0.1:8082",
            "127.0.0.1:8081",
            "/var/lib/leaf/firewall-state.json",
        )
        .expect("valid provider endpoints"),
    )
    .expect("valid bootstrap")
}

fn desired_with_driver(revision: u64, driver: &str) -> DesiredConfig {
    DesiredConfig::new(
        revision,
        vec![
            DataRoot::new(
                "volumes",
                "/srv/leaf/volumes",
                vec![DataRootPurpose::Volumes],
                None,
            )
            .expect("valid root"),
            DataRoot::new(
                "backups",
                "/srv/leaf/backups",
                vec![DataRootPurpose::Backups, DataRootPurpose::Archives],
                Some(10_737_418_240),
            )
            .expect("valid root"),
        ],
        vec![PoolSpec::new("default", "volumes", driver).expect("valid pool")],
        vec![
            NetworkSpec::new(
                "instances",
                "10.10.0.0/24".parse::<IpNet>().expect("valid cidr"),
                Some("10.10.0.1".parse().expect("valid gateway")),
            )
            .expect("valid network"),
        ],
        FirewallConfig::new("eth0", true, FirewallToggles::new(true, true))
            .expect("valid firewall"),
        FeaturesConfig::new(UpnpConfig::new(true, 3600).expect("valid upnp")),
    )
    .expect("valid desired")
}

fn desired(revision: u64) -> DesiredConfig {
    desired_with_driver(revision, "dir")
}

fn invalid_desired(revision: u64) -> DesiredConfig {
    let yaml = format!(
        r"
revision: {revision}
data_roots:
  - name: volumes
    path: /srv/leaf/volumes
    purposes: [volumes]
pools:
  - name: default
    data_root: volumes
    driver: dir
networks:
  - name: instances
    cidr: 10.10.0.0/24
    gateway: 10.10.0.1
  - name: overlapping
    cidr: 10.10.0.128/25
    gateway: 10.10.0.129
firewall:
  uplink: eth0
  enabled: true
  toggles:
    nat: true
    forwarding: true
features:
  upnp:
    enabled: true
    max_ttl_seconds: 3600
"
    );
    serde_yaml::from_str(&yaml).expect("invalid desired parses")
}

fn at(text: &str) -> Timestamp {
    text.parse().expect("valid timestamp")
}

fn log() -> Arc<Mutex<Vec<String>>> {
    Arc::new(Mutex::new(Vec::new()))
}

fn read_log(log: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
    log.lock().expect("log lock").clone()
}

fn clear_log(log: &Arc<Mutex<Vec<String>>>) {
    log.lock().expect("log lock").clear();
}

struct Gate {
    started: Notify,
    release: Notify,
}

struct FakeApplier {
    subsystem: Subsystem,
    log: Arc<Mutex<Vec<String>>>,
    fail_apply: Mutex<Option<String>>,
    fail_rollback: Mutex<Option<String>>,
    gate: Option<Arc<Gate>>,
}

impl FakeApplier {
    fn new(subsystem: Subsystem, log: Arc<Mutex<Vec<String>>>) -> Self {
        Self {
            subsystem,
            log,
            fail_apply: Mutex::new(None),
            fail_rollback: Mutex::new(None),
            gate: None,
        }
    }

    fn with_gate(mut self, gate: Arc<Gate>) -> Self {
        self.gate = Some(gate);
        self
    }

    fn fail_apply(&self, reason: &str) {
        *self.fail_apply.lock().expect("fail_apply lock") = Some(reason.to_owned());
    }

    fn fail_rollback(&self, reason: &str) {
        *self.fail_rollback.lock().expect("fail_rollback lock") = Some(reason.to_owned());
    }

    fn clear_failures(&self) {
        *self.fail_apply.lock().expect("fail_apply lock") = None;
        *self.fail_rollback.lock().expect("fail_rollback lock") = None;
    }

    fn record(&self, action: &str) {
        self.log
            .lock()
            .expect("log lock")
            .push(format!("{action}:{}", self.subsystem.as_str()));
    }
}

#[async_trait]
impl SubsystemApplier for FakeApplier {
    async fn apply(
        &self,
        _desired: &DesiredConfig,
        _previous: Option<&DesiredConfig>,
    ) -> Result<(), SubsystemFailure> {
        self.record("apply");
        if let Some(gate) = &self.gate {
            gate.started.notify_one();
            gate.release.notified().await;
        }
        let failure = self.fail_apply.lock().expect("fail_apply lock").clone();
        match failure {
            Some(reason) => Err(SubsystemFailure::new(reason)),
            None => Ok(()),
        }
    }

    async fn rollback(&self, _previous: Option<&DesiredConfig>) -> Result<(), SubsystemFailure> {
        self.record("rollback");
        let failure = self
            .fail_rollback
            .lock()
            .expect("fail_rollback lock")
            .clone();
        match failure {
            Some(reason) => Err(SubsystemFailure::new(reason)),
            None => Ok(()),
        }
    }
}

fn all_fakes(
    log: &Arc<Mutex<Vec<String>>>,
) -> (HashMap<Subsystem, Arc<FakeApplier>>, SubsystemAppliers) {
    let mut fakes = HashMap::new();
    let mut appliers = SubsystemAppliers::new();
    for subsystem in Subsystem::ALL {
        let fake = Arc::new(FakeApplier::new(subsystem, Arc::clone(log)));
        fakes.insert(subsystem, Arc::clone(&fake));
        appliers = appliers.with(subsystem, fake);
    }
    (fakes, appliers)
}

struct Harness {
    _dir: tempfile::TempDir,
    path: PathBuf,
    store: Arc<NodeConfigStore>,
    log: Arc<Mutex<Vec<String>>>,
    fakes: HashMap<Subsystem, Arc<FakeApplier>>,
    engine: ApplyEngine,
}

fn harness() -> Harness {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    let store = Arc::new(NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store"));
    let log = log();
    let (fakes, appliers) = all_fakes(&log);
    let engine = ApplyEngine::new(Arc::clone(&store), appliers);
    Harness {
        _dir: dir,
        path,
        store,
        log,
        fakes,
        engine,
    }
}

impl Harness {
    fn fake(&self, subsystem: Subsystem) -> &Arc<FakeApplier> {
        self.fakes.get(&subsystem).expect("registered fake")
    }
}

#[tokio::test]
async fn successful_apply_runs_subsystems_in_order_and_persists_bookkeeping() {
    let harness = harness();
    let now = at("2026-12-21T10:00:00Z");
    let document = desired(1);
    let digest = document.digest();

    let report = harness
        .engine
        .apply(document, now)
        .await
        .expect("apply succeeds");

    assert_eq!(report.outcome(), &ApplyResult::Applied);
    assert_eq!(report.applied_revision(), 1);
    assert_eq!(report.digest(), digest.as_str());
    assert!(!report.new_exposure_refused());
    assert!(harness.engine.accepts_new_exposure());
    assert_eq!(report.restart_required_fields(), []);
    for subsystem in Subsystem::ALL {
        assert_eq!(
            report.subsystem_statuses().status(subsystem),
            &SubsystemStatus::Applied
        );
    }
    assert_eq!(
        read_log(&harness.log),
        vec![
            "apply:data_roots",
            "apply:pools",
            "apply:network",
            "apply:firewall",
            "apply:features",
        ]
    );

    let reloaded =
        NodeConfigStore::open_or_init(&harness.path, bootstrap()).expect("reload config file");
    let snapshot = reloaded.snapshot();
    let stored = snapshot.desired().expect("stored desired");
    assert_eq!(stored.revision(), 1);
    assert_eq!(stored.stored_digest(), digest.as_str());
    assert_eq!(snapshot.applied().revision(), 1);
    assert_eq!(snapshot.applied().digest(), digest.as_str());
    assert_eq!(snapshot.applied().applied_at(), Some(now));
    let persisted = snapshot.applied().subsystems().expect("persisted statuses");
    for subsystem in Subsystem::ALL {
        assert_eq!(persisted.status(subsystem), &SubsystemStatus::Applied);
    }
}

#[tokio::test]
async fn middle_subsystem_failure_rolls_back_earlier_subsystems_in_reverse_order() {
    let harness = harness();
    harness
        .engine
        .apply(desired(1), at("2026-12-21T10:00:00Z"))
        .await
        .expect("first apply");
    clear_log(&harness.log);
    harness
        .fake(Subsystem::Network)
        .fail_apply("subnet conflict");
    let before = fs::read_to_string(&harness.path).expect("read before");
    let previous_digest = desired(1).digest();

    let report = harness
        .engine
        .apply(desired(2), at("2026-12-21T11:00:00Z"))
        .await
        .expect("failure is reported");

    assert_eq!(
        report.outcome(),
        &ApplyResult::Failed {
            subsystem: Subsystem::Network,
            reason: "subnet conflict".to_owned(),
            rolled_back: vec![Subsystem::Pools, Subsystem::DataRoots],
            degraded: Vec::new(),
        }
    );
    assert_eq!(report.applied_revision(), 1);
    assert_eq!(report.digest(), previous_digest.as_str());
    assert!(!report.new_exposure_refused());
    assert_eq!(
        read_log(&harness.log),
        vec![
            "apply:data_roots",
            "apply:pools",
            "apply:network",
            "rollback:pools",
            "rollback:data_roots",
        ]
    );
    assert_eq!(
        fs::read_to_string(&harness.path).expect("read after"),
        before
    );
    let snapshot = harness.store.snapshot();
    assert_eq!(snapshot.desired().expect("desired").revision(), 1);
    assert_eq!(snapshot.applied().revision(), 1);
}

#[tokio::test]
async fn rollback_failure_persists_degraded_status_and_refuses_new_exposure() {
    let harness = harness();
    harness
        .engine
        .apply(desired(1), at("2026-12-21T10:00:00Z"))
        .await
        .expect("first apply");
    clear_log(&harness.log);
    harness.fake(Subsystem::Network).fail_apply("network broke");
    harness
        .fake(Subsystem::Pools)
        .fail_rollback("pool rollback failed");
    let previous_digest = desired(1).digest();

    let report = harness
        .engine
        .apply(desired(2), at("2026-12-21T11:00:00Z"))
        .await
        .expect("failure is reported");

    assert_eq!(
        report.outcome(),
        &ApplyResult::Failed {
            subsystem: Subsystem::Network,
            reason: "network broke".to_owned(),
            rolled_back: vec![Subsystem::DataRoots],
            degraded: vec![Subsystem::Pools],
        }
    );
    assert!(report.new_exposure_refused());
    assert!(!harness.engine.accepts_new_exposure());
    assert_eq!(report.applied_revision(), 1);
    assert_eq!(report.digest(), previous_digest.as_str());
    assert_eq!(
        report.subsystem_statuses().pools(),
        &SubsystemStatus::Degraded {
            reason: "pool rollback failed".to_owned(),
        }
    );
    assert_eq!(
        read_log(&harness.log),
        vec![
            "apply:data_roots",
            "apply:pools",
            "apply:network",
            "rollback:pools",
            "rollback:data_roots",
        ]
    );

    let reloaded =
        NodeConfigStore::open_or_init(&harness.path, bootstrap()).expect("reload config file");
    let snapshot = reloaded.snapshot();
    assert_eq!(snapshot.desired().expect("desired").revision(), 1);
    assert_eq!(snapshot.applied().revision(), 1);
    assert_eq!(snapshot.applied().digest(), previous_digest.as_str());
    assert_eq!(
        snapshot.applied().subsystems().expect("statuses").pools(),
        &SubsystemStatus::Degraded {
            reason: "pool rollback failed".to_owned(),
        }
    );
}

#[tokio::test]
async fn later_successful_apply_resets_degraded_statuses() {
    let harness = harness();
    harness
        .engine
        .apply(desired(1), at("2026-12-21T10:00:00Z"))
        .await
        .expect("first apply");
    harness.fake(Subsystem::Network).fail_apply("network broke");
    harness
        .fake(Subsystem::Pools)
        .fail_rollback("pool rollback failed");
    harness
        .engine
        .apply(desired(2), at("2026-12-21T11:00:00Z"))
        .await
        .expect("degraded failure is reported");
    assert!(!harness.engine.accepts_new_exposure());

    for fake in harness.fakes.values() {
        fake.clear_failures();
    }
    clear_log(&harness.log);
    let now = at("2026-12-21T12:00:00Z");
    let report = harness
        .engine
        .apply(desired(3), now)
        .await
        .expect("recovery apply succeeds");

    assert_eq!(report.outcome(), &ApplyResult::Applied);
    assert!(!report.new_exposure_refused());
    assert!(harness.engine.accepts_new_exposure());
    for subsystem in Subsystem::ALL {
        assert_eq!(
            report.subsystem_statuses().status(subsystem),
            &SubsystemStatus::Applied
        );
    }
    let reloaded =
        NodeConfigStore::open_or_init(&harness.path, bootstrap()).expect("reload config file");
    let snapshot = reloaded.snapshot();
    assert_eq!(snapshot.desired().expect("desired").revision(), 3);
    assert_eq!(snapshot.applied().revision(), 3);
    let persisted = snapshot.applied().subsystems().expect("statuses");
    for subsystem in Subsystem::ALL {
        assert_eq!(persisted.status(subsystem), &SubsystemStatus::Applied);
    }
}

#[tokio::test]
async fn firewall_failure_fails_closed_without_rolling_back_firewall() {
    let harness = harness();
    harness
        .engine
        .apply(desired(1), at("2026-12-21T10:00:00Z"))
        .await
        .expect("first apply");
    clear_log(&harness.log);
    harness
        .fake(Subsystem::Firewall)
        .fail_apply("nft unavailable");
    let before = fs::read_to_string(&harness.path).expect("read before");

    let report = harness
        .engine
        .apply(desired(2), at("2026-12-21T11:00:00Z"))
        .await
        .expect("failure is reported");

    assert_eq!(
        report.outcome(),
        &ApplyResult::Failed {
            subsystem: Subsystem::Firewall,
            reason: "nft unavailable".to_owned(),
            rolled_back: vec![Subsystem::Network, Subsystem::Pools, Subsystem::DataRoots],
            degraded: Vec::new(),
        }
    );
    assert!(report.new_exposure_refused());
    assert!(!harness.engine.accepts_new_exposure());
    assert_eq!(
        read_log(&harness.log),
        vec![
            "apply:data_roots",
            "apply:pools",
            "apply:network",
            "apply:firewall",
            "rollback:network",
            "rollback:pools",
            "rollback:data_roots",
        ]
    );
    assert_eq!(
        fs::read_to_string(&harness.path).expect("read after"),
        before
    );
    let snapshot = harness.store.snapshot();
    assert_eq!(snapshot.desired().expect("desired").revision(), 1);
    assert_eq!(snapshot.applied().revision(), 1);
}

#[tokio::test]
async fn restart_required_change_is_rejected_before_any_applier_runs() {
    let harness = harness();
    harness
        .engine
        .apply(desired(1), at("2026-12-21T10:00:00Z"))
        .await
        .expect("first apply");
    clear_log(&harness.log);
    let before = fs::read_to_string(&harness.path).expect("read before");

    let report = harness
        .engine
        .apply(desired_with_driver(2, "zfs"), at("2026-12-21T11:00:00Z"))
        .await
        .expect("rejection is reported");

    match report.outcome() {
        ApplyResult::Rejected { errors } => {
            assert!(errors.iter().any(|error| {
                error.field == "pools[0].driver" && error.kind == FieldErrorKind::RestartRequired
            }));
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert_ne!(report.restart_required_fields(), []);
    assert!(
        report
            .restart_required_fields()
            .iter()
            .all(|error| error.kind == FieldErrorKind::RestartRequired)
    );
    assert_eq!(read_log(&harness.log), Vec::<String>::new());
    assert_eq!(
        fs::read_to_string(&harness.path).expect("read after"),
        before
    );
    assert_eq!(report.applied_revision(), 1);
}

#[tokio::test]
async fn same_revision_and_digest_is_a_noop_without_calling_appliers() {
    let harness = harness();
    harness
        .engine
        .apply(desired(1), at("2026-12-21T10:00:00Z"))
        .await
        .expect("first apply");
    clear_log(&harness.log);
    let digest = desired(1).digest();

    let report = harness
        .engine
        .apply(desired(1), at("2026-12-21T11:00:00Z"))
        .await
        .expect("reapply is unchanged");

    assert_eq!(report.outcome(), &ApplyResult::Unchanged);
    assert_eq!(report.applied_revision(), 1);
    assert_eq!(report.digest(), digest.as_str());
    assert_eq!(read_log(&harness.log), Vec::<String>::new());
    assert_eq!(
        harness.store.snapshot().applied().applied_at(),
        Some(at("2026-12-21T10:00:00Z"))
    );
}

#[tokio::test]
async fn older_revision_conflicts_naming_the_current_revision() {
    let harness = harness();
    harness
        .engine
        .apply(desired(2), at("2026-12-21T10:00:00Z"))
        .await
        .expect("first apply");
    clear_log(&harness.log);

    let error = harness
        .engine
        .apply(desired(1), at("2026-12-21T11:00:00Z"))
        .await
        .expect_err("stale revision must conflict");

    assert!(matches!(
        error,
        ConfigError::RevisionConflict {
            pushed: 1,
            current: 2,
        }
    ));
    assert!(error.to_string().contains('2'));
    assert_eq!(read_log(&harness.log), Vec::<String>::new());
    assert_eq!(harness.store.snapshot().applied().revision(), 2);
}

#[tokio::test]
async fn concurrent_applies_are_serialized_and_the_stale_one_is_rejected() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    let store = Arc::new(NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store"));
    let log = log();
    let gate = Arc::new(Gate {
        started: Notify::new(),
        release: Notify::new(),
    });
    let mut appliers = SubsystemAppliers::new();
    for subsystem in Subsystem::ALL {
        let fake = FakeApplier::new(subsystem, Arc::clone(&log));
        let fake = if subsystem == Subsystem::DataRoots {
            fake.with_gate(Arc::clone(&gate))
        } else {
            fake
        };
        appliers = appliers.with(subsystem, Arc::new(fake));
    }
    let engine = Arc::new(ApplyEngine::new(Arc::clone(&store), appliers));

    let first = {
        let engine = Arc::clone(&engine);
        tokio::spawn(async move { engine.apply(desired(2), at("2026-12-21T10:00:00Z")).await })
    };
    gate.started.notified().await;
    let second = {
        let engine = Arc::clone(&engine);
        tokio::spawn(async move { engine.apply(desired(1), at("2026-12-21T10:00:01Z")).await })
    };
    tokio::task::yield_now().await;
    gate.release.notify_one();

    let first_report = first.await.expect("first join").expect("first apply");
    let second_error = second.await.expect("second join").expect_err("stale apply");

    assert_eq!(first_report.outcome(), &ApplyResult::Applied);
    assert!(matches!(
        second_error,
        ConfigError::RevisionConflict {
            pushed: 1,
            current: 2,
        }
    ));
    assert_eq!(
        read_log(&log),
        vec![
            "apply:data_roots",
            "apply:pools",
            "apply:network",
            "apply:firewall",
            "apply:features",
        ]
    );
}

#[tokio::test]
async fn invalid_document_returns_field_errors_and_calls_no_applier() {
    let harness = harness();
    harness
        .engine
        .apply(desired(1), at("2026-12-21T10:00:00Z"))
        .await
        .expect("first apply");
    clear_log(&harness.log);
    let before = fs::read_to_string(&harness.path).expect("read before");

    let report = harness
        .engine
        .apply(invalid_desired(2), at("2026-12-21T11:00:00Z"))
        .await
        .expect("rejection is reported");

    match report.outcome() {
        ApplyResult::Rejected { errors } => {
            assert!(errors.iter().any(|error| error.field == "networks[1].cidr"));
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert_eq!(report.restart_required_fields(), []);
    assert_eq!(read_log(&harness.log), Vec::<String>::new());
    assert_eq!(
        fs::read_to_string(&harness.path).expect("read after"),
        before
    );
    assert_eq!(report.applied_revision(), 1);
}

#[tokio::test]
async fn missing_subsystem_applier_fails_with_structured_failure_naming_the_subsystem() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    let store = Arc::new(NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store"));
    let log = log();
    let mut appliers = SubsystemAppliers::new();
    for subsystem in Subsystem::ALL {
        if subsystem == Subsystem::Network {
            continue;
        }
        appliers = appliers.with(
            subsystem,
            Arc::new(FakeApplier::new(subsystem, Arc::clone(&log))),
        );
    }
    let engine = ApplyEngine::new(store, appliers);

    let report = engine
        .apply(desired(1), at("2026-12-21T10:00:00Z"))
        .await
        .expect("missing applier is reported");

    match report.outcome() {
        ApplyResult::Failed {
            subsystem,
            reason,
            rolled_back,
            degraded,
        } => {
            assert_eq!(*subsystem, Subsystem::Network);
            assert!(reason.contains("network"));
            assert_eq!(rolled_back.as_slice(), []);
            assert_eq!(degraded.as_slice(), []);
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert!(report.new_exposure_refused());
    assert!(!engine.accepts_new_exposure());
    assert_eq!(read_log(&log), Vec::<String>::new());
    assert!(!path.exists());
}

#[tokio::test]
async fn successful_apply_publishes_each_new_snapshot_to_the_config_handle() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    let store = Arc::new(NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store"));
    let handle = ConfigHandle::new(store.snapshot());
    let log = log();
    let (_fakes, appliers) = all_fakes(&log);
    let engine = ApplyEngine::new(Arc::clone(&store), appliers).with_config_handle(handle.clone());

    engine
        .apply(desired(1), at("2026-12-21T10:00:00Z"))
        .await
        .expect("first apply");

    assert_eq!(handle.generation(), 1);
    assert_eq!(handle.revision(), 1);
    assert_eq!(handle.current().desired().expect("desired").revision(), 1);
    assert_eq!(
        handle.current().applied_digest(),
        desired(1).digest().as_str()
    );

    engine
        .apply(desired(2), at("2026-12-21T11:00:00Z"))
        .await
        .expect("second apply");

    assert_eq!(handle.generation(), 2);
    assert_eq!(handle.revision(), 2);
}

#[tokio::test]
async fn failed_and_degraded_applies_keep_the_previous_handle_snapshot() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    let store = Arc::new(NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store"));
    let handle = ConfigHandle::new(store.snapshot());
    let log = log();
    let (fakes, appliers) = all_fakes(&log);
    let engine = ApplyEngine::new(Arc::clone(&store), appliers).with_config_handle(handle.clone());
    engine
        .apply(desired(1), at("2026-12-21T10:00:00Z"))
        .await
        .expect("first apply");
    let published = handle.current();

    fakes
        .get(&Subsystem::Network)
        .expect("network fake")
        .fail_apply("subnet conflict");
    engine
        .apply(desired(2), at("2026-12-21T11:00:00Z"))
        .await
        .expect("failure is reported");
    assert_eq!(handle.generation(), 1);
    assert_eq!(handle.revision(), 1);
    assert!(Arc::ptr_eq(&published, &handle.current()));

    fakes
        .get(&Subsystem::Pools)
        .expect("pools fake")
        .fail_rollback("pool rollback failed");
    engine
        .apply(desired(3), at("2026-12-21T12:00:00Z"))
        .await
        .expect("degraded failure is reported");
    assert_eq!(handle.generation(), 1);
    assert_eq!(handle.revision(), 1);
    assert!(Arc::ptr_eq(&published, &handle.current()));
}

#[tokio::test]
async fn unchanged_digest_apply_does_not_bump_the_handle_generation() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    let store = Arc::new(NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store"));
    let handle = ConfigHandle::new(store.snapshot());
    let log = log();
    let (_fakes, appliers) = all_fakes(&log);
    let engine = ApplyEngine::new(Arc::clone(&store), appliers).with_config_handle(handle.clone());
    engine
        .apply(desired(1), at("2026-12-21T10:00:00Z"))
        .await
        .expect("first apply");
    let published = handle.current();
    clear_log(&log);

    let report = engine
        .apply(desired(1), at("2026-12-21T11:00:00Z"))
        .await
        .expect("unchanged apply");

    assert_eq!(report.outcome(), &ApplyResult::Unchanged);
    assert_eq!(handle.generation(), 1);
    assert_eq!(handle.revision(), 1);
    assert!(Arc::ptr_eq(&published, &handle.current()));
    assert_eq!(read_log(&log), Vec::<String>::new());
}
