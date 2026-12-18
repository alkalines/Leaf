//! Egg variables: validated environment variables with reserved names.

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
