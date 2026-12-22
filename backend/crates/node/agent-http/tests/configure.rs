mod common;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use agent_api::{
    DataEndpoint, DataRoots, DataTlsMode, ErrorCode, IncusConfig, IncusPoolConfig, LocationKind,
    LocationPurpose, NodeConfig, RelayPolicy, StorageLocation, WingsConfig,
};
use agent_core::reconcile::{ConfigReconciler, DesiredIncusConfig, ReconcileReport};
use agent_http::{ActionServer, WingsCredentials};
use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use tempfile::TempDir;

fn node_config(root: &Path) -> NodeConfig {
    let base = root.join("base");
    NodeConfig {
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
            volumes: base.join("volumes").to_string_lossy().into_owned(),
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
        allowed_storage_parents: Vec::new(),
        storage_locations: Vec::new(),
        upload_size_bytes: 0,
        public: false,
        description: String::new(),
        tags: Vec::new(),
        incus: IncusConfig::default(),
        wings: WingsConfig {
            api_address: "127.0.0.1:9090".to_owned(),
            settings: BTreeMap::from([("debug".to_owned(), "true".to_owned())]),
        },
    }
}

fn server(root: &Path, config_path: &Path) -> Arc<ActionServer> {
    Arc::new(
        ActionServer::new(
            common::mock_registry(),
            common::identity(),
            Arc::new(common::empty_stats),
            Arc::new(common::TestSystem),
        )
        .with_container_root(root.join("container-root"))
        .with_wings_config_path(config_path)
        .with_wings_credentials(WingsCredentials {
            token_id: "leaf-node".to_owned(),
            token: "secret-token".to_owned(),
            shim_url: "http://127.0.0.1:8081".to_owned(),
        }),
    )
}

async fn configure(server: &Arc<ActionServer>, config: &NodeConfig) -> agent_api::ActionResponse {
    common::call_action(
        server,
        "node.configure",
        serde_json::to_value(config).expect("the configuration serializes"),
    )
    .await
}

#[tokio::test]
async fn node_configure_creates_the_data_roots_and_renders_the_wings_configuration() {
    let root = TempDir::new().expect("a temp root");
    let config_path = root.path().join("etc/config.yml");
    let config = node_config(root.path());
    let server = server(root.path(), &config_path);

    let answer = configure(&server, &config).await;
    let data = answer
        .into_result()
        .unwrap_or_else(|error| panic!("configure refused: {error:?}"));

    assert_eq!(data["wings_config_changed"], true);
    for path in [
        &config.base_directory,
        &config.data_roots.volumes,
        &config.data_roots.backups,
        &config.data_roots.archives,
        &config.data_roots.temp,
        &config.data_roots.media,
    ] {
        assert!(Path::new(path).is_dir(), "the data root `{path}` exists");
    }

    let rendered = std::fs::read_to_string(&config_path).expect("the rendered configuration");
    let yaml: serde_yaml::Value = serde_yaml::from_str(&rendered).expect("valid YAML");
    assert_eq!(yaml["uuid"], "node-1");
    assert_eq!(yaml["token_id"], "leaf-node");
    assert_eq!(yaml["token"], "secret-token");
    assert_eq!(yaml["remote"], "http://127.0.0.1:8081");
    assert_eq!(yaml["api"]["host"], "127.0.0.1");
    assert_eq!(yaml["api"]["port"], 9090);
    assert_eq!(yaml["system"]["data"], config.data_roots.volumes.as_str());
    assert_eq!(
        yaml["system"]["backup_directory"],
        config.data_roots.backups.as_str()
    );
    assert_eq!(
        yaml["system"]["archive_directory"],
        config.data_roots.archives.as_str()
    );
    assert_eq!(
        yaml["system"]["tmp_directory"],
        config.data_roots.temp.as_str()
    );
    assert_eq!(yaml["system"]["sftp"]["bind_port"], 2022);
    assert_eq!(yaml["debug"], true);
}

#[tokio::test]
async fn an_unchanged_configuration_leaves_the_file_untouched() {
    let root = TempDir::new().expect("a temp root");
    let config_path = root.path().join("etc/config.yml");
    let config = node_config(root.path());
    let server = server(root.path(), &config_path);

    configure(&server, &config)
        .await
        .into_result()
        .expect("the first configure");

    let fixed = SystemTime::UNIX_EPOCH + Duration::from_secs(1_234_567);
    let file = std::fs::File::options()
        .write(true)
        .open(&config_path)
        .expect("the config file");
    file.set_times(std::fs::FileTimes::new().set_modified(fixed))
        .expect("setting the modification time");
    drop(file);

    let answer = configure(&server, &config).await;
    let data = answer.into_result().expect("the second configure");
    assert_eq!(data["wings_config_changed"], false);
    let modified = std::fs::metadata(&config_path)
        .expect("metadata")
        .modified()
        .expect("modified time");
    assert_eq!(modified, fixed, "the file was rewritten");
}

