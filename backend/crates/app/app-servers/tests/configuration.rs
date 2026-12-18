//! Server configuration assembly: egg configuration files, process
//! configuration, mounts, environment, and startup resolution.

use std::collections::BTreeMap;
use std::sync::Arc;

use app_mounts::{MountService, NewMount};
use app_servers::{Actor, ConfigurationService, ServerService, StopKind};
use domain_eggs::fakes::{InMemoryEggRepository, InMemoryEggVariableRepository};
use domain_eggs::{
    ConfigFile, ConfigReplacement, Egg, EggRepository, EggSpec, EggVariable, EggVariableRepository,
    LogConfiguration, StartupDetection, VariableSpec,
};
use domain_mounts::fakes::InMemoryMountRepository;
use domain_nodes::fakes::{FakeNodeGateway, InMemoryNodeRepository};
use domain_nodes::{Node, NodeRepository, NodeStatus};
use domain_servers::fakes::{FakeJobQueue, InMemoryServerRepository};
use domain_servers::{Allocation, Server, ServerKind, ServerOwner, ServerRepository, ServerSpec};
use leaf_kernel::id::{AllocationId, EggId, NodeId, ServerId, UserId};

fn spec() -> ServerSpec {
    ServerSpec::builder()
        .cores(2)
        .memory_mb(1024)
        .disk_gb(10)
        .image("ghcr.io/example/java:21")
        .build()
        .expect("a valid spec")
}

fn actor(user: UserId) -> Actor {
    Actor {
        user_id: user,
        is_admin: false,
        organizations: Vec::new(),
        allowed_nodes: None,
        server_access: None,
        access_token: None,
    }
}

struct Fixture {
    service: ConfigurationService,
    mounts: Arc<MountService>,
    gateway: Arc<FakeNodeGateway>,
    owner: UserId,
    node: NodeId,
    server: Server,
    egg: EggId,
}

