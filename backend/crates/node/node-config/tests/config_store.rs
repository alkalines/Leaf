use std::fs;

use ipnet::IpNet;
use jiff::Timestamp;
use node_config::{
    ApplyOutcome, BootstrapConfig, BootstrapOutcome, ConfigError, DataRoot, DataRootPurpose,
    DesiredConfig, FeaturesConfig, FieldErrorKind, FirewallConfig, FirewallToggles, NetworkSpec,
    NodeConfig, NodeConfigStore, PoolSpec, ProviderEndpoints, SubsystemStatus, UpnpConfig,
};

fn file_names(directory: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(directory)
        .expect("read directory")
        .map(|entry| {
            entry
                .expect("directory entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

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

fn desired(revision: u64) -> DesiredConfig {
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
        vec![PoolSpec::new("default", "volumes", "dir").expect("valid pool")],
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

fn at(text: &str) -> Timestamp {
    text.parse().expect("valid timestamp")
}

fn valid_desired_yaml(revision: u64) -> String {
    format!(
        r"
revision: {revision}
data_roots:
  - name: volumes
    path: /srv/leaf/volumes
    purposes: [volumes]
  - name: backups
    path: /srv/leaf/backups
    purposes: [backups, archives]
    reserve_bytes: 10737418240
pools:
  - name: default
    data_root: volumes
    driver: dir
networks:
  - name: instances
    cidr: 10.10.0.0/24
    gateway: 10.10.0.1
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
    )
}

fn parsed_desired(yaml: &str) -> DesiredConfig {
    serde_yaml::from_str(yaml).expect("desired document parses")
}

fn bootstrap_yaml() -> &'static str {
    r"
node_id: node-1
listen: 0.0.0.0:7171
pki_dir: /etc/leaf/pki
state_dir: /var/lib/leaf
panel_url: https://panel.example.com
credential_ref: /etc/leaf/node-credential
providers:
  incus_socket: /var/run/incus.sock
  wings_url: http://127.0.0.1:8082
  shim_bind: 127.0.0.1:8081
  firewall_state_path: /var/lib/leaf/firewall-state.json
"
}

fn node_config_yaml(schema_version: u32) -> String {
    format!(
        r"
schema_version: {schema_version}
bootstrap:
  node_id: node-1
  listen: 0.0.0.0:7171
  pki_dir: /etc/leaf/pki
  state_dir: /var/lib/leaf
  panel_url: https://panel.example.com
  credential_ref: /etc/leaf/node-credential
  providers:
    incus_socket: /var/run/incus.sock
    wings_url: http://127.0.0.1:8082
    shim_bind: 127.0.0.1:8081
    firewall_state_path: /var/lib/leaf/firewall-state.json
desired: null
applied:
  revision: 0
  digest: ''
  applied_at: null
  subsystems: null
"
    )
}

#[test]
fn round_trip_saves_and_reloads_identically() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    let store = NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store");
    let now = at("2026-12-21T10:00:00Z");
    let outcome = store.apply_desired(desired(1), now).expect("apply");

    assert!(matches!(outcome, ApplyOutcome::Applied { revision: 1, .. }));
    let first = fs::read_to_string(&path).expect("read saved config");
    let document: serde_yaml::Value = serde_yaml::from_str(&first).expect("valid yaml");
    let mapping = document.as_mapping().expect("top-level mapping");
    for key in ["schema_version", "bootstrap", "desired", "applied"] {
        assert!(mapping.contains_key(key), "missing section {key}");
    }

    let reloaded = NodeConfigStore::open_or_init(&path, bootstrap()).expect("reload");
    assert_eq!(reloaded.snapshot(), store.snapshot());

    reloaded.save().expect("resave");
    let second = fs::read_to_string(&path).expect("read saved config again");
    assert_eq!(first, second);
    assert_eq!(file_names(dir.path()), vec!["config.yml".to_owned()]);
}

#[test]
fn missing_file_starts_from_bootstrap_without_writing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    let store = NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store");

    assert!(!path.exists());
    assert_eq!(store.bootstrap_snapshot(), bootstrap());
    assert_eq!(store.snapshot().applied().revision(), 0);
    assert!(store.snapshot().desired().is_none());
}

#[test]
fn existing_file_is_not_overwritten_by_open() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    let store = NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store");
    store
        .apply_desired(desired(1), at("2026-12-21T10:00:00Z"))
        .expect("apply");
    let before = fs::read_to_string(&path).expect("read");

    let other = BootstrapConfig::new(
        "node-2",
        "0.0.0.0:7172",
        "/etc/leaf/other-pki",
        "/var/lib/leaf-other",
        "https://panel.example.com",
        "/etc/leaf/other-credential",
        ProviderEndpoints::new(
            "/var/run/incus.sock",
            "http://127.0.0.1:8082",
            "127.0.0.1:8081",
            "/var/lib/leaf-other/firewall-state.json",
        )
        .expect("valid provider endpoints"),
    )
    .expect("valid bootstrap");
    let reopened = NodeConfigStore::open_or_init(&path, other).expect("reopen");

    assert_eq!(reopened.bootstrap_snapshot(), bootstrap());
    assert_eq!(fs::read_to_string(&path).expect("read"), before);
}

#[test]
fn save_failure_leaves_previous_file_intact() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("root");
    fs::create_dir(&root).expect("create root");
    let path = root.join("config.yml");
    let store = NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store");
    store.save().expect("save");
    let before = fs::read_to_string(&path).expect("read before");
    let moved = dir.path().join("moved");
    fs::rename(&root, &moved).expect("move directory away");

    let error = store
        .set_bootstrap(
            BootstrapConfig::new(
                "node-2",
                "0.0.0.0:7172",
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
            .expect("valid bootstrap"),
        )
        .expect_err("save must fail when the directory is gone");

    assert!(matches!(error, ConfigError::Io(_)));
    assert_eq!(
        fs::read_to_string(moved.join("config.yml")).expect("read moved"),
        before
    );
    assert!(!path.exists());
    assert_eq!(file_names(&moved), vec!["config.yml".to_owned()]);
    assert_eq!(store.bootstrap_snapshot(), bootstrap());
}

#[test]
fn unsupported_schema_version_is_rejected_on_load() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    fs::write(&path, node_config_yaml(2)).expect("write config");

    let error = NodeConfigStore::open_or_init(&path, bootstrap())
        .expect_err("unsupported schema version must fail");

    match error {
        ConfigError::UnsupportedSchemaVersion { found, supported } => {
            assert_eq!(found, 2);
            assert_eq!(supported, node_config::SCHEMA_VERSION);
        }
        other => panic!("unexpected error: {other}"),
    }
    let message = NodeConfigStore::open_or_init(&path, bootstrap())
        .expect_err("unsupported schema version must fail")
        .to_string();
    assert!(message.contains('2'));
    assert!(message.contains(&node_config::SCHEMA_VERSION.to_string()));
}

