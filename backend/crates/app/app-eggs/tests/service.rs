//! Egg service behavior: CRUD, deletion guards, inheritance, and variable
//! validation over in-memory repositories.

use std::collections::BTreeMap;
use std::sync::Arc;

use app_eggs::{
    EGG_DOCUMENT_VERSION, EggChanges, EggDocument, EggDocumentFormat, EggService,
    EggVariableChanges, EggVariableDocument, NewEgg, NewEggVariable, decode_document,
    encode_document,
};
use domain_eggs::fakes::{
    InMemoryEggRepository, InMemoryEggUpdateSource, InMemoryEggUsage, InMemoryEggVariableRepository,
};
use domain_eggs::{
    ConfigFile, ConfigReplacement, EggRepository, EggVariableRepository, InstallScript,
    LogConfiguration, StartupDetection,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::EggId;

struct Fixture {
    service: EggService,
    eggs: Arc<InMemoryEggRepository>,
    variables: Arc<InMemoryEggVariableRepository>,
    usage: Arc<InMemoryEggUsage>,
    updates: Arc<InMemoryEggUpdateSource>,
}

fn fixture() -> Fixture {
    let eggs = Arc::new(InMemoryEggRepository::default());
    let variables = Arc::new(InMemoryEggVariableRepository::default());
    let usage = Arc::new(InMemoryEggUsage::default());
    let updates = Arc::new(InMemoryEggUpdateSource::default());
    let service = EggService::new(
        eggs.clone(),
        variables.clone(),
        usage.clone(),
        updates.clone(),
    );
    Fixture {
        service,
        eggs,
        variables,
        usage,
        updates,
    }
}

fn new_egg(name: &str, identifier: &str) -> NewEgg {
    NewEgg {
        version: "1.0.0".to_owned(),
        name: name.to_owned(),
        identifier: identifier.to_owned(),
        author: "author".to_owned(),
        description: "description".to_owned(),
        icon: Some("https://example.com/icon.png".to_owned()),
        docker_images: vec!["ghcr.io/example/java:21".to_owned()],
        startup_commands: vec!["java -jar server.jar".to_owned()],
        install_script: None,
        config_files: None,
        startup_detection: None,
        stop_command: None,
        log_configuration: None,
        features: Vec::new(),
        file_denylist: Vec::new(),
        force_outgoing_ip: false,
        update_url: None,
        tags: Vec::new(),
        parent_id: None,
    }
}

fn new_variable(env_variable: &str) -> NewEggVariable {
    NewEggVariable {
        name: "Java Version".to_owned(),
        description: "The Java runtime version".to_owned(),
        env_variable: env_variable.to_owned(),
        default_value: "21".to_owned(),
        rules: vec!["required".to_owned(), "numeric".to_owned()],
        sort_order: 1,
        user_viewable: true,
        user_editable: true,
    }
}

#[tokio::test]
async fn an_egg_is_created_and_listed() {
    let fixture = fixture();
    let created = fixture
        .service
        .create_egg(new_egg("Vanilla Minecraft", "vanilla-minecraft"))
        .await
        .expect("creates");
    assert_eq!(created.docker_images(), ["ghcr.io/example/java:21"]);
    assert_eq!(created.startup_commands(), ["java -jar server.jar"]);
    assert_eq!(created.identifier(), "vanilla-minecraft");

    assert!(
        fixture
            .eggs
            .find_by_id(created.id())
            .await
            .expect("lookup")
            .is_some()
    );
    let listed = fixture.service.list_eggs().await.expect("lists");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id(), created.id());

    let fetched = fixture.service.get_egg(created.id()).await.expect("gets");
    assert_eq!(fetched, created);
}

#[tokio::test]
async fn an_egg_without_an_image_is_rejected() {
    let fixture = fixture();
    let mut request = new_egg("Empty", "empty");
    request.docker_images.clear();

    let error = fixture
        .service
        .create_egg(request)
        .await
        .expect_err("no images");
    assert!(matches!(
        error,
        DomainError::Validation {
            field: "docker_images",
            ..
        }
    ));
}