#[expect(
    clippy::too_many_lines,
    reason = "the fixture assembles the server, egg, allocation, mounts, and services in one place"
)]
async fn fixture_inner(
    config_files: Option<Vec<ConfigFile>>,
    startup_detection: Option<StartupDetection>,
    stop_command: Option<String>,
    log_configuration: Option<LogConfiguration>,
    variables: Vec<VariableSpec>,
    egg_features: Vec<String>,
    extensions: Option<Arc<domain_extensions::ExtensionPointRegistry>>,
) -> Fixture {
    let node_id = NodeId::new();
    let nodes = Arc::new(InMemoryNodeRepository::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let jobs = Arc::new(FakeJobQueue::default());
    let gateway = Arc::new(FakeNodeGateway::answering_for(node_id));
    let databases = Arc::new(app_databases::DatabaseService::new(
        Arc::new(domain_databases::fakes::InMemoryDatabaseHostRepository::default()),
        Arc::new(domain_databases::fakes::InMemoryServerDatabaseRepository::default()),
        Arc::new(domain_databases::fakes::FakeDatabaseHost::default()),
        servers.clone(),
        Arc::new(leaf_kernel::fakes::ReverseCipher),
        Arc::new(app_operations::ActivityService::new(
            Arc::new(domain_operations::fakes::InMemoryActivityRepository::default()),
            Arc::new(leaf_kernel::clock::SystemClock),
        )),
    ));
    let server_service = Arc::new(ServerService::new(
        servers.clone(),
        nodes.clone(),
        jobs,
        gateway.clone(),
        Arc::new(domain_servers::fakes::InMemoryConsoleSessionRepository::default()),
        Arc::new(leaf_kernel::fakes::ReverseCipher),
        Arc::new(domain_servers::addresses::FakeAddressAllocator::new()),
        Arc::new(domain_platform::ports::InMemoryVpsPlanRepository::default()),
        Arc::new(domain_storage::fakes::InMemoryVolumeRepository::default()),
        Arc::new(domain_networking::fakes::InMemoryVpcRepository::default()),
        Arc::new(domain_operations::fakes::InMemoryAuditLogRepository::default()),
        Arc::new(domain_platform::ports::InMemoryPassthroughDeviceRepository::default()),
        Arc::new(app_operations::ActivityService::new(
            Arc::new(domain_operations::fakes::InMemoryActivityRepository::default()),
            Arc::new(leaf_kernel::clock::SystemClock),
        )),
        Arc::new(domain_backups::fakes::InMemoryBackupRepository::default()),
        Arc::new(domain_backups::fakes::InMemoryRestoreRepository::default()),
        databases.clone(),
        Arc::new(domain_operations::fakes::InMemoryTaskRepository::default()),
    ));
    let egg_repo = Arc::new(InMemoryEggRepository::default());
    let variable_repo = Arc::new(InMemoryEggVariableRepository::default());
    let mount_service = Arc::new(MountService::new(Arc::new(
        InMemoryMountRepository::default(),
    )));
    let mut configuration = ConfigurationService::new(
        server_service.clone(),
        egg_repo.clone(),
        variable_repo.clone(),
        mount_service.clone(),
    );
    if let Some(registry) = extensions {
        configuration = configuration
            .with_extension_points(&registry)
            .expect("extension features register");
    }

    let node = Node::new(
        node_id,
        "node-a".to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        NodeStatus::Online,
    )
    .expect("a valid node");
    nodes.create(&node).await.expect("stores the node");

    let egg = Egg::new(
        EggId::new(),
        EggSpec {
            name: "Vanilla Minecraft".to_owned(),
            identifier: "vanilla-minecraft".to_owned(),
            author: "support".to_owned(),
            description: "A game server template".to_owned(),
            docker_images: vec!["ghcr.io/example/java:21".to_owned()],
            startup_commands: vec![
                "java -Xmx{{SERVER_MEMORY}}M -Dport={{SERVER_PORT}} -Dmotd={{MOTD}} -jar server.jar"
                    .to_owned(),
            ],
            config_files,
            startup_detection,
            stop_command,
            log_configuration,
            features: egg_features,
            ..EggSpec::default()
        },
    )
    .expect("a valid egg");
    egg_repo.create(&egg).await.expect("stores the egg");
    for variable in variables {
        variable_repo
            .create(
                &EggVariable::new(leaf_kernel::id::EggVariableId::new(), egg.id(), variable)
                    .expect("a valid variable"),
            )
            .await
            .expect("stores the variable");
    }

    let owner = UserId::new();
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        node_id,
        "game".to_owned(),
        ServerKind::Game,
        spec(),
    )
    .expect("a valid server");
    server.set_provider_id(Some("provider-id".to_owned()));
    server.mark_running().expect("provisioning runs");
    server.set_egg_id(Some(egg.id()));
    server.set_startup(Some(egg.startup_commands()[0].clone()));
    server.set_variable("MOTD", "hello");
    servers.create(&server).await.expect("stores the server");

    let allocation = Allocation::new(
        AllocationId::new(),
        node_id,
        "10.0.0.5".parse().expect("an address"),
        25565,
    );
    servers
        .create_allocation(&allocation)
        .await
        .expect("stores the allocation");
    servers
        .bind_allocation(allocation.id(), server.id())
        .await
        .expect("binds the allocation");
    let mut bound = servers
        .find_allocation(allocation.id())
        .await
        .expect("reads")
        .expect("stored");
    bound.set_primary(true);
    servers
        .update_allocation(&bound)
        .await
        .expect("updates the allocation");

    Fixture {
        service: configuration,
        mounts: mount_service,
        gateway,
        owner,
        node: node_id,
        server,
        egg: egg.id(),
    }
}

async fn fixture(
    config_files: Option<Vec<ConfigFile>>,
    startup_detection: Option<StartupDetection>,
    stop_command: Option<String>,
    log_configuration: Option<LogConfiguration>,
    variables: Vec<VariableSpec>,
) -> Fixture {
    fixture_inner(
        config_files,
        startup_detection,
        stop_command,
        log_configuration,
        variables,
        Vec::new(),
        None,
    )
    .await
}

fn variable(env_variable: &str, default_value: &str) -> VariableSpec {
    VariableSpec {
        name: env_variable.to_owned(),
        env_variable: env_variable.to_owned(),
        default_value: default_value.to_owned(),
        ..VariableSpec::default()
    }
}

fn config_file(path: &str, parser: &str, find: BTreeMap<String, ConfigReplacement>) -> ConfigFile {
    ConfigFile {
        path: path.to_owned(),
        parser: parser.to_owned(),
        find,
    }
}

#[tokio::test]
async fn config_file_resolves_variable_and_server_placeholders() {
    let fixture = fixture(
        Some(vec![config_file(
            "server.properties",
            "properties",
            BTreeMap::from([
                (
                    "motd".to_owned(),
                    ConfigReplacement::Value("{{MOTD}}".to_owned()),
                ),
                (
                    "server-port".to_owned(),
                    ConfigReplacement::Value("{{SERVER_PORT}}".to_owned()),
                ),
            ]),
        )]),
        None,
        None,
        None,
        vec![variable("MOTD", "default")],
    )
    .await;

    let configuration = fixture
        .service
        .configuration(actor(fixture.owner), fixture.server.id())
        .await
        .expect("resolves the configuration");

    let config = configuration
        .process_configuration
        .configs
        .first()
        .expect("the config file is included");
    assert_eq!(config.file, "server.properties");
    assert_eq!(config.parser, "properties");
    let replacements: BTreeMap<&str, &str> = config
        .replace
        .iter()
        .map(|replacement| {
            (
                replacement.match_key.as_str(),
                replacement.replace_with.as_str(),
            )
        })
        .collect();
    assert_eq!(
        replacements,
        BTreeMap::from([("motd", "hello"), ("server-port", "25565")])
    );
}

