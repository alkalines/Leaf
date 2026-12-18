//! Egg feature rules: validation and behavior applied to servers using an egg.
//!
//! An egg declares feature names in [`Egg::features`]. Each declared feature
//! resolves to a rule registered in a [`FeatureRegistry`]; the rule validates
//! the server's configuration and contributes its effects. Features the egg
//! does not declare contribute nothing.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use leaf_kernel::error::DomainError;

use crate::egg::Egg;

/// The process limit, in processes, a server receives when its egg declares
/// the `pid_limit` feature.
pub const DEFAULT_PID_LIMIT: u32 = 512;

/// The smallest disk limit, in megabytes, a server may have when its egg
/// declares the `steam_disk_space` feature.
pub const STEAM_MIN_DISK_SPACE_MB: u64 = 5120;

/// The feature name for container process limits.
pub const FEATURE_PID_LIMIT: &str = "pid_limit";
/// The feature name for Steam disk space checks.
pub const FEATURE_STEAM_DISK_SPACE: &str = "steam_disk_space";
/// The feature name for Java version detection.
pub const FEATURE_JAVA_VERSION: &str = "java_version";
/// The feature name for Minecraft EULA acceptance.
pub const FEATURE_EULA: &str = "eula";
/// The feature name for the Steam Game Server Login Token.
pub const FEATURE_GSL_TOKEN: &str = "gsl_token";

/// The environment variable that carries the detected Java version.
pub const JAVA_VERSION_ENV: &str = "JAVA_VERSION";
/// The environment variable that carries the Minecraft EULA acceptance.
pub const EULA_ENV: &str = "EULA";
/// The environment variable that carries the Steam Game Server Login Token.
pub const GSL_TOKEN_ENV: &str = "SERVER_GSL_TOKEN";

/// What the panel knows about the server a feature applies to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerFeatureInput {
    /// The Docker image the server runs.
    pub image: String,
    /// The server's variable values by environment name.
    pub variables: BTreeMap<String, String>,
    /// The server's disk limit in megabytes, when it is limited.
    pub disk_limit_mb: Option<u64>,
}

/// What the declared features add to the server's configuration.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FeatureEffects {
    /// The process limit in processes, when a feature sets one.
    pub process_limit: Option<u32>,
    /// Whether the node checks free disk space for Steam before installing.
    pub steam_disk_space_check: bool,
    /// The Java major version detected from the image.
    pub java_version: Option<u32>,
    /// Whether the server accepts the Minecraft EULA.
    pub eula_accepted: bool,
    /// The Steam Game Server Login Token the server uses.
    pub gsl_token: Option<String>,
    /// Environment variables the features set or override.
    pub environment: BTreeMap<String, String>,
}

/// One feature rule: validation and behavior for a feature name.
pub trait EggFeatureRule: Send + Sync {
    /// The feature name the rule handles.
    fn name(&self) -> &str;

    /// Validate the server's configuration and apply the rule's effects.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the server configuration does
    /// not satisfy the feature's rule.
    fn apply(
        &self,
        egg: &Egg,
        input: &ServerFeatureInput,
        effects: &mut FeatureEffects,
    ) -> Result<(), DomainError>;
}

/// The rules available to apply declared egg features.
#[derive(Default)]
pub struct FeatureRegistry {
    rules: BTreeMap<String, Arc<dyn EggFeatureRule>>,
}

