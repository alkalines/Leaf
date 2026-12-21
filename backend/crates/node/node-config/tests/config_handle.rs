use std::sync::Arc;

use ipnet::IpNet;
use jiff::Timestamp;
use node_config::{
    BootstrapConfig, ConfigHandle, DataRoot, DataRootPurpose, DesiredConfig, FeaturesConfig,
    FirewallConfig, FirewallToggles, NetworkSpec, NodeConfigStore, PoolSpec, ProviderEndpoints,
    UpnpConfig,
};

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

#[test]
fn current_serves_the_initial_snapshot_and_replace_swaps_a_new_revision() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    let store = NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store");
    let handle = ConfigHandle::new(store.snapshot());

    assert_eq!(handle.revision(), 0);
    assert_eq!(handle.generation(), 0);
    assert!(handle.current().desired().is_none());

    store
        .apply_desired(desired(1), at("2026-12-21T10:00:00Z"))
        .expect("apply desired");
    let next = store.snapshot();
    assert!(handle.replace(next));

    assert_eq!(handle.generation(), 1);
    assert_eq!(handle.revision(), 1);
    let current = handle.current();
    assert_eq!(current.desired().expect("desired").revision(), 1);
    assert_eq!(current.applied_revision(), 1);
    assert_eq!(current.applied_digest(), desired(1).digest());
}

#[test]
fn unchanged_revision_and_digest_replace_returns_false_and_keeps_the_old_snapshot() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    let store = NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store");
    store
        .apply_desired(desired(1), at("2026-12-21T10:00:00Z"))
        .expect("apply desired");
    let snapshot = store.snapshot();
    let handle = ConfigHandle::new(snapshot.clone());
    let before = handle.current();

    assert!(!handle.replace(snapshot));

    assert_eq!(handle.generation(), 0);
    assert_eq!(handle.revision(), 1);
    assert!(
        Arc::ptr_eq(&before, &handle.current()),
        "the unchanged digest must not swap the published snapshot"
    );
}

#[test]
fn replacing_with_a_newer_revision_swaps_atomically() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("config.yml");
    let store = NodeConfigStore::open_or_init(&path, bootstrap()).expect("open store");
    store
        .apply_desired(desired(1), at("2026-12-21T10:00:00Z"))
        .expect("apply revision 1");
    let handle = ConfigHandle::new(store.snapshot());
    let first = handle.current();

    store
        .apply_desired(desired(2), at("2026-12-21T11:00:00Z"))
        .expect("apply revision 2");
    assert!(handle.replace(store.snapshot()));

    assert_eq!(handle.generation(), 1);
    assert_eq!(handle.revision(), 2);
    assert!(!Arc::ptr_eq(&first, &handle.current()));
    assert_eq!(handle.current().desired().expect("desired").revision(), 2);
}
