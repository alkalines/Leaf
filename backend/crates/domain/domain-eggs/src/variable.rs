//! Egg variables: validated environment variables with reserved names.

use std::collections::BTreeMap;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{EggId, EggVariableId};
use serde::{Deserialize, Serialize};

/// Environment names the panel reserves for server values.
pub const RESERVED_ENV_NAMES: &[&str] = &[
    "SERVER_IP",
    "SERVER_PORT",
    "SERVER_MEMORY",
    "SERVER_UUID",
    "SERVER_STARTUP",
    "P_SERVER_UUID",
    "P_SERVER_LOCATION",
    "P_SERVER_ALLOCATION_LIMIT",
];

/// Deserialize validation rules from either a `|`-separated string or a list.
///
/// # Errors
///
/// Returns a serde error when the value is neither a string nor a list of
/// strings.
pub fn deserialize_rules<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Rules {
        One(String),
        Many(Vec<String>),
    }

    Option::<Rules>::deserialize(deserializer).map(|value| match value {
        None => Vec::new(),
        Some(Rules::One(rules)) => rules
            .split('|')
            .map(str::trim)
            .filter(|rule| !rule.is_empty())
            .map(str::to_owned)
            .collect(),
        Some(Rules::Many(rules)) => rules,
    })
}

/// The fields a variable is created with or restored from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariableSpec {
    /// Display name.
    pub name: String,
    /// Description.
    pub description: String,
    /// Environment variable name.
    pub env_variable: String,
    /// Default value.
    pub default_value: String,
    /// Validation rules.
    pub rules: Vec<String>,
    /// Sort order.
    pub sort_order: i32,
    /// Whether users may view the value.
    pub user_viewable: bool,
    /// Whether users may edit the value.
    pub user_editable: bool,
}

impl Default for VariableSpec {
    fn default() -> Self {
        Self {
            name: String::new(),
            description: String::new(),
            env_variable: String::new(),
            default_value: String::new(),
            rules: Vec::new(),
            sort_order: 0,
            user_viewable: true,
            user_editable: true,
        }
    }
}

/// One validated variable of an egg.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EggVariable {
    id: EggVariableId,
    egg_id: EggId,
    name: String,
    description: String,
    env_variable: String,
    default_value: String,
    rules: Vec<String>,
    sort_order: i32,
    user_viewable: bool,
    user_editable: bool,
}

impl EggVariable {
    /// Create a variable after validating its name, environment name, and
    /// reserved-name rule.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the display name is blank or
    /// when the environment name is blank, has characters outside letters,
    /// digits, dashes, and underscores, or is reserved.
    pub fn new(id: EggVariableId, egg_id: EggId, spec: VariableSpec) -> Result<Self, DomainError> {
        let name = spec.name.trim().to_owned();
        if name.is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }

        let env_variable = spec.env_variable.trim().to_owned();
        validate_env_name(&env_variable)?;

        let rules = spec
            .rules
            .into_iter()
            .map(|rule| rule.trim().to_owned())
            .filter(|rule| !rule.is_empty())
            .collect();

        Ok(Self {
            id,
            egg_id,
            name,
            description: spec.description,
            env_variable,
            default_value: spec.default_value,
            rules,
            sort_order: spec.sort_order,
            user_viewable: spec.user_viewable,
            user_editable: spec.user_editable,
        })
    }

    /// The variable identifier.
    #[must_use]
    pub fn id(&self) -> EggVariableId {
        self.id
    }

    /// The egg that owns the variable.
    #[must_use]
    pub fn egg_id(&self) -> EggId {
        self.egg_id
    }

    /// The display name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The description.
    #[must_use]
    pub fn description(&self) -> &str {
        &self.description
    }

    /// The environment variable name.
    #[must_use]
    pub fn env_variable(&self) -> &str {
        &self.env_variable
    }

    /// The default value.
    #[must_use]
    pub fn default_value(&self) -> &str {
        &self.default_value
    }

    /// The validation rules.
    #[must_use]
    pub fn rules(&self) -> &[String] {
        &self.rules
    }

    /// The sort order.
    #[must_use]
    pub fn sort_order(&self) -> i32 {
        self.sort_order
    }

    /// Whether users may view the value.
    #[must_use]
    pub fn user_viewable(&self) -> bool {
        self.user_viewable
    }

    /// Whether users may edit the value.
    #[must_use]
    pub fn user_editable(&self) -> bool {
        self.user_editable
    }

    /// Whether a `required` rule marks the variable required.
    #[must_use]
    pub fn is_required(&self) -> bool {
        self.rules
            .iter()
            .any(|rule| rule.eq_ignore_ascii_case("required"))
    }

    /// Validate a server value against this variable's rules.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the value fails a rule.
    pub fn validate_value(&self, value: &str) -> Result<(), DomainError> {
        validate_value(&self.rules, value)
    }

    /// Capture the current fields as a spec, for merging updates.
    #[must_use]
    pub fn to_spec(&self) -> VariableSpec {
        VariableSpec {
            name: self.name.clone(),
            description: self.description.clone(),
            env_variable: self.env_variable.clone(),
            default_value: self.default_value.clone(),
            rules: self.rules.clone(),
            sort_order: self.sort_order,
            user_viewable: self.user_viewable,
            user_editable: self.user_editable,
        }
    }
}