#[tokio::test]
async fn an_egg_identifier_is_unique() {
    let fixture = fixture();
    fixture
        .service
        .create_egg(new_egg("First", "shared"))
        .await
        .expect("creates");
    let error = fixture
        .service
        .create_egg(new_egg("Second", "shared"))
        .await
        .expect_err("duplicate identifier");
    assert!(matches!(error, DomainError::Conflict(_)));
}

#[tokio::test]
async fn deleting_an_egg_used_by_a_server_is_refused() {
    let fixture = fixture();
    let egg = fixture
        .service
        .create_egg(new_egg("Used", "used"))
        .await
        .expect("creates");
    fixture.usage.set_servers(egg.id(), 2);

    let error = fixture
        .service
        .delete_egg(egg.id())
        .await
        .expect_err("servers use it");
    assert!(matches!(error, DomainError::Conflict(_)));
    assert!(fixture.service.get_egg(egg.id()).await.is_ok());
}

#[tokio::test]
async fn deleting_an_egg_with_children_is_refused() {
    let fixture = fixture();
    let parent = fixture
        .service
        .create_egg(new_egg("Parent", "parent"))
        .await
        .expect("creates");
    let mut child_request = new_egg("Child", "child");
    child_request.parent_id = Some(parent.id());
    let child = fixture
        .service
        .create_egg(child_request)
        .await
        .expect("creates");

    let error = fixture
        .service
        .delete_egg(parent.id())
        .await
        .expect_err("children inherit it");
    assert!(matches!(error, DomainError::Conflict(_)));

    fixture
        .service
        .delete_egg(child.id())
        .await
        .expect("child is unused");
}

#[tokio::test]
async fn a_child_egg_inherits_unset_configuration_and_script_fields() {
    let fixture = fixture();
    let mut parent_request = new_egg("Parent", "parent");
    parent_request.install_script = Some(InstallScript {
        container: "ghcr.io/example/installer:alpine".to_owned(),
        entrypoint: "ash".to_owned(),
        privileged: true,
        script: "echo install".to_owned(),
    });
    parent_request.config_files = Some(vec![ConfigFile {
        path: "server.properties".to_owned(),
        parser: "properties".to_owned(),
        find: BTreeMap::from([(
            "server-port".to_owned(),
            ConfigReplacement::Value("{{SERVER_PORT}}".to_owned()),
        )]),
    }]);
    parent_request.startup_detection = Some(StartupDetection {
        done: vec!["Done (".to_owned()],
        strip_ansi: true,
    });
    parent_request.stop_command = Some("stop".to_owned());
    parent_request.log_configuration = Some(LogConfiguration {
        location: Some("logs/latest.log".to_owned()),
        directory: Some("logs".to_owned()),
    });
    let parent = fixture
        .service
        .create_egg(parent_request)
        .await
        .expect("creates parent");

    let mut child_request = new_egg("Child", "child");
    child_request.parent_id = Some(parent.id());
    let child = fixture
        .service
        .create_egg(child_request)
        .await
        .expect("creates child");

    let effective = fixture
        .service
        .get_egg(child.id())
        .await
        .expect("gets child");
    assert_eq!(effective.install_script(), parent.install_script());
    assert_eq!(effective.config_files(), parent.config_files());
    assert_eq!(effective.startup_detection(), parent.startup_detection());
    assert_eq!(effective.stop_command(), parent.stop_command());
    assert_eq!(effective.log_configuration(), parent.log_configuration());
    assert_eq!(effective.parent_id(), Some(parent.id()));

    let overridden = fixture
        .service
        .update_egg(
            child.id(),
            EggChanges {
                stop_command: Some("^SIGTERM".to_owned()),
                ..EggChanges::default()
            },
        )
        .await
        .expect("updates child");
    assert_eq!(overridden.stop_command(), Some("^SIGTERM"));
    assert_eq!(overridden.install_script(), parent.install_script());
}