#[tokio::test]
async fn conditional_replacement_includes_only_the_matching_value() {
    let fixture = fixture(
        Some(vec![config_file(
            "server.properties",
            "properties",
            BTreeMap::from([(
                "difficulty".to_owned(),
                ConfigReplacement::Conditional(BTreeMap::from([
                    ("easy".to_owned(), "0".to_owned()),
                    ("hard".to_owned(), "3".to_owned()),
                ])),
            )]),
        )]),
        None,
        None,
        None,
        vec![variable("DIFFICULTY", "hard")],
    )
    .await;

    let configuration = fixture
        .service
        .configuration(actor(fixture.owner), fixture.server.id())
        .await
        .expect("resolves the configuration");

    let config = configuration
        .process_configuration
        .configs
        .first()
        .expect("the config file is included");
    assert_eq!(config.replace.len(), 1);
    assert_eq!(config.replace[0].match_key, "difficulty");
    assert_eq!(config.replace[0].replace_with, "3");
}

#[tokio::test]
async fn malformed_config_entry_is_skipped_and_the_rest_is_kept() {
    let fixture = fixture(
        Some(vec![
            config_file("empty.properties", "properties", BTreeMap::new()),
            config_file(
                "server.properties",
                "properties",
                BTreeMap::from([(
                    "motd".to_owned(),
                    ConfigReplacement::Value("{{MOTD}}".to_owned()),
                )]),
            ),
        ]),
        None,
        None,
        None,
        vec![variable("MOTD", "default")],
    )
    .await;

    let configuration = fixture
        .service
        .configuration(actor(fixture.owner), fixture.server.id())
        .await
        .expect("resolves the configuration");

    let files: Vec<&str> = configuration
        .process_configuration
        .configs
        .iter()
        .map(|config| config.file.as_str())
        .collect();
    assert_eq!(files, vec!["server.properties"]);
}

#[tokio::test]
async fn stop_command_starting_with_caret_becomes_a_kill_signal() {
    let fixture = fixture(None, None, Some("^SIGTERM".to_owned()), None, Vec::new()).await;

    let configuration = fixture
        .service
        .configuration(actor(fixture.owner), fixture.server.id())
        .await
        .expect("resolves the configuration");

    assert_eq!(
        configuration.process_configuration.stop.kind,
        StopKind::Signal
    );
    assert_eq!(configuration.process_configuration.stop.value, "SIGTERM");
}

#[tokio::test]
async fn console_stop_command_is_sent_as_a_command() {
    let fixture = fixture(None, None, Some("stop".to_owned()), None, Vec::new()).await;

    let configuration = fixture
        .service
        .configuration(actor(fixture.owner), fixture.server.id())
        .await
        .expect("resolves the configuration");

    assert_eq!(
        configuration.process_configuration.stop.kind,
        StopKind::Command
    );
    assert_eq!(configuration.process_configuration.stop.value, "stop");
}

#[tokio::test]
async fn startup_detection_lines_and_ansi_setting_are_sent() {
    let fixture = fixture(
        None,
        Some(StartupDetection {
            done: vec!["Done (".to_owned(), "Listening on".to_owned()],
            strip_ansi: true,
        }),
        None,
        None,
        Vec::new(),
    )
    .await;

    let configuration = fixture
        .service
        .configuration(actor(fixture.owner), fixture.server.id())
        .await
        .expect("resolves the configuration");

    let startup = &configuration.process_configuration.startup;
    assert_eq!(startup.done, vec!["Done (", "Listening on"]);
    assert!(startup.strip_ansi);
}

#[tokio::test]
async fn log_configuration_is_included() {
    let fixture = fixture(
        None,
        None,
        None,
        Some(LogConfiguration {
            location: Some("logs/latest.log".to_owned()),
            directory: Some("logs".to_owned()),
        }),
        Vec::new(),
    )
    .await;

    let configuration = fixture
        .service
        .configuration(actor(fixture.owner), fixture.server.id())
        .await
        .expect("resolves the configuration");

    let log = &configuration.process_configuration.log_configuration;
    assert_eq!(log.location.as_deref(), Some("logs/latest.log"));
    assert_eq!(log.directory.as_deref(), Some("logs"));
}

