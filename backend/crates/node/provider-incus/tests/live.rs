//! A live check against the node's Incus: create, power, read and delete one
//! container through the provider.
//!
//! Ignored by default because it needs the daemon and the socket permissions; it
//! is the manual half of task 1.3, run on the node with
//! `cargo test -p provider-incus --test live -- --ignored --nocapture`.

#![cfg(unix)]

use std::sync::Arc;

use agent_core::kind::InstanceKind;
use agent_core::provider::{
    ConsoleInput, ExternalId, InstanceProvider, PowerAction, RecordingSink,
};
use agent_core::state::InstanceState;
use provider_incus::{IncusApi, IncusProvider, UnixSocketTransport};

#[tokio::test]
#[ignore = "needs the node's Incus daemon"]
async fn a_container_lives_through_the_provider() {
    let transport = UnixSocketTransport::connect().expect("the incus socket is reachable");
    let provider = IncusProvider::new(Arc::new(IncusApi::new(Arc::new(transport))));

    // A real image, because this runs against a real daemon: the contract suite's
    // placeholder name is not something Incus can fetch.
    let spec = agent_core::spec::InstanceSpec::new(
        InstanceKind::Container,
        1,
        512,
        5,
        "images:alpine/3.22",
        std::collections::BTreeMap::new(),
    )
    .expect("a valid spec");
    let mut sink = RecordingSink::default();
    let id = provider
        .create(spec, Box::new(std::mem::take(&mut sink)))
        .await
        .expect("the container is created");

    println!("created {id}");
    assert_eq!(
        provider.status(&id).await.expect("created"),
        InstanceState::Running
    );

    provider
        .power(&id, PowerAction::Stop)
        .await
        .expect("stopped");
    assert_eq!(
        provider.status(&id).await.expect("stopped"),
        InstanceState::Stopped
    );

    provider
        .power(&id, PowerAction::Start)
        .await
        .expect("started");
    assert_eq!(
        provider.status(&id).await.expect("started"),
        InstanceState::Running
    );

    let session = provider.console(&id).await.expect("a console");
    session
        .input
        .send(ConsoleInput::Data(b"echo hi\n".to_vec()))
        .await
        .expect("the session is open");

    provider.delete(&id).await.expect("deleted");
    assert!(matches!(
        provider
            .status(&ExternalId::new(id.as_str()))
            .await
            .expect_err("gone"),
        leaf_kernel::error::DomainError::NotFound { .. }
    ));
}

/// The capability traits against the real daemon: media listing, storage pool
/// listing and a volume round trip, lifecycle resize, and the VNC keymaps.
#[tokio::test]
#[ignore = "needs the node's Incus daemon"]
async fn the_capability_traits_work_against_live_incus() {
    use agent_core::console::ConsoleProvider;
    use agent_core::lifecycle::{LifecycleProvider, ResizeRequest};
    use agent_core::media::{MediaKind, MediaProvider};
    use agent_core::provider::RecordingSink;
    use agent_core::storage::StorageProvider;

    let transport = UnixSocketTransport::connect().expect("the incus socket is reachable");
    let provider = IncusProvider::new(Arc::new(IncusApi::new(Arc::new(transport))));

    let templates = provider
        .list_media(MediaKind::Template)
        .await
        .expect("templates list");
    assert!(provider.supports_media());
    println!("templates: {}", templates.len());

    let pools = provider.list_pools().await.expect("pools list");
    assert!(!pools.is_empty(), "at least one pool");
    let pool = pools[0].name.clone();
    println!("pool: {pool}");
    let volume = provider
        .create_volume(&pool, "leaf-live-contract", 1)
        .await
        .expect("a volume is created");
    assert_eq!(volume.name, "leaf-live-contract");
    provider
        .delete_volume(&pool, "leaf-live-contract")
        .await
        .expect("the volume is deleted");

    assert!(provider.vnc_keymaps().contains(&"en-us".to_owned()));

    let spec = agent_core::spec::InstanceSpec::new(
        InstanceKind::Container,
        1,
        512,
        5,
        "images:alpine/3.22",
        std::collections::BTreeMap::new(),
    )
    .expect("a valid spec");
    let id = provider
        .create(spec, Box::new(RecordingSink::default()))
        .await
        .expect("the container is created");
    provider
        .resize(
            &id,
            ResizeRequest {
                cores: 2,
                memory_mb: 768,
                disk_gb: 5,
                live: true,
            },
            Box::new(RecordingSink::default()),
        )
        .await
        .expect("the container resizes");
    provider
        .set_hostname(&id, "live-host")
        .await
        .expect("hostname sets");
    provider.delete(&id).await.expect("deleted");
}