#[tokio::test]
async fn unknown_parents_and_parent_cycles_are_rejected() {
    let fixture = fixture();
    let mut orphan = new_egg("Orphan", "orphan");
    orphan.parent_id = Some(EggId::new());
    let error = fixture
        .service
        .create_egg(orphan)
        .await
        .expect_err("unknown parent");
    assert!(matches!(error, DomainError::Validation { .. }));

    let parent = fixture
        .service
        .create_egg(new_egg("Parent", "parent"))
        .await
        .expect("creates parent");
    let mut child_request = new_egg("Child", "child");
    child_request.parent_id = Some(parent.id());
    let child = fixture
        .service
        .create_egg(child_request)
        .await
        .expect("creates child");

    let error = fixture
        .service
        .update_egg(
            parent.id(),
            EggChanges {
                parent_id: Some(child.id()),
                ..EggChanges::default()
            },
        )
        .await
        .expect_err("cycle");
    assert!(matches!(error, DomainError::Validation { .. }));
}

#[tokio::test]
async fn variables_are_created_listed_and_updated() {
    let fixture = fixture();
    let egg = fixture
        .service
        .create_egg(new_egg("Vanilla", "vanilla"))
        .await
        .expect("creates");

    let variable = fixture
        .service
        .create_variable(egg.id(), new_variable("JAVA_VERSION"))
        .await
        .expect("creates variable");
    assert_eq!(variable.default_value(), "21");
    assert!(variable.is_required());

    let listed = fixture
        .service
        .list_variables(egg.id())
        .await
        .expect("lists");
    assert_eq!(listed.len(), 1);

    let updated = fixture
        .service
        .update_variable(
            egg.id(),
            variable.id(),
            EggVariableChanges {
                default_value: Some("17".to_owned()),
                user_editable: Some(false),
                ..EggVariableChanges::default()
            },
        )
        .await
        .expect("updates");
    assert_eq!(updated.default_value(), "17");
    assert!(!updated.user_editable());

    fixture
        .service
        .delete_variable(egg.id(), variable.id())
        .await
        .expect("deletes");
    let remaining = fixture
        .service
        .list_variables(egg.id())
        .await
        .expect("lists");
    assert_eq!(remaining, Vec::<domain_eggs::EggVariable>::new());
}

#[tokio::test]
async fn reserved_environment_names_are_rejected() {
    let fixture = fixture();
    let egg = fixture
        .service
        .create_egg(new_egg("Vanilla", "vanilla"))
        .await
        .expect("creates");

    let error = fixture
        .service
        .create_variable(egg.id(), new_variable("SERVER_PORT"))
        .await
        .expect_err("reserved name");
    assert!(matches!(
        error,
        DomainError::Validation {
            field: "env_variable",
            ..
        }
    ));

    let variable = fixture
        .service
        .create_variable(egg.id(), new_variable("JAVA_VERSION"))
        .await
        .expect("creates");
    let error = fixture
        .service
        .update_variable(
            egg.id(),
            variable.id(),
            EggVariableChanges {
                env_variable: Some("server_memory".to_owned()),
                ..EggVariableChanges::default()
            },
        )
        .await
        .expect_err("reserved name");
    assert!(matches!(
        error,
        DomainError::Validation {
            field: "env_variable",
            ..
        }
    ));
}

#[tokio::test]
async fn duplicate_environment_names_are_refused() {
    let fixture = fixture();
    let egg = fixture
        .service
        .create_egg(new_egg("Vanilla", "vanilla"))
        .await
        .expect("creates");
    fixture
        .service
        .create_variable(egg.id(), new_variable("JAVA_VERSION"))
        .await
        .expect("creates");

    let error = fixture
        .service
        .create_variable(egg.id(), new_variable("JAVA_VERSION"))
        .await
        .expect_err("duplicate env name");
    assert!(matches!(error, DomainError::Conflict(_)));
}

#[tokio::test]
async fn deleting_an_egg_removes_its_variables() {
    let fixture = fixture();
    let egg = fixture
        .service
        .create_egg(new_egg("Vanilla", "vanilla"))
        .await
        .expect("creates");
    fixture
        .service
        .create_variable(egg.id(), new_variable("JAVA_VERSION"))
        .await
        .expect("creates");

    fixture.service.delete_egg(egg.id()).await.expect("deletes");
    let remaining = fixture
        .variables
        .list_by_egg(egg.id())
        .await
        .expect("lists");
    assert_eq!(remaining, Vec::<domain_eggs::EggVariable>::new());
}