#[test]
fn unsupported_schema_version_is_rejected_on_replace() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    let store = NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store");
    store
        .apply_desired(desired(1), at("2026-12-21T10:00:00Z"))
        .expect("apply");
    let before = fs::read_to_string(&path).expect("read before");
    let snapshot = store.snapshot();
    let unsupported: NodeConfig =
        serde_yaml::from_str(&node_config_yaml(9)).expect("parses structurally");

    let error = store
        .replace_config(unsupported)
        .expect_err("unsupported schema version must fail");

    assert!(matches!(
        error,
        ConfigError::UnsupportedSchemaVersion { found: 9, .. }
    ));
    assert_eq!(store.snapshot(), snapshot);
    assert_eq!(fs::read_to_string(&path).expect("read after"), before);
}

#[test]
fn bootstrap_survives_apply_desired() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    let store = NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store");
    store
        .apply_desired(desired(1), at("2026-12-21T10:00:00Z"))
        .expect("apply");

    assert_eq!(store.snapshot().bootstrap(), &bootstrap());
    assert_eq!(store.bootstrap_snapshot(), bootstrap());
    let reloaded = NodeConfigStore::open_or_init(&path, bootstrap()).expect("reload");
    assert_eq!(reloaded.bootstrap_snapshot(), bootstrap());
}

