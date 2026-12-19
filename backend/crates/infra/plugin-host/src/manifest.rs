//! Extension manifest types and validation.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

use crate::error::ExtensionError;
pub use domain_extensions::ExtensionCategory;
use domain_extensions::{ExtensionPointKind, ExtensionPoints};
use semver::{Version, VersionReq};
use serde::{Deserialize, Deserializer, Serialize};

/// Identifiers that extensions may not claim.
const RESERVED_IDS: &[&str] = &[
    "admin",
    "api",
    "core",
    "extensions",
    "leaf",
    "panel",
    "system",
    "wings",
];

/// A lowercase slug identifying one extension; it matches the extension
/// directory name and is never a reserved panel name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct ExtensionId(String);

impl ExtensionId {
    /// Validate a raw identifier as a lowercase slug that is not reserved.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError::Validation`] when the identifier is empty,
    /// longer than 64 characters, not a lowercase slug, or reserved.
    pub fn parse(raw: impl Into<String>) -> Result<Self, ExtensionError> {
        let raw = raw.into();
        if raw.is_empty() || raw.len() > 64 {
            return Err(ExtensionError::Validation(
                "identifier must be between 1 and 64 characters".into(),
            ));
        }
        let valid = raw.split('-').all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit())
        }) && raw.chars().any(|ch| ch.is_ascii_alphabetic());
        if !valid {
            return Err(ExtensionError::Validation(format!(
                "identifier `{raw}` must be a lowercase slug"
            )));
        }
        if RESERVED_IDS.contains(&raw.as_str()) {
            return Err(ExtensionError::Validation(format!(
                "identifier `{raw}` is reserved"
            )));
        }
        Ok(Self(raw))
    }

    /// The identifier as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ExtensionId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl FromStr for ExtensionId {
    type Err = ExtensionError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        Self::parse(raw)
    }
}

impl<'de> Deserialize<'de> for ExtensionId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Self::parse(raw).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "manifest capability flags are independent boolean grants"
)]
pub struct Capabilities {
    /// Hosts the extension may reach through the host HTTP bridge.
    #[serde(default)]
    pub http: Vec<String>,
    /// Whether the extension gets a writable storage directory.
    #[serde(default)]
    pub storage: bool,
    /// Whether the extension may contribute administrative screens.
    #[serde(default)]
    pub admin_screens: bool,
    /// Whether the extension may contribute role and subuser permissions.
    #[serde(default)]
    pub permissions: bool,
    /// Whether the extension may contribute webhook types.
    #[serde(default)]
    pub webhook_types: bool,
    /// Whether the extension may contribute schedule task types.
    #[serde(default)]
    pub task_types: bool,
    /// Whether the extension may contribute language packs.
    #[serde(default)]
    pub language_packs: bool,
    /// Whether the extension may contribute render-hook content.
    #[serde(default)]
    pub render_hooks: bool,
    /// Whether the extension may contribute background tasks.
    #[serde(default)]
    pub background_tasks: bool,
    /// Whether the extension may contribute captcha providers.
    #[serde(default)]
    pub captcha_providers: bool,
    /// Whether the extension may contribute OAuth providers.
    #[serde(default)]
    pub oauth_providers: bool,
    /// Whether the extension may contribute avatar providers.
    #[serde(default)]
    pub avatar_providers: bool,
    /// Whether the extension may contribute backup storage adapters.
    #[serde(default)]
    pub backup_adapters: bool,
    /// Whether the extension may contribute egg feature rules.
    #[serde(default)]
    pub egg_features: bool,
}

impl Capabilities {
    /// Whether the manifest allows a request to `host`.
    #[must_use]
    pub fn allows_http(&self, host: &str) -> bool {
        self.http
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(host.trim()))
    }

    /// Whether the manifest grants the capability for `kind`.
    #[must_use]
    pub const fn allows(&self, kind: ExtensionPointKind) -> bool {
        match kind {
            ExtensionPointKind::AdminScreens => self.admin_screens,
            ExtensionPointKind::Permissions => self.permissions,
            ExtensionPointKind::WebhookTypes => self.webhook_types,
            ExtensionPointKind::TaskTypes => self.task_types,
            ExtensionPointKind::LanguagePacks => self.language_packs,
            ExtensionPointKind::RenderHooks => self.render_hooks,
            ExtensionPointKind::BackgroundTasks => self.background_tasks,
            ExtensionPointKind::CaptchaProviders => self.captcha_providers,
            ExtensionPointKind::OAuthProviders => self.oauth_providers,
            ExtensionPointKind::AvatarProviders => self.avatar_providers,
            ExtensionPointKind::BackupAdapters => self.backup_adapters,
            ExtensionPointKind::EggFeatures => self.egg_features,
        }
    }
}

