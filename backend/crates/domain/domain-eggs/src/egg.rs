//! The egg entity: a reusable game server template with inheritable
//! configuration and script fields.

use std::collections::{BTreeMap, BTreeSet};

use leaf_kernel::error::DomainError;
use leaf_kernel::id::EggId;
use semver::Version;
use serde::{Deserialize, Serialize};

/// The version an egg starts at when none is supplied.
pub const DEFAULT_EGG_VERSION: &str = "1.0.0";

/// The installation script an egg runs before the server starts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallScript {
    /// The container image the installer runs in.
    pub container: String,
    /// The entrypoint command inside the installer container.
    pub entrypoint: String,
    /// Whether the installer runs privileged.
    #[serde(default)]
    pub privileged: bool,
    /// The script body.
    pub script: String,
}

/// How one configuration file is parsed and rewritten.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigFile {
    /// The path relative to the server directory.
    pub path: String,
    /// The parser that reads the file, such as `properties` or `yaml`.
    pub parser: String,
    /// Find keys mapped to their replacements.
    #[serde(default)]
    pub find: BTreeMap<String, ConfigReplacement>,
}

/// A replacement for one configuration key.
///
/// A plain value replaces the key unconditionally; a conditional map replaces
/// it only when the variable matches one of the map's keys.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ConfigReplacement {
    /// The unconditional replacement text.
    Value(String),
    /// Replacements selected by the variable value.
    Conditional(BTreeMap<String, String>),
}

/// Startup detection lines and ANSI handling.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartupDetection {
    /// Lines that mark the server as started.
    #[serde(default, deserialize_with = "deserialize_done_lines")]
    pub done: Vec<String>,
    /// Whether ANSI escape sequences are stripped before matching.
    #[serde(default)]
    pub strip_ansi: bool,
}

/// Where the server writes its log files.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogConfiguration {
    /// The log file path relative to the server directory.
    #[serde(default)]
    pub location: Option<String>,
    /// The directory holding rotated logs.
    #[serde(default)]
    pub directory: Option<String>,
}

/// Deserialize startup detection lines from either one string or a list.
///
/// # Errors
///
/// Returns a serde error when the value is neither a string nor a list of
/// strings.
pub fn deserialize_done_lines<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Lines {
        One(String),
        Many(Vec<String>),
    }

    Option::<Lines>::deserialize(deserializer).map(|value| match value {
        None => Vec::new(),
        Some(Lines::One(line)) => vec![line],
        Some(Lines::Many(lines)) => lines,
    })
}

/// The fields an egg is created with or restored from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EggSpec {
    /// Semantic version of the egg definition.
    pub version: String,
    /// Operator-facing name.
    pub name: String,
    /// Unique slug; derived from the name when blank.
    pub identifier: String,
    /// Author name.
    pub author: String,
    /// Description.
    pub description: String,
    /// Icon URL or identifier.
    pub icon: Option<String>,
    /// Docker images the egg may run, at least one.
    pub docker_images: Vec<String>,
    /// Startup commands, at least one and distinct.
    pub startup_commands: Vec<String>,
    /// Install script, inherited from the parent when unset.
    pub install_script: Option<InstallScript>,
    /// Configuration files, inherited from the parent when unset.
    pub config_files: Option<Vec<ConfigFile>>,
    /// Startup detection, inherited from the parent when unset.
    pub startup_detection: Option<StartupDetection>,
    /// Stop command or `^`-prefixed signal, inherited when unset.
    pub stop_command: Option<String>,
    /// Log configuration, inherited from the parent when unset.
    pub log_configuration: Option<LogConfiguration>,
    /// Supported feature names.
    pub features: Vec<String>,
    /// Files hidden from the file manager.
    pub file_denylist: Vec<String>,
    /// Whether outbound traffic uses the server's primary allocation.
    pub force_outgoing_ip: bool,
    /// URL the panel checks for updates.
    pub update_url: Option<String>,
    /// Free-form tags.
    pub tags: Vec<String>,
    /// Parent egg whose unset configuration and script fields are inherited.
    pub parent_id: Option<EggId>,
}

/// A reusable game server template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Egg {
    id: EggId,
    #[serde(default = "default_egg_version")]
    version: String,
    name: String,
    identifier: String,
    author: String,
    description: String,
    icon: Option<String>,
    docker_images: Vec<String>,
    startup_commands: Vec<String>,
    install_script: Option<InstallScript>,
    config_files: Option<Vec<ConfigFile>>,
    startup_detection: Option<StartupDetection>,
    stop_command: Option<String>,
    log_configuration: Option<LogConfiguration>,
    features: Vec<String>,
    file_denylist: Vec<String>,
    force_outgoing_ip: bool,
    update_url: Option<String>,
    tags: Vec<String>,
    parent_id: Option<EggId>,
    #[serde(default)]
    update_available: Option<String>,
}