#[test]
fn desired_cannot_carry_bootstrap_pki_or_providers() {
    for field in ["bootstrap", "pki_dir", "providers", "credential_ref"] {
        let yaml = format!("{}{field}: forbidden\n", valid_desired_yaml(1));
        let error = serde_yaml::from_str::<DesiredConfig>(&yaml)
            .expect_err("bootstrap ownership fields are rejected");
        let message = error.to_string();
        assert!(message.contains("unknown field"), "{message}");
        assert!(message.contains(field), "{message}");
    }
}

#[test]
fn set_bootstrap_requires_restart_and_persists() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    let store = NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store");
    assert_eq!(
        store.set_bootstrap(bootstrap()).expect("same bootstrap"),
        BootstrapOutcome::Unchanged
    );
    let changed = BootstrapConfig::new(
        "node-2",
        "0.0.0.0:7172",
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
    .expect("valid bootstrap");

    assert_eq!(
        store
            .set_bootstrap(changed.clone())
            .expect("changed bootstrap"),
        BootstrapOutcome::RestartRequired
    );
    let reloaded = NodeConfigStore::open_or_init(&path, bootstrap()).expect("reload");
    assert_eq!(reloaded.bootstrap_snapshot(), changed);
}

#[test]
fn valid_desired_applies_and_records_bookkeeping() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    let store = NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store");
    let now = at("2026-12-21T10:00:00Z");
    let document = desired(1);
    let digest = document.digest();

    let outcome = store
        .apply_desired(document.clone(), now)
        .expect("apply desired");

    assert_eq!(
        outcome,
        ApplyOutcome::Applied {
            revision: 1,
            digest: digest.clone(),
        }
    );
    let snapshot = store.snapshot();
    let stored = snapshot.desired().expect("accepted desired");
    assert_eq!(stored.revision(), 1);
    assert_eq!(stored.stored_digest(), digest);
    assert_eq!(snapshot.applied().revision(), 1);
    assert_eq!(snapshot.applied().digest(), digest);
    assert_eq!(snapshot.applied().applied_at(), Some(now));
    let subsystems = snapshot.applied().subsystems().expect("subsystem statuses");
    assert_eq!(subsystems.data_roots(), &SubsystemStatus::Applied);
    assert_eq!(subsystems.pools(), &SubsystemStatus::Applied);
    assert_eq!(subsystems.network(), &SubsystemStatus::Applied);
    assert_eq!(subsystems.firewall(), &SubsystemStatus::Applied);
    assert_eq!(subsystems.features(), &SubsystemStatus::Applied);
}

#[test]
fn same_revision_and_digest_is_unchanged() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    let store = NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store");
    let now = at("2026-12-21T10:00:00Z");
    store.apply_desired(desired(1), now).expect("apply");

    let outcome = store
        .apply_desired(desired(1), at("2026-12-21T11:00:00Z"))
        .expect("reapply");

    assert_eq!(
        outcome,
        ApplyOutcome::Unchanged {
            revision: 1,
            digest: desired(1).digest(),
        }
    );
    assert_eq!(store.snapshot().applied().applied_at(), Some(now));
}

#[test]
fn stale_revision_is_rejected_naming_current_revision() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    let store = NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store");
    store
        .apply_desired(desired(2), at("2026-12-21T10:00:00Z"))
        .expect("apply");

    let error = store
        .apply_desired(desired(1), at("2026-12-21T11:00:00Z"))
        .expect_err("stale revision must fail");

    assert!(matches!(
        error,
        ConfigError::RevisionConflict {
            pushed: 1,
            current: 2
        }
    ));
    assert!(error.to_string().contains('2'));
    assert_eq!(store.snapshot().applied().revision(), 2);
}

#[test]
fn same_revision_with_different_digest_is_a_conflict() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    let store = NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store");
    store
        .apply_desired(desired(1), at("2026-12-21T10:00:00Z"))
        .expect("apply");
    let changed = parsed_desired(&valid_desired_yaml(1).replace("driver: dir", "driver: zfs"));

    let error = store
        .apply_desired(changed, at("2026-12-21T11:00:00Z"))
        .expect_err("same revision with another document must conflict");

    assert!(matches!(
        error,
        ConfigError::RevisionConflict {
            pushed: 1,
            current: 1
        }
    ));
    assert_eq!(store.snapshot().applied().revision(), 1);
}

