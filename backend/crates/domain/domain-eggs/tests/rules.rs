//! Domain rules for eggs: validation, inheritance, deletion guards, and
//! reserved environment variable names.

use std::collections::BTreeMap;

use domain_eggs::{
    ConfigFile, ConfigReplacement, Egg, EggSpec, EggVariable, InstallScript, LogConfiguration,
    RESERVED_ENV_NAMES, StartupDetection, VariableSpec,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{EggId, EggVariableId};

fn egg_spec(name: &str) -> EggSpec {
    EggSpec {
        name: name.to_owned(),
        identifier: "test-egg".to_owned(),
        author: "author".to_owned(),
        description: "description".to_owned(),
        docker_images: vec!["ghcr.io/example/java:21".to_owned()],
        startup_commands: vec!["java -jar server.jar".to_owned()],
        ..EggSpec::default()
    }
}

fn variable_spec(env_variable: &str) -> VariableSpec {
    VariableSpec {
        name: "Java Version".to_owned(),
        env_variable: env_variable.to_owned(),
        default_value: "21".to_owned(),
        rules: vec!["required".to_owned(), "numeric".to_owned()],
        ..VariableSpec::default()
    }
}

#[test]
fn an_egg_stores_its_images_and_startup_commands() {
    let egg = Egg::new(EggId::new(), egg_spec("Vanilla Minecraft")).expect("valid egg");

    assert_eq!(egg.docker_images(), ["ghcr.io/example/java:21"]);
    assert_eq!(egg.startup_commands(), ["java -jar server.jar"]);
    assert_eq!(egg.identifier(), "test-egg");
}

#[test]
fn an_egg_without_an_image_is_rejected() {
    let mut spec = egg_spec("Empty");
    spec.docker_images.clear();

    let error = Egg::new(EggId::new(), spec).expect_err("no images");
    assert!(matches!(
        error,
        DomainError::Validation {
            field: "docker_images",
            ..
        }
    ));
}

#[test]
fn startup_commands_must_be_present_and_distinct() {
    let mut missing = egg_spec("Missing");
    missing.startup_commands.clear();
    assert!(matches!(
        Egg::new(EggId::new(), missing).expect_err("no startup"),
        DomainError::Validation {
            field: "startup_commands",
            ..
        }
    ));

    let mut duplicate = egg_spec("Duplicate");
    duplicate.startup_commands = vec!["run".to_owned(), "run".to_owned()];
    assert!(matches!(
        Egg::new(EggId::new(), duplicate).expect_err("duplicate startup"),
        DomainError::Validation {
            field: "startup_commands",
            ..
        }
    ));
}

#[test]
fn a_missing_identifier_is_derived_from_the_name() {
    let mut spec = egg_spec("Vanilla Minecraft");
    spec.identifier.clear();

    let egg = Egg::new(EggId::new(), spec).expect("valid egg");
    assert_eq!(egg.identifier(), "vanilla-minecraft");
}

#[test]
fn deletion_is_blocked_by_servers_and_children() {
    let egg = Egg::new(EggId::new(), egg_spec("Guarded")).expect("valid egg");

    assert!(matches!(
        egg.ensure_deletable(1, 0).expect_err("servers use it"),
        DomainError::Conflict(_)
    ));
    assert!(matches!(
        egg.ensure_deletable(0, 1).expect_err("children inherit it"),
        DomainError::Conflict(_)
    ));
    egg.ensure_deletable(0, 0).expect("unused");
}

#[test]
fn unset_configuration_and_script_fields_inherit_from_the_parent() {
    let mut parent_spec = egg_spec("Parent");
    parent_spec.install_script = Some(InstallScript {
        container: "ghcr.io/example/installer:alpine".to_owned(),
        entrypoint: "ash".to_owned(),
        privileged: true,
        script: "echo install".to_owned(),
    });
    parent_spec.config_files = Some(vec![ConfigFile {
        path: "server.properties".to_owned(),
        parser: "properties".to_owned(),
        find: BTreeMap::from([(
            "server-port".to_owned(),
            ConfigReplacement::Value("{{SERVER_PORT}}".to_owned()),
        )]),
    }]);
    parent_spec.startup_detection = Some(StartupDetection {
        done: vec!["Done (".to_owned()],
        strip_ansi: true,
    });
    parent_spec.stop_command = Some("stop".to_owned());
    parent_spec.log_configuration = Some(LogConfiguration {
        location: Some("logs/latest.log".to_owned()),
        directory: Some("logs".to_owned()),
    });
    let parent = Egg::new(EggId::new(), parent_spec).expect("valid parent");

    let mut child_spec = egg_spec("Child");
    child_spec.parent_id = Some(parent.id());
    let mut child = Egg::new(EggId::new(), child_spec).expect("valid child");
    child.apply_parent(&parent);

    assert_eq!(child.install_script(), parent.install_script());
    assert_eq!(child.config_files(), parent.config_files());
    assert_eq!(child.startup_detection(), parent.startup_detection());
    assert_eq!(child.stop_command(), parent.stop_command());
    assert_eq!(child.log_configuration(), parent.log_configuration());

    let mut overridden_spec = egg_spec("Override");
    overridden_spec.parent_id = Some(parent.id());
    overridden_spec.stop_command = Some("^SIGTERM".to_owned());
    let mut overridden = Egg::new(EggId::new(), overridden_spec).expect("valid child");
    overridden.apply_parent(&parent);
    assert_eq!(overridden.stop_command(), Some("^SIGTERM"));
    assert_eq!(overridden.install_script(), parent.install_script());
}

#[test]
fn a_variable_stores_its_default_and_rules() {
    let variable = EggVariable::new(
        EggVariableId::new(),
        EggId::new(),
        variable_spec("JAVA_VERSION"),
    )
    .expect("valid variable");

    assert_eq!(variable.env_variable(), "JAVA_VERSION");
    assert_eq!(variable.default_value(), "21");
    assert_eq!(variable.rules(), ["required", "numeric"]);
    assert!(variable.is_required());
    assert!(variable.user_viewable());
    assert!(variable.user_editable());
}

#[test]
fn reserved_environment_names_are_rejected() {
    for reserved in RESERVED_ENV_NAMES {
        let error = EggVariable::new(EggVariableId::new(), EggId::new(), variable_spec(reserved))
            .expect_err("reserved name");
        assert!(
            matches!(
                error,
                DomainError::Validation {
                    field: "env_variable",
                    ..
                }
            ),
            "{reserved} must be rejected"
        );
    }

    let lowercase = EggVariable::new(
        EggVariableId::new(),
        EggId::new(),
        variable_spec("server_port"),
    )
    .expect_err("reserved case-insensitively");
    assert!(matches!(
        lowercase,
        DomainError::Validation {
            field: "env_variable",
            ..
        }
    ));
}

#[test]
fn environment_names_allow_only_alphanumerics_dashes_and_underscores() {
    for invalid in ["", "SERVER PORT", "SERVER.PORT", "SERVER/PORT"] {
        assert!(
            EggVariable::new(EggVariableId::new(), EggId::new(), variable_spec(invalid)).is_err(),
            "`{invalid}` must be rejected"
        );
    }
    for valid in ["JAVA_VERSION", "MAX-PLAYERS", "X1"] {
        EggVariable::new(EggVariableId::new(), EggId::new(), variable_spec(valid))
            .expect("valid environment name");
    }
}