fn default_egg_version() -> String {
    DEFAULT_EGG_VERSION.to_owned()
}

impl Egg {
    /// Create an egg from a validated spec.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name or identifier is
    /// blank or malformed, when there is no Docker image, or when the startup
    /// commands are missing, blank, or duplicated.
    pub fn new(id: EggId, spec: EggSpec) -> Result<Self, DomainError> {
        let name = spec.name.trim().to_owned();
        if name.is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }

        let identifier = if spec.identifier.trim().is_empty() {
            derive_identifier(&name)
        } else {
            spec.identifier.trim().to_owned()
        };
        if identifier.is_empty() {
            return Err(DomainError::validation("identifier", "blank"));
        }
        if !identifier.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.')
        }) {
            return Err(DomainError::validation(
                "identifier",
                "must be alphanumeric with dashes, underscores, or dots",
            ));
        }

        let version = if spec.version.trim().is_empty() {
            DEFAULT_EGG_VERSION.to_owned()
        } else {
            spec.version.trim().to_owned()
        };
        Version::parse(&version).map_err(|_| {
            DomainError::validation("version", "must be a semantic version such as 1.0.0")
        })?;

        if spec.docker_images.is_empty() {
            return Err(DomainError::validation(
                "docker_images",
                "at least one image is required",
            ));
        }
        if spec
            .docker_images
            .iter()
            .any(|image| image.trim().is_empty())
        {
            return Err(DomainError::validation("docker_images", "blank"));
        }

        if spec.startup_commands.is_empty() {
            return Err(DomainError::validation(
                "startup_commands",
                "at least one startup command is required",
            ));
        }
        if spec
            .startup_commands
            .iter()
            .any(|command| command.trim().is_empty())
        {
            return Err(DomainError::validation("startup_commands", "blank"));
        }
        let distinct: BTreeSet<&str> = spec.startup_commands.iter().map(String::as_str).collect();
        if distinct.len() != spec.startup_commands.len() {
            return Err(DomainError::validation(
                "startup_commands",
                "duplicate startup command",
            ));
        }

        if let Some(stop_command) = &spec.stop_command
            && stop_command.trim().is_empty()
        {
            return Err(DomainError::validation("stop_command", "blank"));
        }

        Ok(Self {
            id,
            version,
            name,
            identifier,
            author: spec.author,
            description: spec.description,
            icon: spec.icon,
            docker_images: spec.docker_images,
            startup_commands: spec.startup_commands,
            install_script: spec.install_script,
            config_files: spec.config_files,
            startup_detection: spec.startup_detection,
            stop_command: spec.stop_command,
            log_configuration: spec.log_configuration,
            features: spec.features,
            file_denylist: spec.file_denylist,
            force_outgoing_ip: spec.force_outgoing_ip,
            update_url: spec.update_url,
            tags: spec.tags,
            parent_id: spec.parent_id,
            update_available: None,
        })
    }

    /// The egg identifier.
    #[must_use]
    pub fn id(&self) -> EggId {
        self.id
    }

    /// The egg definition version.
    #[must_use]
    pub fn version(&self) -> &str {
        &self.version
    }

    /// The operator-facing name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The unique identifier.
    #[must_use]
    pub fn identifier(&self) -> &str {
        &self.identifier
    }

    /// The author.
    #[must_use]
    pub fn author(&self) -> &str {
        &self.author
    }

    /// The description.
    #[must_use]
    pub fn description(&self) -> &str {
        &self.description
    }

    /// The icon URL or identifier.
    #[must_use]
    pub fn icon(&self) -> Option<&str> {
        self.icon.as_deref()
    }

    /// The Docker images the egg may run.
    #[must_use]
    pub fn docker_images(&self) -> &[String] {
        &self.docker_images
    }

    /// The startup commands.
    #[must_use]
    pub fn startup_commands(&self) -> &[String] {
        &self.startup_commands
    }

    /// The install script override, when set.
    #[must_use]
    pub fn install_script(&self) -> Option<&InstallScript> {
        self.install_script.as_ref()
    }

    /// The configuration files override, when set.
    #[must_use]
    pub fn config_files(&self) -> Option<&Vec<ConfigFile>> {
        self.config_files.as_ref()
    }

    /// The startup detection override, when set.
    #[must_use]
    pub fn startup_detection(&self) -> Option<&StartupDetection> {
        self.startup_detection.as_ref()
    }

    /// The stop command override, when set.
    #[must_use]
    pub fn stop_command(&self) -> Option<&str> {
        self.stop_command.as_deref()
    }

    /// The log configuration override, when set.
    #[must_use]
    pub fn log_configuration(&self) -> Option<&LogConfiguration> {
        self.log_configuration.as_ref()
    }

    /// The supported features.
    #[must_use]
    pub fn features(&self) -> &[String] {
        &self.features
    }

    /// The file denylist.
    #[must_use]
    pub fn file_denylist(&self) -> &[String] {
        &self.file_denylist
    }

    /// Whether outbound traffic uses the primary allocation.
    #[must_use]
    pub fn force_outgoing_ip(&self) -> bool {
        self.force_outgoing_ip
    }

    /// The update URL.
    #[must_use]
    pub fn update_url(&self) -> Option<&str> {
        self.update_url.as_deref()
    }

    /// The cached version advertised by the update URL when it is newer.
    #[must_use]
    pub fn update_available(&self) -> Option<&str> {
        self.update_available.as_deref()
    }

    /// Whether an advertised version is newer than this egg's version.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the advertised version is not
    /// a semantic version.
    pub fn newer_version(&self, advertised: &str) -> Result<Option<String>, DomainError> {
        let advertised = advertised.trim();
        if advertised.is_empty() {
            return Ok(None);
        }
        let candidate = Version::parse(advertised).map_err(|_| {
            DomainError::validation(
                "version",
                format!("advertised version `{advertised}` is not a semantic version"),
            )
        })?;
        let current = Version::parse(&self.version).map_err(|_| {
            DomainError::validation("version", "the egg version is not a semantic version")
        })?;
        Ok((candidate > current).then(|| candidate.to_string()))
    }

    /// Replace the cached available update version.
    pub fn record_update_available(&mut self, version: Option<String>) {
        self.update_available = version;
    }

    /// The free-form tags.
    #[must_use]
    pub fn tags(&self) -> &[String] {
        &self.tags
    }

    /// The parent egg, when set.
    #[must_use]
    pub fn parent_id(&self) -> Option<EggId> {
        self.parent_id
    }

    /// Copy unset configuration and script fields from a parent egg.
    ///
    /// Fields this egg sets explicitly keep their own value.
    pub fn apply_parent(&mut self, parent: &Self) {
        if self.install_script.is_none() {
            self.install_script.clone_from(&parent.install_script);
        }
        if self.config_files.is_none() {
            self.config_files.clone_from(&parent.config_files);
        }
        if self.startup_detection.is_none() {
            self.startup_detection.clone_from(&parent.startup_detection);
        }
        if self.stop_command.is_none() {
            self.stop_command.clone_from(&parent.stop_command);
        }
        if self.log_configuration.is_none() {
            self.log_configuration.clone_from(&parent.log_configuration);
        }
    }

    /// Refuse deleting an egg that servers use or that has child eggs.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when a server uses the egg or another
    /// egg inherits from it.
    pub fn ensure_deletable(&self, servers_using: u64, children: u64) -> Result<(), DomainError> {
        if servers_using > 0 {
            return Err(DomainError::conflict("the egg is in use by servers"));
        }
        if children > 0 {
            return Err(DomainError::conflict("the egg has child eggs"));
        }
        Ok(())
    }

    /// Capture the current fields as a spec, for merging updates.
    #[must_use]
    pub fn to_spec(&self) -> EggSpec {
        EggSpec {
            version: self.version.clone(),
            name: self.name.clone(),
            identifier: self.identifier.clone(),
            author: self.author.clone(),
            description: self.description.clone(),
            icon: self.icon.clone(),
            docker_images: self.docker_images.clone(),
            startup_commands: self.startup_commands.clone(),
            install_script: self.install_script.clone(),
            config_files: self.config_files.clone(),
            startup_detection: self.startup_detection.clone(),
            stop_command: self.stop_command.clone(),
            log_configuration: self.log_configuration.clone(),
            features: self.features.clone(),
            file_denylist: self.file_denylist.clone(),
            force_outgoing_ip: self.force_outgoing_ip,
            update_url: self.update_url.clone(),
            tags: self.tags.clone(),
            parent_id: self.parent_id,
        }
    }
}

/// Derive a slug identifier from an egg name.
pub(crate) fn derive_identifier(name: &str) -> String {
    let mut identifier = String::new();
    for character in name.trim().chars() {
        if character.is_ascii_alphanumeric() {
            identifier.push(character.to_ascii_lowercase());
        } else if !identifier.ends_with('-') && !identifier.is_empty() {
            identifier.push('-');
        }
    }
    identifier.trim_end_matches('-').to_owned()
}