#[tokio::test]
async fn server_configuration_includes_applicable_mounts() {
    let fixture = fixture(None, None, None, None, Vec::new()).await;
    let matching = fixture
        .mounts
        .create(
            NewMount {
                name: "shared".to_owned(),
                description: None,
                source: "/srv/shared".to_owned(),
                target: "/mnt/shared".to_owned(),
                read_only: true,
                user_mountable: false,
            },
            None,
        )
        .await
        .expect("creates the mount");
    fixture
        .mounts
        .add_node(matching.id(), fixture.node, None)
        .await
        .expect("associates the node");
    fixture
        .mounts
        .add_egg(matching.id(), fixture.egg, None)
        .await
        .expect("associates the egg");
    let other = fixture
        .mounts
        .create(
            NewMount {
                name: "other".to_owned(),
                description: None,
                source: "/srv/other".to_owned(),
                target: "/mnt/other".to_owned(),
                read_only: false,
                user_mountable: false,
            },
            None,
        )
        .await
        .expect("creates the other mount");
    fixture
        .mounts
        .add_node(other.id(), NodeId::new(), None)
        .await
        .expect("associates the other node");

    let configuration = fixture
        .service
        .configuration(actor(fixture.owner), fixture.server.id())
        .await
        .expect("resolves the configuration");

    assert_eq!(
        configuration.mounts,
        vec![domain_mounts::AppliedMount {
            source: "/srv/shared".to_owned(),
            target: "/mnt/shared".to_owned(),
            read_only: true,
        }]
    );
}

#[tokio::test]
async fn environment_startup_image_and_allocations_resolve() {
    let fixture = fixture(None, None, None, None, vec![variable("MOTD", "default")]).await;

    let configuration = fixture
        .service
        .configuration(actor(fixture.owner), fixture.server.id())
        .await
        .expect("resolves the configuration");

    assert_eq!(configuration.image, "ghcr.io/example/java:21");
    assert_eq!(
        configuration.startup,
        "java -Xmx1024M -Dport=25565 -Dmotd=hello -jar server.jar"
    );
    assert_eq!(configuration.environment["SERVER_MEMORY"], "1024");
    assert_eq!(configuration.environment["SERVER_PORT"], "25565");
    assert_eq!(configuration.environment["SERVER_IP"], "10.0.0.5");
    assert_eq!(
        configuration.environment["SERVER_UUID"],
        fixture.server.id().to_string()
    );
    assert_eq!(configuration.environment["MOTD"], "hello");
    assert_eq!(configuration.allocations.len(), 1);
    assert_eq!(configuration.allocations[0].port, 25565);
    assert!(configuration.allocations[0].primary);
}

#[tokio::test]
async fn extension_egg_feature_applies_environment_to_server_configuration() {
    let registry = Arc::new(domain_extensions::ExtensionPointRegistry::new());
    registry
        .register(
            "feature-plus",
            domain_extensions::ResolvedExtensionPoints {
                egg_features: vec![domain_extensions::EggFeatureDefinition {
                    name: "custom_env".into(),
                    label: "Custom environment".into(),
                    environment: BTreeMap::from([("CUSTOM_FEATURE".to_owned(), "on".to_owned())]),
                }],
                ..domain_extensions::ResolvedExtensionPoints::default()
            },
        )
        .expect("register feature");
    let fixture = fixture_inner(
        None,
        None,
        None,
        None,
        Vec::new(),
        vec!["custom_env".to_owned()],
        Some(registry),
    )
    .await;

    let configuration = fixture
        .service
        .server_configuration(&fixture.server)
        .await
        .expect("configuration resolves");
    assert_eq!(
        configuration
            .environment
            .get("CUSTOM_FEATURE")
            .map(String::as_str),
        Some("on")
    );
}

#[tokio::test]
async fn applying_configuration_sends_the_updated_memory_limit_to_the_node() {
    let mut fixture = fixture(None, None, None, None, Vec::new()).await;
    let mut resized = fixture.server.clone();
    resized.begin_resize().expect("resizing starts");
    let spec = ServerSpec::builder()
        .cores(2)
        .memory_mb(2048)
        .disk_gb(10)
        .image("ghcr.io/example/java:21")
        .build()
        .expect("a valid spec");
    resized.complete_resize(spec).expect("the resize completes");
    fixture.server = resized;

    fixture
        .service
        .apply_configuration(&fixture.server)
        .await
        .expect("the configuration is sent");

    let sent = fixture.gateway.instance_configs();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "provider-id");
    assert_eq!(sent[0].1.memory_mb, 2048);
    assert_eq!(sent[0].1.environment["SERVER_MEMORY"], "2048");
    assert_eq!(sent[0].1.allocations[0].port, 25565);
    assert!(sent[0].1.process_configuration.contains("startup"));
}