/// One administrator-editable setting declared by an extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingField {
    /// Machine key used in saved settings and environment variables.
    pub key: String,
    /// Human label shown in the settings form.
    pub label: String,
    /// Value used until an administrator saves a replacement.
    #[serde(default)]
    pub default: Option<String>,
}

/// A parsed and validated extension manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Unique lowercase identifier matching the extension directory.
    pub id: ExtensionId,
    /// Display name.
    pub name: String,
    /// Author name.
    pub author: String,
    /// Extension version.
    pub version: Version,
    /// Short description.
    pub description: String,
    /// Extension or language pack.
    pub category: ExtensionCategory,
    /// Panel versions this extension supports.
    pub panel_version: VersionReq,
    /// Extension API versions this extension supports.
    pub api_version: VersionReq,
    /// Panel areas the extension declares it contributes to.
    #[serde(default)]
    pub panels: Vec<String>,
    /// Optional URL advertising newer versions.
    #[serde(default)]
    pub update_source: Option<String>,
    /// Ordering hint; lower values load first.
    #[serde(default)]
    pub load_order: i64,
    /// Capabilities granted to the sandbox.
    #[serde(default)]
    pub capabilities: Capabilities,
    /// Settings the extension exposes to administrators.
    #[serde(default)]
    pub settings: Vec<SettingField>,
    /// Extension points declared by the extension.
    #[serde(default)]
    pub extension_points: ExtensionPoints,
    /// WebAssembly module path inside the extension directory.
    #[serde(default = "default_entrypoint")]
    pub entrypoint: String,
}

fn default_entrypoint() -> String {
    "extension.wasm".into()
}

impl Manifest {
    /// Parse and validate a manifest JSON document.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError::Validation`] when the document is not valid
    /// JSON, has unknown fields, or breaks a manifest invariant.
    pub fn from_json(bytes: &[u8]) -> Result<Self, ExtensionError> {
        let manifest: Self = serde_json::from_slice(bytes)
            .map_err(|error| ExtensionError::Validation(format!("manifest: {error}")))?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// Check manifest invariants that serde cannot express.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError::Validation`] naming the first invalid field.
    pub fn validate(&self) -> Result<(), ExtensionError> {
        if self.name.trim().is_empty() {
            return Err(ExtensionError::Validation("name must not be empty".into()));
        }
        if self.author.trim().is_empty() {
            return Err(ExtensionError::Validation(
                "author must not be empty".into(),
            ));
        }
        validate_relative_path(&self.entrypoint).map_err(|reason| {
            ExtensionError::Validation(format!("entrypoint `{}`: {reason}", self.entrypoint))
        })?;
        for panel in &self.panels {
            if panel.trim().is_empty() {
                return Err(ExtensionError::Validation(
                    "declared panel names must not be empty".into(),
                ));
            }
        }
        if let Some(source) = &self.update_source {
            validate_update_source(source)?;
        }
        for host in &self.capabilities.http {
            validate_http_host(host)?;
        }
        self.extension_points
            .validate()
            .map_err(|error| ExtensionError::Validation(error.to_string()))?;
        for kind in self.extension_points.declared_kinds() {
            if !self.capabilities.allows(kind) {
                return Err(ExtensionError::Validation(format!(
                    "extension points `{}` require the matching capability",
                    kind.as_str()
                )));
            }
        }
        let mut keys = BTreeSet::new();
        let mut env_keys = BTreeSet::new();
        for field in &self.settings {
            validate_setting_key(&field.key)?;
            if field.label.trim().is_empty() {
                return Err(ExtensionError::Validation(format!(
                    "setting `{}` must have a label",
                    field.key
                )));
            }
            if !keys.insert(field.key.as_str()) {
                return Err(ExtensionError::Validation(format!(
                    "duplicate setting key `{}`",
                    field.key
                )));
            }
            if !env_keys.insert(setting_env_key(&field.key)) {
                return Err(ExtensionError::Validation(format!(
                    "setting key `{}` collides with another key in environment form",
                    field.key
                )));
            }
        }
        Ok(())
    }

    /// Explain why this manifest cannot run on the given panel and API
    /// versions, or `None` when it is compatible.
    #[must_use]
    pub fn incompatibility(
        &self,
        panel_version: &Version,
        api_version: &Version,
    ) -> Option<String> {
        if !self.api_version.matches(api_version) {
            return Some(format!(
                "extension API requirement `{}` does not match supported API {api_version}",
                self.api_version
            ));
        }
        if !self.panel_version.matches(panel_version) {
            return Some(format!(
                "panel version requirement `{}` does not match panel {panel_version}",
                self.panel_version
            ));
        }
        None
    }

    /// Effective settings when nothing has been saved: declared defaults.
    #[must_use]
    pub fn settings_defaults(&self) -> BTreeMap<String, String> {
        self.settings
            .iter()
            .filter_map(|field| {
                field
                    .default
                    .as_ref()
                    .map(|default| (field.key.clone(), default.clone()))
            })
            .collect()
    }

    /// Whether the manifest declares a setting with `key`.
    #[must_use]
    pub fn declares_setting(&self, key: &str) -> bool {
        self.settings.iter().any(|field| field.key == key)
    }
}

/// Validate an extension update source URL as an absolute HTTP(S) URL.
///
/// # Errors
///
/// Returns [`ExtensionError::Validation`] when the URL is not absolute HTTP or
/// HTTPS.
pub fn validate_update_source(source: &str) -> Result<(), ExtensionError> {
    validate_http_url(source)
}

/// Validate an absolute HTTP or HTTPS URL.
///
/// # Errors
///
/// Returns [`ExtensionError::Validation`] when the URL is not absolute HTTP or
/// HTTPS.
pub fn validate_http_url(source: &str) -> Result<(), ExtensionError> {
    let url = url::Url::parse(source)
        .map_err(|error| ExtensionError::Validation(format!("URL `{source}`: {error}")))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(ExtensionError::Validation(format!(
            "URL `{source}` must be absolute HTTP or HTTPS"
        )));
    }
    Ok(())
}