/// Whether a name is reserved by the panel for server values.
///
/// Reserved names are matched case-insensitively.
#[must_use]
pub fn is_reserved_env_name(name: &str) -> bool {
    RESERVED_ENV_NAMES
        .iter()
        .any(|reserved| reserved.eq_ignore_ascii_case(name))
}

/// Validate an environment variable name.
///
/// Names are non-empty, use only ASCII letters, digits, dashes, and
/// underscores, and are not reserved by the panel.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the name is blank, has invalid
/// characters, or is reserved.
pub fn validate_env_name(name: &str) -> Result<(), DomainError> {
    if name.is_empty() {
        return Err(DomainError::validation("env_variable", "blank"));
    }
    if !name
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
    {
        return Err(DomainError::validation(
            "env_variable",
            "must be alphanumeric with dashes or underscores",
        ));
    }
    if is_reserved_env_name(name) {
        return Err(DomainError::validation(
            "env_variable",
            format!("`{name}` is a reserved name"),
        ));
    }
    Ok(())
}

/// Validate a value against a variable's rule list.
///
/// Blank values are accepted unless a `required` or `filled` rule is present,
/// so an optional variable can be stored empty. Unknown rules are ignored so an
/// egg declaring a rule this panel does not implement still works.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when a rule rejects the value.
pub fn validate_value(rules: &[String], value: &str) -> Result<(), DomainError> {
    let trimmed = value.trim();
    let required = rules
        .iter()
        .any(|rule| rule_name(rule).eq_ignore_ascii_case("required"));
    let filled = rules
        .iter()
        .any(|rule| rule_name(rule).eq_ignore_ascii_case("filled"));
    if trimmed.is_empty() {
        if required || filled {
            return Err(DomainError::validation("value", "required"));
        }
        return Ok(());
    }

    let numeric = rules.iter().any(|rule| {
        let name = rule_name(rule);
        name.eq_ignore_ascii_case("numeric") || name.eq_ignore_ascii_case("integer")
    });
    for rule in rules {
        check_rule(rule, trimmed, numeric)?;
    }
    Ok(())
}

