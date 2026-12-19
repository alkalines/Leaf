//! Feature rules: declared features apply, undeclared ones do not, each
//! built-in rule validates its inputs, and extensions can register rules.

use std::collections::BTreeMap;
use std::sync::Arc;

use domain_eggs::{
    Egg, EggFeatureRule, EggSpec, EnvironmentFeatureRule, FeatureEffects, FeatureRegistry,
    ServerFeatureInput, java_major_version,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::EggId;

fn egg(features: &[&str]) -> Egg {
    Egg::new(
        EggId::new(),
        EggSpec {
            name: "Feature Egg".to_owned(),
            identifier: "feature-egg".to_owned(),
            docker_images: vec!["ghcr.io/pelican-eggs/yolks:java_21".to_owned()],
            startup_commands: vec!["java -jar server.jar".to_owned()],
            features: features
                .iter()
                .map(|feature| (*feature).to_owned())
                .collect(),
            ..EggSpec::default()
        },
    )
    .expect("valid egg")
}

fn token() -> String {
    "0123456789abcdef0123456789abcdef".to_owned()
}

fn input() -> ServerFeatureInput {
    ServerFeatureInput {
        image: "ghcr.io/pelican-eggs/yolks:java_21".to_owned(),
        variables: BTreeMap::from([("SERVER_GSL_TOKEN".to_owned(), token())]),
        disk_limit_mb: Some(8192),
    }
}

#[test]
fn declared_features_apply_their_rules() {
    let registry = FeatureRegistry::with_builtins();
    let egg = egg(&[
        "pid_limit",
        "steam_disk_space",
        "java_version",
        "eula",
        "gsl_token",
    ]);

    let effects = registry.apply(&egg, &input()).expect("features apply");

    assert_eq!(effects.process_limit, Some(512));
    assert!(effects.steam_disk_space_check);
    assert_eq!(effects.java_version, Some(21));
    assert_eq!(
        effects.environment.get("JAVA_VERSION"),
        Some(&"21".to_owned())
    );
    assert!(effects.eula_accepted);
    assert_eq!(effects.environment.get("EULA"), Some(&"true".to_owned()));
    assert_eq!(effects.gsl_token, Some(token()));
    assert_eq!(effects.environment.get("SERVER_GSL_TOKEN"), Some(&token()));
}

#[test]
fn undeclared_features_are_not_applied() {
    let registry = FeatureRegistry::with_builtins();
    let egg = egg(&[]);
    let input = ServerFeatureInput {
        image: "ghcr.io/example/java".to_owned(),
        variables: BTreeMap::from([("EULA".to_owned(), "false".to_owned())]),
        disk_limit_mb: Some(64),
    };

    let effects = registry.apply(&egg, &input).expect("no features apply");

    assert_eq!(effects, FeatureEffects::default());
}

#[test]
fn java_version_is_detected_from_common_image_tags() {
    assert_eq!(
        java_major_version("ghcr.io/pelican-eggs/yolks:java_17"),
        Some(17)
    );
    assert_eq!(
        java_major_version("ghcr.io/pelican-eggs/yolks:java-21"),
        Some(21)
    );
    assert_eq!(java_major_version("ghcr.io/example/java:java8"), Some(8));
    assert_eq!(java_major_version("eclipse-temurin:21-jre"), Some(21));
    assert_eq!(java_major_version("openjdk:8"), Some(8));
    assert_eq!(java_major_version("example/java:1.8"), Some(8));
    assert_eq!(java_major_version("example/jdk-17"), None);
    assert_eq!(java_major_version("ghcr.io/example/java"), None);
    assert_eq!(java_major_version("ghcr.io:5000/example/java"), None);
}

#[test]
fn java_version_feature_requires_a_versioned_image() {
    let registry = FeatureRegistry::with_builtins();
    let egg = egg(&["java_version"]);
    let input = ServerFeatureInput {
        image: "ghcr.io/example/java".to_owned(),
        ..ServerFeatureInput::default()
    };

    let error = registry.apply(&egg, &input).expect_err("no version");
    assert!(matches!(
        error,
        DomainError::Validation { field: "image", .. }
    ));
}

#[test]
fn steam_disk_space_requires_a_minimum_disk_limit() {
    let registry = FeatureRegistry::with_builtins();
    let egg = egg(&["steam_disk_space"]);

    let too_small = ServerFeatureInput {
        disk_limit_mb: Some(1024),
        ..ServerFeatureInput::default()
    };
    let error = registry.apply(&egg, &too_small).expect_err("too small");
    assert!(matches!(
        error,
        DomainError::Validation {
            field: "disk_limit",
            ..
        }
    ));

    let exact = ServerFeatureInput {
        disk_limit_mb: Some(5120),
        ..ServerFeatureInput::default()
    };
    assert!(
        registry
            .apply(&egg, &exact)
            .expect("minimum passes")
            .steam_disk_space_check
    );

    let unlimited = ServerFeatureInput::default();
    assert!(
        registry
            .apply(&egg, &unlimited)
            .expect("unlimited passes")
            .steam_disk_space_check
    );
}

#[test]
fn eula_feature_refuses_an_explicit_refusal() {
    let registry = FeatureRegistry::with_builtins();
    let egg = egg(&["eula"]);
    let refused = ServerFeatureInput {
        variables: BTreeMap::from([("EULA".to_owned(), "false".to_owned())]),
        ..ServerFeatureInput::default()
    };

    let error = registry.apply(&egg, &refused).expect_err("refused EULA");
    assert!(matches!(
        error,
        DomainError::Validation { field: "EULA", .. }
    ));

    let accepted = ServerFeatureInput {
        variables: BTreeMap::from([("EULA".to_owned(), "true".to_owned())]),
        ..ServerFeatureInput::default()
    };
    assert!(
        registry
            .apply(&egg, &accepted)
            .expect("accepted")
            .eula_accepted
    );
}

#[test]
fn gsl_token_feature_requires_a_valid_token() {
    let registry = FeatureRegistry::with_builtins();
    let egg = egg(&["gsl_token"]);

    let missing = ServerFeatureInput::default();
    let error = registry.apply(&egg, &missing).expect_err("missing token");
    assert!(matches!(
        error,
        DomainError::Validation {
            field: "SERVER_GSL_TOKEN",
            ..
        }
    ));

    let short = ServerFeatureInput {
        variables: BTreeMap::from([("SERVER_GSL_TOKEN".to_owned(), "abc".to_owned())]),
        ..ServerFeatureInput::default()
    };
    assert!(matches!(
        registry.apply(&egg, &short).expect_err("short token"),
        DomainError::Validation {
            field: "SERVER_GSL_TOKEN",
            ..
        }
    ));

    let spaced = ServerFeatureInput {
        variables: BTreeMap::from([(
            "SERVER_GSL_TOKEN".to_owned(),
            "0123456789abcdef 0123456789abcdef".to_owned(),
        )]),
        ..ServerFeatureInput::default()
    };
    assert!(matches!(
        registry.apply(&egg, &spaced).expect_err("spaced token"),
        DomainError::Validation {
            field: "SERVER_GSL_TOKEN",
            ..
        }
    ));
}

#[test]
fn unknown_features_are_rejected() {
    let registry = FeatureRegistry::with_builtins();
    let egg = egg(&["mystery"]);

    let error = registry.apply(&egg, &input()).expect_err("unknown feature");
    assert!(matches!(
        error,
        DomainError::Validation {
            field: "features",
            ..
        }
    ));
}

struct BannerRule;

impl EggFeatureRule for BannerRule {
    fn name(&self) -> &'static str {
        "banner"
    }

    fn apply(
        &self,
        _egg: &Egg,
        _input: &ServerFeatureInput,
        effects: &mut FeatureEffects,
    ) -> Result<(), DomainError> {
        effects
            .environment
            .insert("BANNER".to_owned(), "hello".to_owned());
        Ok(())
    }
}

