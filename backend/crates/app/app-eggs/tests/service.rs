//! Egg service behavior: CRUD, deletion guards, inheritance, and variable
//! validation over in-memory repositories.

use std::collections::BTreeMap;
use std::sync::Arc;

use app_eggs::{EggChanges, EggService, EggVariableChanges, NewEgg, NewEggVariable};
use domain_eggs::fakes::{InMemoryEggRepository, InMemoryEggUsage, InMemoryEggVariableRepository};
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
}

fn fixture() -> Fixture {
    let eggs = Arc::new(InMemoryEggRepository::default());
    let variables = Arc::new(InMemoryEggVariableRepository::default());
    let usage = Arc::new(InMemoryEggUsage::default());
    let service = EggService::new(eggs.clone(), variables.clone(), usage.clone());
    Fixture {
        service,
        eggs,
        variables,
        usage,
    }
}

fn new_egg(name: &str, identifier: &str) -> NewEgg {
    NewEgg {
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