fn egg_document() -> EggDocument {
    EggDocument {
        egg_version: "1.0.0".to_owned(),
        version: EGG_DOCUMENT_VERSION,
        name: "Vanilla Minecraft".to_owned(),
        identifier: "vanilla-minecraft".to_owned(),
        author: "support".to_owned(),
        description: "A game server template".to_owned(),
        icon: Some("https://example.com/icon.png".to_owned()),
        docker_images: vec!["ghcr.io/example/java:21".to_owned()],
        startup_commands: vec!["java -jar server.jar".to_owned()],
        install_script: Some(InstallScript {
            container: "ghcr.io/example/installer:alpine".to_owned(),
            entrypoint: "ash".to_owned(),
            privileged: true,
            script: "echo install".to_owned(),
        }),
        config_files: Some(vec![ConfigFile {
            path: "server.properties".to_owned(),
            parser: "properties".to_owned(),
            find: BTreeMap::from([(
                "server-port".to_owned(),
                ConfigReplacement::Value("{{SERVER_PORT}}".to_owned()),
            )]),
        }]),
        startup_detection: Some(StartupDetection {
            done: vec!["Done (".to_owned()],
            strip_ansi: true,
        }),
        stop_command: Some("stop".to_owned()),
        log_configuration: Some(LogConfiguration {
            location: Some("logs/latest.log".to_owned()),
            directory: Some("logs".to_owned()),
        }),
        features: vec!["java_version".to_owned()],
        file_denylist: vec!["server.jar".to_owned()],
        force_outgoing_ip: true,
        update_url: Some("https://example.com/update".to_owned()),
        tags: vec!["minecraft".to_owned()],
        variables: vec![variable_document("JAVA_VERSION")],
    }
}

fn variable_document(env_variable: &str) -> EggVariableDocument {
    EggVariableDocument {
        name: "Java Version".to_owned(),
        description: "The Java runtime version".to_owned(),
        env_variable: env_variable.to_owned(),
        default_value: "21".to_owned(),
        rules: vec!["required".to_owned(), "numeric".to_owned()],
        sort_order: 1,
        user_viewable: true,
        user_editable: true,
    }
}

#[tokio::test]
async fn an_exported_egg_document_imports_back_as_a_new_egg() {
    let fixture = fixture();
    let original = fixture
        .service
        .import_egg(egg_document())
        .await
        .expect("imports");
    let document = fixture
        .service
        .export_egg(original.id())
        .await
        .expect("exports");
    assert_eq!(document.version, EGG_DOCUMENT_VERSION);
    assert_eq!(document.name, original.name());
    assert_eq!(document.docker_images, original.docker_images());
    assert_eq!(document.startup_commands, original.startup_commands());
    assert_eq!(document.variables.len(), 1);

    let imported = fixture
        .service
        .import_egg(document)
        .await
        .expect("re-imports");
    assert_ne!(imported.id(), original.id());
    assert_ne!(imported.identifier(), original.identifier());
    assert_eq!(imported.docker_images(), original.docker_images());
    assert_eq!(imported.startup_commands(), original.startup_commands());
    assert_eq!(imported.install_script(), original.install_script());
    assert_eq!(imported.config_files(), original.config_files());
    assert_eq!(imported.startup_detection(), original.startup_detection());
    assert_eq!(imported.stop_command(), original.stop_command());
    assert_eq!(imported.log_configuration(), original.log_configuration());
    assert_eq!(imported.features(), original.features());
    assert_eq!(imported.file_denylist(), original.file_denylist());
    assert_eq!(imported.force_outgoing_ip(), original.force_outgoing_ip());
    assert_eq!(imported.update_url(), original.update_url());
    assert_eq!(imported.tags(), original.tags());

    let original_variables = fixture
        .service
        .list_variables(original.id())
        .await
        .expect("lists");
    let imported_variables = fixture
        .service
        .list_variables(imported.id())
        .await
        .expect("lists");
    assert_eq!(imported_variables.len(), original_variables.len());
    let (before, after) = (&original_variables[0], &imported_variables[0]);
    assert_eq!(after.name(), before.name());
    assert_eq!(after.description(), before.description());
    assert_eq!(after.env_variable(), before.env_variable());
    assert_eq!(after.default_value(), before.default_value());
    assert_eq!(after.rules(), before.rules());
    assert_eq!(after.sort_order(), before.sort_order());
    assert_eq!(after.user_viewable(), before.user_viewable());
    assert_eq!(after.user_editable(), before.user_editable());
}