#[test]
fn an_extension_can_register_another_feature_rule() {
    let mut registry = FeatureRegistry::with_builtins();
    registry
        .register(Arc::new(BannerRule))
        .expect("registers custom rule");
    assert!(registry.supports("banner"));

    let egg = egg(&["banner"]);
    let effects = registry.apply(&egg, &input()).expect("custom rule applies");
    assert_eq!(effects.environment.get("BANNER"), Some(&"hello".to_owned()));

    let error = registry
        .register(Arc::new(BannerRule))
        .expect_err("duplicate registration");
    assert!(matches!(error, DomainError::Conflict(_)));
}

#[test]
fn the_builtin_registry_lists_every_builtin_feature() {
    let registry = FeatureRegistry::with_builtins();
    assert_eq!(
        registry.feature_names(),
        vec![
            "eula",
            "gsl_token",
            "java_version",
            "pid_limit",
            "steam_disk_space"
        ]
    );
}

#[test]
fn environment_feature_rule_sets_declared_variables() {
    let mut registry = FeatureRegistry::with_builtins();
    let rule = EnvironmentFeatureRule::new(
        "custom_env",
        BTreeMap::from([("CUSTOM_FEATURE".to_owned(), "on".to_owned())]),
    )
    .expect("valid rule");
    registry.register(Arc::new(rule)).expect("registers");

    let effects = registry
        .apply(&egg(&["custom_env"]), &input())
        .expect("applies");
    assert_eq!(
        effects
            .environment
            .get("CUSTOM_FEATURE")
            .map(String::as_str),
        Some("on")
    );
    assert!(
        EnvironmentFeatureRule::new(
            "custom_env",
            BTreeMap::from([("bad name".to_owned(), "x".to_owned())])
        )
        .is_err()
    );
}
