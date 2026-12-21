//! Node-side data root probing: writability, capacity, and availability.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ipnet::IpNet;
use node_config::{
    BootstrapConfig, ConfigHandle, ConfigSnapshot, DataRoot, DataRootHealth, DataRootProbe,
    DataRootPurpose, DesiredConfig, FeaturesConfig, FilesystemDataRootProbe, FirewallConfig,
    FirewallToggles, NetworkSpec, PoolSpec, ProviderEndpoints, RootCapacityProbe, UpnpConfig,
    probe_roots,
};

struct FixedCapacity {
    capacity_bytes: u64,
    free_bytes: u64,
}

impl RootCapacityProbe for FixedCapacity {
    fn capacity(&self, _path: &Path) -> Option<(u64, u64)> {
        Some((self.capacity_bytes, self.free_bytes))
    }
}

fn root(name: &str, path: impl Into<PathBuf>, reserve_bytes: Option<u64>) -> DataRoot {
    DataRoot::new(name, path, vec![DataRootPurpose::Volumes], reserve_bytes).expect("valid root")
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

fn desired(roots: Vec<DataRoot>) -> DesiredConfig {
    DesiredConfig::new(
        1,
        roots,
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

#[test]
fn writable_root_reports_capacity_and_availability() {
    let dir = tempfile::tempdir().expect("tempdir");
    let configured = root("volumes", dir.path(), None);

    let health = FilesystemDataRootProbe::new().probe(&configured);

    assert_eq!(health.name(), "volumes");
    assert_eq!(health.path(), dir.path());
    assert_eq!(health.purposes(), &[DataRootPurpose::Volumes]);
    assert!(health.available());
    assert!(health.writable());
    assert!(
        health.capacity_bytes() > 0,
        "the filesystem reports a positive capacity"
    );
    assert!(health.free_bytes() <= health.capacity_bytes());
    assert_eq!(health.reason(), None);
}

#[test]
fn missing_root_is_unavailable_with_a_reason() {
    let dir = tempfile::tempdir().expect("tempdir");
    let configured = root("volumes", dir.path().join("absent"), None);

    let health = FilesystemDataRootProbe::new().probe(&configured);

    assert!(!health.available());
    assert!(!health.writable());
    let reason = health.reason().expect("a missing root has a reason");
    assert!(reason.contains("missing"), "reason was `{reason}`");
}

#[test]
fn file_instead_of_directory_is_unavailable_with_a_reason() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("not-a-directory");
    fs::write(&file, "data").expect("write file");
    let configured = root("volumes", &file, None);

    let health = FilesystemDataRootProbe::new().probe(&configured);

    assert!(!health.available());
    assert!(!health.writable());
    let reason = health.reason().expect("a non-directory has a reason");
    assert!(reason.contains("not a directory"), "reason was `{reason}`");
}

#[test]
fn read_only_root_is_reported_unwritable() {
    let dir = tempfile::tempdir().expect("tempdir");
    let read_only = dir.path().join("read-only");
    fs::create_dir(&read_only).expect("create directory");
    fs::set_permissions(&read_only, fs::Permissions::from_mode(0o555))
        .expect("remove write permission");

    let configured = root("volumes", &read_only, None);
    let health = FilesystemDataRootProbe::new().probe(&configured);

    fs::set_permissions(&read_only, fs::Permissions::from_mode(0o755))
        .expect("restore write permission");

    assert!(!health.available());
    assert!(!health.writable());
    let reason = health.reason().expect("a read-only root has a reason");
    assert!(reason.contains("writable"), "reason was `{reason}`");
}

#[test]
fn reserve_and_empty_filesystem_make_a_root_unavailable() {
    let dir = tempfile::tempdir().expect("tempdir");
    let probe = FilesystemDataRootProbe::with_capacity(Arc::new(FixedCapacity {
        capacity_bytes: 1_000,
        free_bytes: 600,
    }));

    let usable = probe.probe(&root("volumes", dir.path(), Some(500)));
    assert!(usable.available());
    assert!(usable.writable());
    assert_eq!(usable.capacity_bytes(), 1_000);
    assert_eq!(usable.free_bytes(), 600);
    assert_eq!(usable.reason(), None);

    let reserved = probe.probe(&root("volumes", dir.path(), Some(600)));
    assert!(!reserved.available());
    let reason = reserved.reason().expect("a reserved root has a reason");
    assert!(reason.contains("reserve"), "reason was `{reason}`");

    let empty_probe = FilesystemDataRootProbe::with_capacity(Arc::new(FixedCapacity {
        capacity_bytes: 1_000,
        free_bytes: 0,
    }));
    let empty = empty_probe.probe(&root("temp", dir.path(), None));
    assert!(!empty.available());
    let reason = empty.reason().expect("an empty root has a reason");
    assert!(reason.contains("free space"), "reason was `{reason}`");
}

#[test]
fn health_constructor_rejects_inconsistent_reports() {
    let dir = tempfile::tempdir().expect("tempdir");
    let configured = root("volumes", dir.path(), None);

    let free_above_capacity = DataRootHealth::new(&configured, true, true, 100, 200, None);
    assert!(free_above_capacity.is_err());

    let available_without_writable = DataRootHealth::new(&configured, true, false, 100, 50, None);
    assert!(available_without_writable.is_err());

    let unavailable_without_reason = DataRootHealth::new(&configured, false, false, 100, 50, None);
    assert!(unavailable_without_reason.is_err());
}

#[test]
fn probing_the_current_snapshot_reports_every_configured_root() {
    let volumes = tempfile::tempdir().expect("tempdir");
    let backups = tempfile::tempdir().expect("tempdir");
    let snapshot = ConfigSnapshot::from_bootstrap(bootstrap()).with_desired(desired(vec![
        DataRoot::new(
            "volumes",
            volumes.path(),
            vec![DataRootPurpose::Volumes],
            None,
        )
        .expect("valid root"),
        DataRoot::new(
            "backups",
            backups.path(),
            vec![DataRootPurpose::Backups, DataRootPurpose::Archives],
            None,
        )
        .expect("valid root"),
    ]));
    let handle = ConfigHandle::new(snapshot);

    let reports = probe_roots(&handle);

    assert_eq!(reports.len(), 2);
    assert_eq!(reports[0].name(), "volumes");
    assert_eq!(reports[0].purposes(), &[DataRootPurpose::Volumes]);
    assert!(reports[0].available());
    assert_eq!(reports[1].name(), "backups");
    assert_eq!(
        reports[1].purposes(),
        &[DataRootPurpose::Backups, DataRootPurpose::Archives]
    );
    assert!(reports[1].available());
}

#[test]
fn probing_a_snapshot_without_roots_reports_nothing() {
    let snapshot = ConfigSnapshot::from_bootstrap(bootstrap());
    let handle = ConfigHandle::new(snapshot);

    assert_eq!(probe_roots(&handle), Vec::<DataRootHealth>::new());
}