#[test]
fn newer_revision_with_different_digest_applies() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    let store = NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store");
    store
        .apply_desired(desired(1), at("2026-12-21T10:00:00Z"))
        .expect("apply first");
    let changed = parsed_desired(&valid_desired_yaml(2).replace("eth0", "eth1"));
    let digest = changed.digest();

    let outcome = store
        .apply_desired(changed, at("2026-12-21T11:00:00Z"))
        .expect("apply second");

    assert_eq!(
        outcome,
        ApplyOutcome::Applied {
            revision: 2,
            digest: digest.clone(),
        }
    );
    assert_eq!(store.snapshot().applied().revision(), 2);
    assert_eq!(store.snapshot().applied().digest(), digest);
}

#[test]
fn invalid_apply_keeps_previous_desired_document() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    let store = NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store");
    store
        .apply_desired(desired(1), at("2026-12-21T10:00:00Z"))
        .expect("apply");
    let before = fs::read_to_string(&path).expect("read before");
    let snapshot = store.snapshot();
    let invalid =
        parsed_desired(&valid_desired_yaml(2).replace("data_root: volumes", "data_root: missing"));

    let error = store
        .apply_desired(invalid, at("2026-12-21T11:00:00Z"))
        .expect_err("invalid desired must be rejected");

    match error {
        ConfigError::InvalidDesired { errors } => {
            assert!(
                errors
                    .iter()
                    .any(|error| error.field == "pools[0].data_root")
            );
        }
        other => panic!("unexpected error: {other}"),
    }
    assert_eq!(store.snapshot(), snapshot);
    assert_eq!(fs::read_to_string(&path).expect("read after"), before);
}

#[test]
fn validation_rejects_duplicate_root_names() {
    let yaml = valid_desired_yaml(1).replace(
        "pools:",
        "  - name: volumes\n    path: /srv/leaf/other\n    purposes: [temp]\npools:",
    );
    let document = parsed_desired(&yaml);

    let errors = document
        .validate(None)
        .expect_err("duplicate root must fail");

    assert!(
        errors
            .iter()
            .any(|error| error.field == "data_roots[2].name" && error.reason.contains("duplicate"))
    );
}

#[test]
fn validation_rejects_pool_with_unknown_root() {
    let document =
        parsed_desired(&valid_desired_yaml(1).replace("data_root: volumes", "data_root: missing"));

    let errors = document.validate(None).expect_err("unknown root must fail");

    assert!(
        errors
            .iter()
            .any(|error| error.field == "pools[0].data_root" && error.reason.contains("missing"))
    );
}

#[test]
fn pool_driver_change_requires_restart() {
    let previous = desired(1);
    let changed = parsed_desired(&valid_desired_yaml(2).replace("driver: dir", "driver: zfs"));

    let errors = changed
        .validate(Some(&previous))
        .expect_err("driver change must fail");

    assert!(errors.iter().any(|error| {
        error.field == "pools[0].driver" && error.kind == FieldErrorKind::RestartRequired
    }));

    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    let store = NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store");
    store
        .apply_desired(previous, at("2026-12-21T10:00:00Z"))
        .expect("apply");
    let snapshot = store.snapshot();
    let error = store
        .apply_desired(changed, at("2026-12-21T11:00:00Z"))
        .expect_err("driver change rejected by store");

    assert!(matches!(error, ConfigError::RestartRequired { .. }));
    assert_eq!(store.snapshot(), snapshot);
}

#[test]
fn validation_rejects_overlapping_subnets() {
    let yaml = valid_desired_yaml(1).replace(
        "firewall:",
        "  - name: overlap\n    cidr: 10.10.0.128/25\nfirewall:",
    );
    let document = parsed_desired(&yaml);

    let errors = document.validate(None).expect_err("overlap must fail");

    assert!(
        errors
            .iter()
            .any(|error| error.field == "networks[1].cidr" && error.reason.contains("overlap"))
    );
}