#[tokio::test]
async fn importing_reserved_environment_names_rewrites_variables_and_startup() {
    let fixture = fixture();
    let mut document = egg_document();
    document.startup_commands = vec![
        "java -Dport={{SERVER_PORT}} -Xmx{{server_memory}}M -Dlocation={{P_SERVER_LOCATION}} -jar server.jar"
            .to_owned(),
    ];
    document.variables = vec![
        variable_document("SERVER_PORT"),
        variable_document("server_memory"),
        variable_document("P_SERVER_LOCATION"),
        variable_document("JAVA_VERSION"),
    ];

    let imported = fixture.service.import_egg(document).await.expect("imports");
    assert_eq!(
        imported.startup_commands(),
        [
            "java -Dport={{EGG_SERVER_PORT}} -Xmx{{EGG_server_memory}}M -Dlocation={{EGG_P_SERVER_LOCATION}} -jar server.jar"
        ]
    );
    let variables = fixture
        .service
        .list_variables(imported.id())
        .await
        .expect("lists");
    let names: Vec<&str> = variables
        .iter()
        .map(domain_eggs::EggVariable::env_variable)
        .collect();
    assert_eq!(
        names,
        [
            "EGG_SERVER_PORT",
            "EGG_server_memory",
            "EGG_P_SERVER_LOCATION",
            "JAVA_VERSION"
        ]
    );
}

#[tokio::test]
async fn a_rewritten_name_does_not_collide_with_an_existing_variable() {
    let fixture = fixture();
    let mut document = egg_document();
    document.startup_commands = vec!["run {{SERVER_PORT}} {{EGG_SERVER_PORT}}".to_owned()];
    document.variables = vec![
        variable_document("SERVER_PORT"),
        variable_document("EGG_SERVER_PORT"),
    ];

    let imported = fixture.service.import_egg(document).await.expect("imports");
    assert_eq!(
        imported.startup_commands(),
        ["run {{EGG_2_SERVER_PORT}} {{EGG_SERVER_PORT}}"]
    );
    let variables = fixture
        .service
        .list_variables(imported.id())
        .await
        .expect("lists");
    let names: Vec<&str> = variables
        .iter()
        .map(domain_eggs::EggVariable::env_variable)
        .collect();
    assert_eq!(names, ["EGG_2_SERVER_PORT", "EGG_SERVER_PORT"]);
}

#[tokio::test]
async fn malformed_documents_are_rejected_without_creating_an_egg() {
    let fixture = fixture();

    let mut unsupported = egg_document();
    unsupported.version = EGG_DOCUMENT_VERSION + 1;
    let error = fixture
        .service
        .import_egg(unsupported)
        .await
        .expect_err("unsupported version");
    assert!(matches!(
        error,
        DomainError::Validation {
            field: "version",
            ..
        }
    ));

    let mut no_images = egg_document();
    no_images.docker_images.clear();
    let error = fixture
        .service
        .import_egg(no_images)
        .await
        .expect_err("no images");
    assert!(matches!(
        error,
        DomainError::Validation {
            field: "docker_images",
            ..
        }
    ));

    let mut no_startup = egg_document();
    no_startup.startup_commands.clear();
    let error = fixture
        .service
        .import_egg(no_startup)
        .await
        .expect_err("no startup");
    assert!(matches!(
        error,
        DomainError::Validation {
            field: "startup_commands",
            ..
        }
    ));

    let mut blank_name = egg_document();
    blank_name.name = "   ".to_owned();
    let error = fixture
        .service
        .import_egg(blank_name)
        .await
        .expect_err("blank name");
    assert!(matches!(
        error,
        DomainError::Validation { field: "name", .. }
    ));

    let mut invalid_env = egg_document();
    invalid_env.variables = vec![variable_document("BAD NAME")];
    let error = fixture
        .service
        .import_egg(invalid_env)
        .await
        .expect_err("invalid env name");
    assert!(matches!(
        error,
        DomainError::Validation {
            field: "env_variable",
            ..
        }
    ));

    let mut duplicate_env = egg_document();
    duplicate_env.variables = vec![
        variable_document("JAVA_VERSION"),
        variable_document("JAVA_VERSION"),
    ];
    let error = fixture
        .service
        .import_egg(duplicate_env)
        .await
        .expect_err("duplicate env name");
    assert!(matches!(
        error,
        DomainError::Validation {
            field: "env_variable",
            ..
        }
    ));

    let eggs = fixture.service.list_eggs().await.expect("lists");
    assert_eq!(eggs, Vec::<domain_eggs::Egg>::new());
}