#[tokio::test]
async fn a_changed_configuration_rewrites_the_file() {
    let root = TempDir::new().expect("a temp root");
    let config_path = root.path().join("etc/config.yml");
    let config = node_config(root.path());
    let server = server(root.path(), &config_path);

    configure(&server, &config)
        .await
        .into_result()
        .expect("the first configure");
    let fixed = SystemTime::UNIX_EPOCH + Duration::from_secs(1_234_567);
    std::fs::File::options()
        .write(true)
        .open(&config_path)
        .expect("the config file")
        .set_times(std::fs::FileTimes::new().set_modified(fixed))
        .expect("setting the modification time");

    let mut changed = config.clone();
    changed.wings.api_address = "127.0.0.1:9191".to_owned();
    changed.data_roots.volumes = root
        .path()
        .join("moved/volumes")
        .to_string_lossy()
        .into_owned();
    let answer = configure(&server, &changed).await;
    let data = answer.into_result().expect("the changed configure");

    assert_eq!(data["wings_config_changed"], true);
    let rendered = std::fs::read_to_string(&config_path).expect("the configuration");
    let yaml: serde_yaml::Value = serde_yaml::from_str(&rendered).expect("valid YAML");
    assert_eq!(yaml["api"]["port"], 9191);
    assert_eq!(yaml["system"]["data"], changed.data_roots.volumes.as_str());
    let modified = std::fs::metadata(&config_path)
        .expect("metadata")
        .modified()
        .expect("modified time");
    assert_ne!(modified, fixed, "the file was not rewritten");
}

struct RefusingReconciler;

#[async_trait]
impl ConfigReconciler for RefusingReconciler {
    fn supports_reconcile(&self) -> bool {
        true
    }

    async fn reconcile(
        &self,
        _desired: &DesiredIncusConfig,
    ) -> Result<ReconcileReport, DomainError> {
        Err(DomainError::unavailable("incus refused pool `leaf`"))
    }
}

#[tokio::test]
async fn node_configure_reports_a_refusal_with_its_reason() {
    let root = TempDir::new().expect("a temp root");
    let config_path = root.path().join("etc/config.yml");
    let server = server(root.path(), &config_path);

    let mut bad_location = node_config(root.path());
    let parent = root.path().join("parent");
    let outside = root.path().join("outside");
    std::fs::create_dir_all(&parent).expect("the parent");
    std::fs::create_dir_all(&outside).expect("the outside directory");
    bad_location.allowed_storage_parents = vec![parent.to_string_lossy().into_owned()];
    bad_location.storage_locations = vec![StorageLocation {
        name: "bad".to_owned(),
        kind: LocationKind::Directory,
        path: Some(outside.to_string_lossy().into_owned()),
        source: None,
        purpose: LocationPurpose::GameData,
        pool_driver: None,
    }];
    let answer = configure(&server, &bad_location).await;
    let error = answer.action_error().expect("a refusal");
    assert_eq!(error.code(), ErrorCode::Validation);
    assert!(error.message().contains("parent"), "{error:?}");

    let refusing = Arc::new(
        ActionServer::new(
            common::mock_registry(),
            common::identity(),
            Arc::new(common::empty_stats),
            Arc::new(common::TestSystem),
        )
        .with_container_root(root.path().join("container-root"))
        .with_wings_config_path(&config_path)
        .with_reconciler(Arc::new(RefusingReconciler)),
    );
    let mut with_pool = node_config(root.path());
    with_pool.incus.pools = vec![IncusPoolConfig {
        name: "leaf".to_owned(),
        driver: "dir".to_owned(),
        source: Some(root.path().join("pool").to_string_lossy().into_owned()),
        configuration: BTreeMap::new(),
    }];
    let answer = configure(&refusing, &with_pool).await;
    let error = answer.action_error().expect("a refusal");
    assert_eq!(error.code(), ErrorCode::Unavailable);
    assert!(error.message().contains("incus refused pool"), "{error:?}");
}
