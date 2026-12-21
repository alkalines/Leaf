use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use node_config::{
    BootstrapConfig, ConfigHandle, ConfigSnapshot, DataRoot, DataRootPurpose, DesiredConfig,
    FeaturesConfig, FirewallConfig, FirewallToggles, ProviderEndpoints, UpnpConfig,
};
use provider_incus::{
    IncusApi, IncusCreateRequest, IncusError, IncusInstance, IncusOperation, IncusProvider,
    IncusTransport,
};

struct NoopTransport;

#[async_trait]
impl IncusTransport for NoopTransport {
    async fn create(&self, _request: &IncusCreateRequest) -> Result<IncusOperation, IncusError> {
        Err(IncusError::Transport("not used in this test".to_owned()))
    }

    async fn wait(&self, _operation: &str) -> Result<(), IncusError> {
        Err(IncusError::Transport("not used in this test".to_owned()))
    }

    async fn get(&self, _name: &str) -> Result<IncusInstance, IncusError> {
        Err(IncusError::Transport("not used in this test".to_owned()))
    }

    async fn set_state(&self, _name: &str, _action: &str) -> Result<IncusOperation, IncusError> {
        Err(IncusError::Transport("not used in this test".to_owned()))
    }

    async fn delete(&self, _name: &str) -> Result<IncusOperation, IncusError> {
        Err(IncusError::Transport("not used in this test".to_owned()))
    }
}

fn snapshot(revision: u64, socket: &str, volumes_root: &str) -> ConfigSnapshot {
    let bootstrap = BootstrapConfig::new(
        "node-1",
        "0.0.0.0:7171",
        "/etc/leaf/pki",
        "/var/lib/leaf",
        "https://panel.example.com",
        "/etc/leaf/node-credential",
        ProviderEndpoints::new(
            socket,
            "http://127.0.0.1:8082",
            "127.0.0.1:8081",
            "/var/lib/leaf/firewall-state.json",
        )
        .expect("valid endpoints"),
    )
    .expect("valid bootstrap");
    let desired = DesiredConfig::new(
        revision,
        vec![
            DataRoot::new(
                "volumes",
                volumes_root,
                vec![DataRootPurpose::Volumes],
                None,
            )
            .expect("valid data root"),
        ],
        Vec::new(),
        Vec::new(),
        FirewallConfig::new("eth0", false, FirewallToggles::new(false, false))
            .expect("valid firewall"),
        FeaturesConfig::new(UpnpConfig::new(false, 0).expect("valid upnp")),
    )
    .expect("valid desired");
    ConfigSnapshot::from_bootstrap(bootstrap).with_desired(desired)
}

fn provider(handle: ConfigHandle) -> IncusProvider {
    let api = Arc::new(IncusApi::new(Arc::new(NoopTransport)));
    IncusProvider::new(api)
        .with_vnc_host("10.0.0.7".to_owned())
        .with_config(handle)
}

#[test]
fn settings_follow_the_current_snapshot_without_recreating_the_provider() {
    let handle = ConfigHandle::new(snapshot(1, "/var/run/incus-a.sock", "/srv/volumes-a"));
    let provider = provider(handle.clone());

    let before = provider.settings();
    assert_eq!(before.socket_path(), Path::new("/var/run/incus-a.sock"));
    assert_eq!(before.volumes_root(), Some(Path::new("/srv/volumes-a")));
    assert_eq!(before.vnc_host(), "10.0.0.7");

    assert!(handle.replace(snapshot(2, "/var/run/incus-b.sock", "/srv/volumes-b")));

    let after = provider.settings();
    assert_eq!(after.socket_path(), Path::new("/var/run/incus-b.sock"));
    assert_eq!(after.volumes_root(), Some(Path::new("/srv/volumes-b")));
    assert_eq!(after.vnc_host(), "10.0.0.7");
}

#[test]
fn unchanged_revision_and_digest_does_not_swap_provider_settings() {
    let first = snapshot(1, "/var/run/incus-a.sock", "/srv/volumes-a");
    let handle = ConfigHandle::new(first.clone());
    let provider = provider(handle.clone());

    assert!(!handle.replace(first));

    assert_eq!(
        provider.settings().socket_path(),
        Path::new("/var/run/incus-a.sock")
    );
}

#[cfg(unix)]
#[test]
fn socket_transport_resolves_the_socket_path_from_the_current_snapshot() {
    let handle = ConfigHandle::new(snapshot(1, "/var/run/incus-a.sock", "/srv/volumes-a"));
    let transport = provider_incus::ConfigSocketTransport::new(handle.clone());

    assert_eq!(transport.socket_path(), Path::new("/var/run/incus-a.sock"));
    assert!(handle.replace(snapshot(2, "/var/run/incus-b.sock", "/srv/volumes-b")));
    assert_eq!(transport.socket_path(), Path::new("/var/run/incus-b.sock"));
}