impl fmt::Debug for FeatureRegistry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FeatureRegistry")
            .field("rules", &self.rules.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl FeatureRegistry {
    /// An empty registry; extensions register their rules on it.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A registry with the five built-in rules registered.
    #[must_use]
    pub fn with_builtins() -> Self {
        let mut registry = Self::new();
        for rule in builtin_rules() {
            registry.rules.insert(rule.name().to_owned(), rule);
        }
        registry
    }

    /// Register a rule, refusing a name that is already registered.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when a rule already handles the name.
    pub fn register(&mut self, rule: Arc<dyn EggFeatureRule>) -> Result<(), DomainError> {
        let name = rule.name().to_owned();
        if name.trim().is_empty() {
            return Err(DomainError::validation("features", "blank feature name"));
        }
        if self.rules.contains_key(&name) {
            return Err(DomainError::conflict(format!(
                "a rule for feature `{name}` is already registered"
            )));
        }
        self.rules.insert(name, rule);
        Ok(())
    }

    /// The feature names this registry can apply, in sorted order.
    #[must_use]
    pub fn feature_names(&self) -> Vec<&str> {
        self.rules.keys().map(String::as_str).collect()
    }

    /// Whether a feature name has a registered rule.
    #[must_use]
    pub fn supports(&self, feature: &str) -> bool {
        self.rules.contains_key(feature)
    }

    /// Validate and apply every feature the egg declares.
    ///
    /// Undeclared features contribute nothing, even when their rules are
    /// registered.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the egg declares a feature
    /// without a registered rule, or when a declared rule rejects the server
    /// configuration.
    pub fn apply(
        &self,
        egg: &Egg,
        input: &ServerFeatureInput,
    ) -> Result<FeatureEffects, DomainError> {
        let mut effects = FeatureEffects::default();
        for feature in egg.features() {
            let Some(rule) = self.rules.get(feature) else {
                return Err(DomainError::validation(
                    "features",
                    format!("unsupported feature `{feature}`"),
                ));
            };
            rule.apply(egg, input, &mut effects)?;
        }
        Ok(effects)
    }
}

/// A rule contributed by an extension that sets declared environment
/// variables on servers whose egg declares the feature.
#[derive(Debug, Clone)]
pub struct EnvironmentFeatureRule {
    name: String,
    environment: BTreeMap<String, String>,
}

impl EnvironmentFeatureRule {
    /// Build a rule for `name` that sets `environment` when applied.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank or an
    /// environment variable name is invalid.
    pub fn new(
        name: impl Into<String>,
        environment: BTreeMap<String, String>,
    ) -> Result<Self, DomainError> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err(DomainError::validation("features", "blank feature name"));
        }
        for key in environment.keys() {
            if crate::variable::validate_env_name(key).is_err() {
                return Err(DomainError::validation(
                    "features",
                    format!("`{key}` is not an environment variable name"),
                ));
            }
        }
        Ok(Self { name, environment })
    }
}

impl EggFeatureRule for EnvironmentFeatureRule {
    fn name(&self) -> &str {
        &self.name
    }

    fn apply(
        &self,
        _egg: &Egg,
        _input: &ServerFeatureInput,
        effects: &mut FeatureEffects,
    ) -> Result<(), DomainError> {
        for (key, value) in &self.environment {
            effects.environment.insert(key.clone(), value.clone());
        }
        Ok(())
    }
}

fn builtin_rules() -> Vec<Arc<dyn EggFeatureRule>> {
    vec![
        Arc::new(PidLimitRule),
        Arc::new(SteamDiskSpaceRule),
        Arc::new(JavaVersionRule),
        Arc::new(MinecraftEulaRule),
        Arc::new(GslTokenRule),
    ]
}

/// Applies the container process limit.
#[derive(Debug, Clone, Copy, Default)]
pub struct PidLimitRule;

impl EggFeatureRule for PidLimitRule {
    fn name(&self) -> &'static str {
        FEATURE_PID_LIMIT
    }

    fn apply(
        &self,
        _egg: &Egg,
        _input: &ServerFeatureInput,
        effects: &mut FeatureEffects,
    ) -> Result<(), DomainError> {
        effects.process_limit = Some(DEFAULT_PID_LIMIT);
        Ok(())
    }
}

/// Checks the disk limit before Steam updates and asks the node to verify
/// free disk space.
#[derive(Debug, Clone, Copy, Default)]
pub struct SteamDiskSpaceRule;

impl EggFeatureRule for SteamDiskSpaceRule {
    fn name(&self) -> &'static str {
        FEATURE_STEAM_DISK_SPACE
    }

    fn apply(
        &self,
        _egg: &Egg,
        input: &ServerFeatureInput,
        effects: &mut FeatureEffects,
    ) -> Result<(), DomainError> {
        if let Some(limit) = input.disk_limit_mb
            && limit < STEAM_MIN_DISK_SPACE_MB
        {
            return Err(DomainError::validation(
                "disk_limit",
                format!(
                    "the steam_disk_space feature requires at least {STEAM_MIN_DISK_SPACE_MB} MB"
                ),
            ));
        }
        effects.steam_disk_space_check = true;
        Ok(())
    }
}

/// Detects the Java major version from the server's Docker image tag and sets
/// `JAVA_VERSION`.
#[derive(Debug, Clone, Copy, Default)]
pub struct JavaVersionRule;