#[test]
fn validation_rejects_blank_uplink() {
    let document = parsed_desired(&valid_desired_yaml(1).replace("uplink: eth0", "uplink: \"  \""));

    let errors = document.validate(None).expect_err("blank uplink must fail");

    assert!(errors.iter().any(|error| error.field == "firewall.uplink"));
}

#[test]
fn invalid_cidr_is_rejected_when_parsing() {
    let yaml = valid_desired_yaml(1).replace("cidr: 10.10.0.0/24", "cidr: 10.10.0.0/33");

    let error =
        serde_yaml::from_str::<DesiredConfig>(&yaml).expect_err("invalid cidr must be rejected");

    assert!(
        error.to_string().to_lowercase().contains("invalid"),
        "{error}"
    );
}

#[test]
fn unknown_purpose_is_rejected_when_parsing() {
    let yaml =
        valid_desired_yaml(1).replace("purposes: [volumes]", "purposes: [volumes, nonsense]");

    let error =
        serde_yaml::from_str::<DesiredConfig>(&yaml).expect_err("unknown purpose must be rejected");

    assert!(error.to_string().contains("nonsense"), "{error}");
}

#[test]
fn validation_rejects_blank_names() {
    let root = parsed_desired(&valid_desired_yaml(1).replace("name: volumes", "name: \"  \""));
    let pool = parsed_desired(&valid_desired_yaml(1).replace("name: default", "name: ''"));
    let network = parsed_desired(&valid_desired_yaml(1).replace("name: instances", "name: ''"));

    assert!(
        root.validate(None)
            .expect_err("blank root name")
            .iter()
            .any(|error| error.field == "data_roots[0].name")
    );
    assert!(
        pool.validate(None)
            .expect_err("blank pool name")
            .iter()
            .any(|error| error.field == "pools[0].name")
    );
    assert!(
        network
            .validate(None)
            .expect_err("blank network name")
            .iter()
            .any(|error| error.field == "networks[0].name")
    );
}

#[test]
fn validation_rejects_pem_block_in_string_fields() {
    let pem = "/srv/leaf/-----BEGIN PRIVATE KEY-----";
    let root = parsed_desired(&valid_desired_yaml(1).replace("/srv/leaf/volumes", pem));

    let errors = root.validate(None).expect_err("pem path must fail");

    assert!(
        errors
            .iter()
            .any(|error| error.field == "data_roots[0].path" && error.reason.contains("secret"))
    );
    let error = BootstrapConfig::new(
        "node-1",
        "0.0.0.0:7171",
        "/etc/leaf/pki",
        "/var/lib/leaf",
        "https://panel.example.com",
        pem,
        ProviderEndpoints::new(
            "/var/run/incus.sock",
            "http://127.0.0.1:8082",
            "127.0.0.1:8081",
            "/var/lib/leaf/firewall-state.json",
        )
        .expect("valid provider endpoints"),
    )
    .expect_err("pem credential reference must fail");
    assert!(error.iter().any(|error| error.field == "credential_ref"));
}

#[test]
fn desired_document_rejects_secret_fields() {
    for field in [
        "password",
        "secret",
        "token",
        "private_key",
        "access_key",
        "secret_key",
        "credential",
    ] {
        let yaml = format!("{}{field}: hunter2\n", valid_desired_yaml(1));
        let error = serde_yaml::from_str::<DesiredConfig>(&yaml)
            .expect_err("secret field must be rejected");
        let message = error.to_string();
        assert!(message.contains("unknown field"), "{message}");
        assert!(message.contains(field), "{message}");
    }
    let nested = valid_desired_yaml(1).replace(
        "  - name: volumes",
        "  - name: volumes\n    password: hunter2",
    );
    let error = serde_yaml::from_str::<DesiredConfig>(&nested)
        .expect_err("nested secret field must be rejected");
    assert!(error.to_string().contains("password"), "{error}");
}