#[tokio::test]
async fn importing_an_existing_identifier_creates_a_unique_one() {
    let fixture = fixture();
    let original = fixture
        .service
        .import_egg(egg_document())
        .await
        .expect("imports");
    let imported = fixture
        .service
        .import_egg(egg_document())
        .await
        .expect("imports again");
    assert_eq!(original.identifier(), "vanilla-minecraft");
    assert_eq!(imported.identifier(), "vanilla-minecraft-2");
}

#[tokio::test]
async fn checking_an_egg_update_reports_a_newer_version() {
    let fixture = fixture();
    let mut egg = new_egg("Vanilla", "vanilla");
    egg.update_url = Some("https://example.com/egg.json".to_owned());
    let created = fixture.service.create_egg(egg).await.expect("creates");
    fixture
        .updates
        .advertise("https://example.com/egg.json", "1.2.0");

    let available = fixture
        .service
        .check_update(created.id())
        .await
        .expect("checks");
    assert_eq!(available.as_deref(), Some("1.2.0"));
    let refreshed = fixture.service.get_egg(created.id()).await.expect("reads");
    assert_eq!(refreshed.update_available(), Some("1.2.0"));
}

#[tokio::test]
async fn checking_an_egg_update_reports_no_update_when_not_newer() {
    let fixture = fixture();
    let mut egg = new_egg("Vanilla", "vanilla");
    egg.update_url = Some("https://example.com/egg.json".to_owned());
    let created = fixture.service.create_egg(egg).await.expect("creates");

    fixture
        .updates
        .advertise("https://example.com/egg.json", "2.0.0");
    assert_eq!(
        fixture
            .service
            .check_update(created.id())
            .await
            .expect("checks"),
        Some("2.0.0".to_owned())
    );

    fixture
        .updates
        .advertise("https://example.com/egg.json", "1.0.0");
    assert_eq!(
        fixture
            .service
            .check_update(created.id())
            .await
            .expect("checks"),
        None
    );
    let refreshed = fixture.service.get_egg(created.id()).await.expect("reads");
    assert_eq!(refreshed.update_available(), None);

    fixture
        .updates
        .advertise("https://example.com/egg.json", "0.9.0");
    assert_eq!(
        fixture
            .service
            .check_update(created.id())
            .await
            .expect("checks"),
        None
    );
}

#[tokio::test]
async fn a_yaml_exported_document_round_trips_through_import() {
    let fixture = fixture();
    let original = fixture
        .service
        .import_egg(egg_document())
        .await
        .expect("imports");
    let document = fixture
        .service
        .export_egg(original.id())
        .await
        .expect("exports");

    let yaml = encode_document(&document, EggDocumentFormat::Yaml).expect("encodes YAML");
    let decoded: EggDocument =
        decode_document(&yaml, Some("application/yaml")).expect("decodes YAML");
    assert_eq!(decoded, document);

    let imported = fixture
        .service
        .import_egg(decoded)
        .await
        .expect("re-imports");
    assert_ne!(imported.id(), original.id());
    assert_eq!(imported.version(), original.version());
    assert_eq!(imported.docker_images(), original.docker_images());
    assert_eq!(imported.startup_commands(), original.startup_commands());
    assert_eq!(imported.update_url(), original.update_url());
}
