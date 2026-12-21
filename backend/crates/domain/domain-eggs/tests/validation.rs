//! Variable validation rules: numeric, required, blank handling, and the
//! common Laravel-style rules eggs declare.
use std::collections::BTreeMap;

use domain_eggs::{EggVariable, VariableSpec, resolve_values};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{EggId, EggVariableId};

fn variable(rules: &[&str]) -> EggVariable {
    EggVariable::new(
        EggVariableId::new(),
        EggId::new(),
        VariableSpec {
            name: "Setting".to_owned(),
            env_variable: "SETTING".to_owned(),
            rules: rules.iter().map(|rule| (*rule).to_owned()).collect(),
            ..VariableSpec::default()
        },
    )
    .expect("a valid variable")
}

#[test]
fn numeric_rule_rejects_text_and_accepts_numbers() {
    let variable = variable(&["required", "numeric"]);

    assert!(matches!(
        variable
            .validate_value("text")
            .expect_err("text is not numeric"),
        DomainError::Validation { field: "value", .. }
    ));
    variable.validate_value("21").expect("a number");
    variable.validate_value("3.5").expect("a decimal");
}

#[test]
fn required_rule_rejects_blank_values() {
    let variable = variable(&["required"]);

    assert!(matches!(
        variable
            .validate_value("   ")
            .expect_err("blank is required"),
        DomainError::Validation { field: "value", .. }
    ));
}

#[test]
fn blank_values_are_accepted_when_the_variable_is_not_required() {
    let variable = variable(&["numeric"]);

    variable.validate_value("").expect("blank is allowed");
    variable.validate_value("  ").expect("whitespace is blank");
}

#[test]
fn range_choice_and_pattern_rules_apply() {
    let ranged = variable(&["integer", "min:1", "max:10"]);
    ranged.validate_value("5").expect("inside the range");
    assert!(ranged.validate_value("0").is_err(), "below the minimum");
    assert!(ranged.validate_value("11").is_err(), "above the maximum");

    let choice = variable(&["in:vanilla,paper"]);
    choice.validate_value("paper").expect("a listed choice");
    assert!(choice.validate_value("spigot").is_err(), "not listed");

    let pattern = variable(&["regex:/^[a-z]+$/"]);
    pattern
        .validate_value("paper")
        .expect("matches the pattern");
    assert!(pattern.validate_value("Paper1").is_err(), "does not match");

    let flag = variable(&["boolean"]);
    flag.validate_value("true").expect("a boolean");
    assert!(flag.validate_value("maybe").is_err(), "not a boolean");
}

#[test]
fn resolve_values_applies_overrides_defaults_and_names_missing_required() {
    let required = EggVariable::new(
        EggVariableId::new(),
        EggId::new(),
        VariableSpec {
            name: "User Agent".to_owned(),
            env_variable: "USER_AGENT".to_owned(),
            rules: vec!["required".to_owned()],
            ..VariableSpec::default()
        },
    )
    .expect("a valid variable");
    let version = EggVariable::new(
        EggVariableId::new(),
        EggId::new(),
        VariableSpec {
            name: "Version".to_owned(),
            env_variable: "VERSION".to_owned(),
            default_value: "latest".to_owned(),
            rules: vec!["max:20".to_owned()],
            ..VariableSpec::default()
        },
    )
    .expect("a valid variable");
    let variables = vec![required, version];

    let error = resolve_values(&variables, &BTreeMap::new()).expect_err("required is blank");
    assert!(
        matches!(
            error,
            DomainError::Validation {
                field: "egg_variables",
                ..
            }
        ),
        "{error}"
    );
    assert!(error.to_string().contains("USER_AGENT"), "{error}");

    let values = resolve_values(
        &variables,
        &BTreeMap::from([("USER_AGENT".to_owned(), "leaf/1.0".to_owned())]),
    )
    .expect("values resolve");
    assert_eq!(values["USER_AGENT"], "leaf/1.0");
    assert_eq!(values["VERSION"], "latest");
}