#[test]
fn digest_is_stable_across_key_order_and_whitespace() {
    let reordered = r"
# same document with sections and keys in a different order
features:
  upnp: {max_ttl_seconds: 3600, enabled: true}
firewall:
  toggles: {forwarding: true, nat: true}
  enabled: true
  uplink: eth0
networks:
  - gateway: 10.10.0.1
    cidr: 10.10.0.0/24
    name: instances
pools:
  - driver: dir
    data_root: volumes
    name: default
data_roots:
  - purposes: [volumes]
    path: /srv/leaf/volumes
    name: volumes
  - reserve_bytes: 10737418240
    purposes: [backups, archives]
    path: /srv/leaf/backups
    name: backups
revision: 1
";
    let first = desired(1);
    let second = parsed_desired(&valid_desired_yaml(1));
    let third = parsed_desired(reordered);

    assert_eq!(first.digest(), second.digest());
    assert_eq!(first.digest(), third.digest());

    let changed = parsed_desired(&valid_desired_yaml(1).replace("eth0", "eth1"));
    assert_ne!(first.digest(), changed.digest());
    let next_revision = desired(2);
    assert_ne!(first.digest(), next_revision.digest());
    assert_eq!(first.digest().len(), 64);
}

#[test]
fn debug_output_contains_no_secret_values() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    let store = NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store");
    store
        .apply_desired(desired(1), at("2026-12-21T10:00:00Z"))
        .expect("apply");
    let snapshot_debug = format!("{:?}", store.snapshot());
    let bootstrap_debug = format!("{:?}", bootstrap());
    let desired_debug = format!("{:?}", desired(1));

    for text in [&snapshot_debug, &bootstrap_debug, &desired_debug] {
        let lowered = text.to_lowercase();
        assert!(!lowered.contains("begin private key"));
        assert!(!lowered.contains("begin ec private key"));
        assert!(!lowered.contains("begin openssh private key"));
        assert!(!lowered.contains("password"));
        assert!(!lowered.contains("secret"));
        assert!(!lowered.contains("token"));
        assert!(!lowered.contains("akia"));
    }
}

#[test]
fn applied_statuses_round_trip() {
    let yaml = r"
schema_version: 1
bootstrap:
  node_id: node-1
  listen: 0.0.0.0:7171
  pki_dir: /etc/leaf/pki
  state_dir: /var/lib/leaf
  panel_url: https://panel.example.com
  credential_ref: /etc/leaf/node-credential
  providers:
    incus_socket: /var/run/incus.sock
    wings_url: http://127.0.0.1:8082
    shim_bind: 127.0.0.1:8081
    firewall_state_path: /var/lib/leaf/firewall-state.json
desired: null
applied:
  revision: 4
  digest: ''
  applied_at: '2026-12-21T10:00:00Z'
  subsystems:
    data_roots:
      status: failed
      reason: disk missing
    pools:
      status: applied
    network:
      status: degraded
      reason: rollback failed
    firewall:
      status: applied
    features:
      status: applied
";
    let config: NodeConfig = serde_yaml::from_str(yaml).expect("config parses");
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    let store = NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store");
    store.replace_config(config).expect("replace config");

    let reloaded = NodeConfigStore::open_or_init(&path, bootstrap()).expect("reload");
    let snapshot = reloaded.snapshot();
    let subsystems = snapshot.applied().subsystems().expect("subsystems");
    assert_eq!(
        subsystems.data_roots(),
        &SubsystemStatus::Failed {
            reason: "disk missing".to_owned(),
        }
    );
    assert_eq!(
        subsystems.network(),
        &SubsystemStatus::Degraded {
            reason: "rollback failed".to_owned(),
        }
    );
    assert_eq!(subsystems.pools(), &SubsystemStatus::Applied);
    assert_eq!(reloaded.snapshot().applied().revision(), 4);
    assert_eq!(
        reloaded.snapshot().applied().applied_at(),
        Some(at("2026-12-21T10:00:00Z"))
    );
}

#[test]
fn bootstrap_yaml_round_trips() {
    let parsed: BootstrapConfig = serde_yaml::from_str(bootstrap_yaml()).expect("bootstrap parses");
    assert_eq!(parsed, bootstrap());
}