/// Resolve a server's variable values from optional overrides, falling back to
/// each variable's default, and validate every value against its rules.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] naming the environment variable when a
/// value fails its rules or a required variable resolves blank.
pub fn resolve_values(
    variables: &[EggVariable],
    overrides: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, DomainError> {
    let mut values = BTreeMap::new();
    for variable in variables {
        let value = overrides
            .get(variable.env_variable())
            .cloned()
            .unwrap_or_else(|| variable.default_value().to_owned());
        variable.validate_value(&value).map_err(|error| {
            let reason = match error {
                DomainError::Validation { reason, .. } => reason,
                other => other.to_string(),
            };
            DomainError::validation(
                "egg_variables",
                format!("{}: {reason}", variable.env_variable()),
            )
        })?;
        values.insert(variable.env_variable().to_owned(), value);
    }
    Ok(values)
}

fn rule_name(rule: &str) -> &str {
    rule.split_once(':').map_or(rule, |(name, _)| name).trim()
}

fn rule_argument(rule: &str) -> Option<&str> {
    rule.split_once(':').map(|(_, argument)| argument.trim())
}

fn check_rule(rule: &str, value: &str, numeric: bool) -> Result<(), DomainError> {
    let name = rule_name(rule);
    let argument = rule_argument(rule);
    check_kind(name, value, argument)?;
    check_bounds(name, value, argument, numeric)
}

fn check_kind(name: &str, value: &str, argument: Option<&str>) -> Result<(), DomainError> {
    if name.eq_ignore_ascii_case("integer") {
        if value.parse::<i64>().is_err() {
            return Err(DomainError::validation("value", "must be an integer"));
        }
    } else if name.eq_ignore_ascii_case("numeric") {
        if value
            .parse::<f64>()
            .ok()
            .is_none_or(|number| !number.is_finite())
        {
            return Err(DomainError::validation("value", "must be a number"));
        }
    } else if name.eq_ignore_ascii_case("boolean") {
        let lowered = value.to_ascii_lowercase();
        if !matches!(lowered.as_str(), "true" | "false" | "1" | "0") {
            return Err(DomainError::validation("value", "must be a boolean"));
        }
    } else if name.eq_ignore_ascii_case("alpha") {
        if !value
            .chars()
            .all(|character| character.is_ascii_alphabetic())
        {
            return Err(DomainError::validation(
                "value",
                "must contain only letters",
            ));
        }
    } else if name.eq_ignore_ascii_case("alpha_num") {
        if !value
            .chars()
            .all(|character| character.is_ascii_alphanumeric())
        {
            return Err(DomainError::validation(
                "value",
                "must contain only letters and digits",
            ));
        }
    } else if name.eq_ignore_ascii_case("alpha_dash") {
        if !value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
        {
            return Err(DomainError::validation(
                "value",
                "must contain only letters, digits, dashes, or underscores",
            ));
        }
    } else if name.eq_ignore_ascii_case("email") {
        if !looks_like_email(value) {
            return Err(DomainError::validation("value", "must be an email address"));
        }
    } else if name.eq_ignore_ascii_case("url") {
        if !looks_like_url(value) {
            return Err(DomainError::validation("value", "must be a URL"));
        }
    } else if name.eq_ignore_ascii_case("regex") {
        let Some(pattern) = argument else {
            return Ok(());
        };
        let (body, flags) = split_pattern(pattern);
        let mut builder = regex::RegexBuilder::new(body);
        builder
            .case_insensitive(flags.contains('i'))
            .multi_line(flags.contains('m'))
            .dot_matches_new_line(flags.contains('s'));
        let Ok(regex) = builder.build() else {
            return Err(DomainError::validation("value", "invalid regex rule"));
        };
        if !regex.is_match(value) {
            return Err(DomainError::validation(
                "value",
                format!("must match {pattern}"),
            ));
        }
    }
    Ok(())
}

fn check_bounds(
    name: &str,
    value: &str,
    argument: Option<&str>,
    numeric: bool,
) -> Result<(), DomainError> {
    if name.eq_ignore_ascii_case("min") {
        if let Some(limit) = argument.and_then(|text| text.parse::<f64>().ok())
            && size(value, numeric) < limit
        {
            return Err(DomainError::validation(
                "value",
                format!("must be at least {limit}"),
            ));
        }
    } else if name.eq_ignore_ascii_case("max") {
        if let Some(limit) = argument.and_then(|text| text.parse::<f64>().ok())
            && size(value, numeric) > limit
        {
            return Err(DomainError::validation(
                "value",
                format!("must be at most {limit}"),
            ));
        }
    } else if name.eq_ignore_ascii_case("between") {
        if let Some((low, high)) = argument.and_then(parse_between) {
            let measured = size(value, numeric);
            if measured < low || measured > high {
                return Err(DomainError::validation(
                    "value",
                    format!("must be between {low} and {high}"),
                ));
            }
        }
    } else if name.eq_ignore_ascii_case("in")
        && let Some(argument) = argument
        && !argument.split(',').any(|choice| choice.trim() == value)
    {
        return Err(DomainError::validation(
            "value",
            format!("must be one of {argument}"),
        ));
    } else if name.eq_ignore_ascii_case("not_in")
        && let Some(argument) = argument
        && argument.split(',').any(|choice| choice.trim() == value)
    {
        return Err(DomainError::validation(
            "value",
            format!("must not be one of {argument}"),
        ));
    }
    Ok(())
}

fn size(value: &str, numeric: bool) -> f64 {
    if (numeric || value.parse::<f64>().is_ok())
        && let Ok(number) = value.parse::<f64>()
    {
        return number;
    }
    f64::from(u32::try_from(value.chars().count()).unwrap_or(u32::MAX))
}

fn parse_between(argument: &str) -> Option<(f64, f64)> {
    let (low, high) = argument.split_once(',')?;
    Some((low.trim().parse().ok()?, high.trim().parse().ok()?))
}

fn split_pattern(pattern: &str) -> (&str, &str) {
    let pattern = pattern.trim();
    let Some(first) = pattern.chars().next() else {
        return (pattern, "");
    };
    if first.is_ascii_alphanumeric() || first == '\\' {
        return (pattern, "");
    }
    let Some(rest) = pattern.strip_prefix(first) else {
        return (pattern, "");
    };
    rest.rfind(first).map_or((pattern, ""), |index| {
        (&rest[..index], &rest[index + first.len_utf8()..])
    })
}

fn looks_like_email(value: &str) -> bool {
    let mut parts = value.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !local.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !value.chars().any(char::is_whitespace)
}

fn looks_like_url(value: &str) -> bool {
    let rest = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"));
    rest.is_some_and(|rest| !rest.is_empty() && !value.chars().any(char::is_whitespace))
}
