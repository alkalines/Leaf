mod common;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use agent_api::{
    DataEndpoint, DataRoots, DataTlsMode, ErrorCode, IncusConfig, LocationKind, LocationPurpose,
    NodeConfig, Placement, RelayPolicy, StorageLocation, WingsConfig,
};
use agent_http::ActionServer;
use serde_json::json;
use tempfile::TempDir;

struct Fixture {
    root: TempDir,
    server: Arc<ActionServer>,
    location: PathBuf,
    other_location: PathBuf,
    volumes: PathBuf,
}

impl Fixture {
    async fn new() -> Self {
        let root = tempfile::tempdir().expect("a temp root");
        let parent = root.path().join("parent");
        let location = parent.join("data");
        let other_location = parent.join("other");
        std::fs::create_dir_all(&parent).expect("the parent");
        let base = root.path().join("base");
        let volumes = base.join("volumes");
        let config = NodeConfig {
            node_id: "node-1".to_owned(),
            name: "Node One".to_owned(),
            hostname: "node-1".to_owned(),
            port: 7171,
            scheme: "https".to_owned(),
            behind_proxy: false,
            daemon_listen_port: 8082,
            daemon_connect_port: 8082,
            daemon_sftp_port: 2022,
            sftp_alias: String::new(),
            base_directory: base.to_string_lossy().into_owned(),
            data_roots: DataRoots {
                volumes: volumes.to_string_lossy().into_owned(),
                backups: base.join("backups").to_string_lossy().into_owned(),
                archives: base.join("archives").to_string_lossy().into_owned(),
                temp: base.join("tmp").to_string_lossy().into_owned(),
                media: base.join("media").to_string_lossy().into_owned(),
            },
            data_endpoint: DataEndpoint {
                public_base_url: "https://node-1.example:7180".to_owned(),
                console_url: None,
                files_url: None,
                listen_address: "127.0.0.1:7180".to_owned(),
                tls: DataTlsMode::External,
                certificate_path: None,
                key_path: None,
                relay_policy: RelayPolicy::Fallback,
            },
            allowed_storage_parents: vec![parent.to_string_lossy().into_owned()],
            storage_locations: vec![
                StorageLocation {
                    name: "data".to_owned(),
                    kind: LocationKind::Directory,
                    path: Some(location.to_string_lossy().into_owned()),
                    source: None,
                    purpose: LocationPurpose::GameData,
                    pool_driver: None,
                },
                StorageLocation {
                    name: "other".to_owned(),
                    kind: LocationKind::Directory,
                    path: Some(other_location.to_string_lossy().into_owned()),
                    source: None,
                    purpose: LocationPurpose::GameData,
                    pool_driver: None,
                },
            ],
            upload_size_bytes: 0,
            public: false,
            description: String::new(),
            tags: Vec::new(),
            incus: IncusConfig::default(),
            wings: WingsConfig {
                api_address: "127.0.0.1:8082".to_owned(),
                settings: BTreeMap::new(),
            },
        };
        let server = Arc::new(
            ActionServer::new(
                common::mock_registry(),
                common::identity(),
                Arc::new(common::empty_stats),
                Arc::new(common::TestSystem),
            )
            .with_container_root(root.path().join("container-root"))
            .with_wings_config_path(root.path().join("etc/config.yml")),
        );
        common::call_action(
            &server,
            "node.configure",
            serde_json::to_value(&config).expect("serializes"),
        )
        .await
        .into_result()
        .expect("the node configures");
        Self {
            root,
            server,
            location,
            other_location,
            volumes,
        }
    }
}

async fn place(
    server: &Arc<ActionServer>,
    provider_id: &str,
    location: &str,
) -> agent_api::ActionResponse {
    common::call_action(
        server,
        "instance.place_data",
        json!({ "provider_id": provider_id, "location": location }),
    )
    .await
}

#[tokio::test]
async fn placing_a_game_data_directory_creates_the_real_directory_and_the_symlink() {
    let fixture = Fixture::new().await;

    let answer = place(&fixture.server, "game-1", "data").await;
    let data = answer.into_result().expect("placed");
    let placement: Placement = serde_json::from_value(data).expect("a placement");
    assert_eq!(placement.location.as_deref(), Some("data"));

    let real = std::fs::canonicalize(fixture.location.join("game-1")).expect("the real directory");
    assert!(real.is_dir());
    let link = fixture.volumes.join("game-1");
    let metadata = std::fs::symlink_metadata(&link).expect("the symlink");
    assert!(
        metadata.file_type().is_symlink(),
        "{} is a symlink",
        link.display()
    );
    assert_eq!(std::fs::read_link(&link).expect("the link target"), real);
}

#[tokio::test]
async fn placing_onto_an_existing_real_directory_keeps_its_files() {
    let fixture = Fixture::new().await;
    let real = fixture.location.join("game-2");
    std::fs::create_dir_all(&real).expect("the existing directory");
    std::fs::write(real.join("server.properties"), "motd=hello\n").expect("the existing file");

    place(&fixture.server, "game-2", "data")
        .await
        .into_result()
        .expect("placed onto the existing directory");

    assert_eq!(
        std::fs::read_to_string(real.join("server.properties")).expect("the file"),
        "motd=hello\n"
    );
    let link = fixture.volumes.join("game-2");
    assert_eq!(
        std::fs::read_link(&link).expect("the link target"),
        std::fs::canonicalize(&real).expect("canonical")
    );
}

#[tokio::test]
async fn placing_onto_another_location_is_refused() {
    let fixture = Fixture::new().await;
    place(&fixture.server, "game-3", "data")
        .await
        .into_result()
        .expect("the first placement");
    let target = std::fs::read_link(fixture.volumes.join("game-3")).expect("the link target");

    let answer = place(&fixture.server, "game-3", "other").await;
    let error = answer.action_error().expect("a refusal");

    assert_eq!(error.code(), ErrorCode::Conflict);
    assert!(
        error.message().contains("already placed") || error.message().contains("migration"),
        "{error:?}"
    );
    assert_eq!(
        std::fs::read_link(fixture.volumes.join("game-3")).expect("the link target"),
        target
    );
    assert!(
        !fixture.other_location.join("game-3").exists(),
        "the refused location must not be created"
    );
    let _ = fixture.root;
}

#[tokio::test]
async fn creating_a_game_server_places_its_data_before_the_provider_creates_it() {
    let fixture = Fixture::new().await;

    let answer = common::call_action(
        &fixture.server,
        "instance.create",
        json!({
            "server_id": "srv-game",
            "spec": {
                "kind": "game",
                "cores": 1,
                "memory_mb": 512,
                "disk_gb": 5,
                "image": "pelican:vanilla",
                "extras": { "uuid": "game-4", "location": "data" },
            },
        }),
    )
    .await;
    answer.into_result().expect("a create operation handle");

    let link = fixture.volumes.join("game-4");
    assert!(
        std::fs::symlink_metadata(&link)
            .expect("the symlink")
            .file_type()
            .is_symlink()
    );
    assert!(fixture.location.join("game-4").is_dir());
}