/// The environment variable name carrying one setting into the sandbox.
#[must_use]
pub fn setting_env_key(key: &str) -> String {
    let mut name = String::from("LEAF_SETTING_");
    for ch in key.chars() {
        if ch.is_ascii_alphanumeric() {
            name.push(ch.to_ascii_uppercase());
        } else {
            name.push('_');
        }
    }
    name
}

fn validate_setting_key(key: &str) -> Result<(), ExtensionError> {
    let valid = !key.is_empty()
        && key.len() <= 64
        && key
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '-')
        && key
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit());
    if valid {
        Ok(())
    } else {
        Err(ExtensionError::Validation(format!(
            "setting key `{key}` must be a lowercase identifier"
        )))
    }
}

/// Validate an HTTP allowlist entry: a bare host name without scheme, path,
/// or whitespace.
///
/// # Errors
///
/// Returns [`ExtensionError::Validation`] when the host is empty or carries
/// characters outside a host name.
pub fn validate_http_host(host: &str) -> Result<(), ExtensionError> {
    let valid = !host.is_empty()
        && host.len() <= 253
        && host
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '.' || ch == '-' || ch == ':');
    if valid {
        Ok(())
    } else {
        Err(ExtensionError::Validation(format!(
            "HTTP capability host `{host}` must be a bare host name"
        )))
    }
}

/// Validate a relative file path that must stay inside its root directory.
///
/// # Errors
///
/// Returns a reason string when the path is empty, absolute, uses backslashes,
/// or contains a parent or current-directory component.
pub fn validate_relative_path(path: &str) -> Result<(), String> {
    if path.is_empty() {
        return Err("path must not be empty".into());
    }
    if path.contains('\0') {
        return Err("path must not contain NUL".into());
    }
    if path.contains('\\') {
        return Err("path must use forward slashes".into());
    }
    if path.starts_with('/') || path.contains(':') {
        return Err("path must be relative".into());
    }
    for component in path.split('/') {
        if component.is_empty() || component == "." || component == ".." {
            return Err("path must not contain empty or parent components".into());
        }
    }
    Ok(())
}