impl EggFeatureRule for JavaVersionRule {
    fn name(&self) -> &'static str {
        FEATURE_JAVA_VERSION
    }

    fn apply(
        &self,
        _egg: &Egg,
        input: &ServerFeatureInput,
        effects: &mut FeatureEffects,
    ) -> Result<(), DomainError> {
        let version = java_major_version(&input.image).ok_or_else(|| {
            DomainError::validation(
                "image",
                "the java_version feature requires an image tag that names the Java version",
            )
        })?;
        effects.java_version = Some(version);
        effects
            .environment
            .insert(JAVA_VERSION_ENV.to_owned(), version.to_string());
        Ok(())
    }
}

/// Accepts the Minecraft EULA and sets `EULA=true`.
#[derive(Debug, Clone, Copy, Default)]
pub struct MinecraftEulaRule;

impl EggFeatureRule for MinecraftEulaRule {
    fn name(&self) -> &'static str {
        FEATURE_EULA
    }

    fn apply(
        &self,
        _egg: &Egg,
        input: &ServerFeatureInput,
        effects: &mut FeatureEffects,
    ) -> Result<(), DomainError> {
        if let Some(value) = input.variables.get(EULA_ENV)
            && !is_truthy(value)
        {
            return Err(DomainError::validation(
                EULA_ENV,
                "the eula feature requires accepting the Minecraft EULA",
            ));
        }
        effects.eula_accepted = true;
        effects
            .environment
            .insert(EULA_ENV.to_owned(), "true".to_owned());
        Ok(())
    }
}

/// Requires a valid Steam Game Server Login Token and sets
/// `SERVER_GSL_TOKEN`.
#[derive(Debug, Clone, Copy, Default)]
pub struct GslTokenRule;

impl EggFeatureRule for GslTokenRule {
    fn name(&self) -> &'static str {
        FEATURE_GSL_TOKEN
    }

    fn apply(
        &self,
        _egg: &Egg,
        input: &ServerFeatureInput,
        effects: &mut FeatureEffects,
    ) -> Result<(), DomainError> {
        let token = input
            .variables
            .get(GSL_TOKEN_ENV)
            .map(String::as_str)
            .map(str::trim)
            .filter(|token| !token.is_empty())
            .ok_or_else(|| {
                DomainError::validation(
                    GSL_TOKEN_ENV,
                    "the gsl_token feature requires a server GSL token",
                )
            })?;
        if token.chars().any(char::is_whitespace) {
            return Err(DomainError::validation(
                GSL_TOKEN_ENV,
                "the GSL token must not contain whitespace",
            ));
        }
        if token.len() < 16 {
            return Err(DomainError::validation(
                GSL_TOKEN_ENV,
                "the GSL token is too short",
            ));
        }
        effects.gsl_token = Some(token.to_owned());
        effects
            .environment
            .insert(GSL_TOKEN_ENV.to_owned(), token.to_owned());
        Ok(())
    }
}

/// Extract the Java major version from a Docker image reference.
///
/// Recognises tags such as `java_21`, `java-17`, `java21`, `21`, `21-jre`,
/// `jdk-17`, and the legacy `1.8` form.
#[must_use]
pub fn java_major_version(image: &str) -> Option<u32> {
    let last = image.rsplit('/').next().unwrap_or(image);
    let tag = last.split_once(':').map_or("", |(_, tag)| tag);
    if tag.is_empty() {
        return None;
    }
    let lower = tag.to_ascii_lowercase();

    if let Some(index) = lower.find("java") {
        let rest = lower[index + "java".len()..].trim_start_matches(['_', '-']);
        if let Some(version) = leading_version(rest) {
            return Some(version);
        }
    }
    if let Some(index) = lower
        .find("jdk")
        .or_else(|| lower.find("jre"))
        .or_else(|| lower.find("openjdk"))
    {
        let rest = lower[index..].trim_start_matches("openjdk");
        let rest = rest.trim_start_matches("jdk");
        let rest = rest.trim_start_matches("jre");
        let rest = rest.trim_start_matches(['_', '-']);
        if let Some(version) = leading_version(rest) {
            return Some(version);
        }
    }
    leading_version(&lower)
}

fn leading_version(text: &str) -> Option<u32> {
    let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    let version: u32 = digits.parse().ok()?;
    if version == 1 && text[digits.len()..].starts_with(".8") {
        return Some(8);
    }
    Some(version)
}

fn is_truthy(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "true" | "1" | "yes" | "on"
    )
}