/// A stopped container moves its root disk to another pool, and a VM's VNC
/// websocket speaks RFB after the session opens through QMP.
#[expect(
    clippy::too_many_lines,
    reason = "the live check covers the disk move and the VM VNC handshake in one cleanup-scoped run"
)]
#[tokio::test]
#[ignore = "needs the node's Incus daemon"]
async fn a_disk_move_and_a_vm_vnc_session_work_against_live_incus() {
    use std::time::Duration;

    use agent_core::console::ConsoleProvider;
    use agent_core::lifecycle::{LifecycleProvider, MigrateDiskRequest};
    use futures::StreamExt;
    use tokio_tungstenite::tungstenite::Message;

    let transport = UnixSocketTransport::connect().expect("the incus socket is reachable");
    let provider = IncusProvider::new(Arc::new(IncusApi::new(Arc::new(transport))));
    let api = IncusApi::new(Arc::new(
        UnixSocketTransport::connect().expect("the incus socket is reachable"),
    ));

    let pool = "leaf-live-move";
    let _ = api
        .request("DELETE", &format!("/storage-pools/{pool}"), None)
        .await;
    api.request(
        "POST",
        "/storage-pools",
        Some(serde_json::json!({ "name": pool, "driver": "dir" })),
    )
    .await
    .expect("the temporary pool is created");

    let spec = agent_core::spec::InstanceSpec::new(
        InstanceKind::Container,
        1,
        512,
        5,
        "images:alpine/3.22",
        std::collections::BTreeMap::new(),
    )
    .expect("a valid spec");
    let id = provider
        .create(spec, Box::new(RecordingSink::default()))
        .await
        .expect("the container is created");
    provider
        .power(&id, PowerAction::Stop)
        .await
        .expect("the container stops");
    provider
        .migrate_disk(
            &id,
            MigrateDiskRequest {
                from_pool: "leaf".to_owned(),
                to_pool: pool.to_owned(),
                format: None,
            },
        )
        .await
        .expect("the disk moves to the temporary pool");
    let name = format!("leaf-{id}");
    let instance = api
        .request("GET", &format!("/instances/{name}"), None)
        .await
        .expect("the instance is readable");
    let moved_to = instance
        .pointer("/metadata/devices/root/pool")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    provider
        .delete(&id)
        .await
        .expect("the container is deleted");
    api.request("DELETE", &format!("/storage-pools/{pool}"), None)
        .await
        .expect("the temporary pool is deleted");
    assert_eq!(moved_to, pool);

    let vm_spec = agent_core::spec::InstanceSpec::new(
        InstanceKind::Vm,
        1,
        512,
        5,
        "images:ubuntu/24.04",
        std::collections::BTreeMap::new(),
    )
    .expect("a valid VM spec");
    let vm = provider
        .create(vm_spec, Box::new(RecordingSink::default()))
        .await
        .expect("the virtual machine is created");
    let session = provider
        .open_vnc(&vm, "en-us")
        .await
        .expect("a VNC session opens");
    let path = session.websocket_path.as_deref().unwrap_or("/");
    let url = format!("ws://{}:{}{path}", session.host, session.port);
    let (mut stream, response) = tokio_tungstenite::connect_async(&url)
        .await
        .expect("the VNC websocket connects");
    assert_eq!(response.status(), 101, "the websocket upgrades");
    let frame = tokio::time::timeout(Duration::from_secs(10), stream.next())
        .await
        .expect("the VNC banner arrives")
        .expect("the stream stays open")
        .expect("a websocket frame");
    let banner = match frame {
        Message::Binary(bytes) => bytes.to_vec(),
        other => panic!("expected the RFB banner, got {other:?}"),
    };
    provider
        .delete(&vm)
        .await
        .expect("the virtual machine is deleted");
    assert!(
        banner.starts_with(b"RFB "),
        "the VNC server speaks RFB: {banner:?}"
    );
}
