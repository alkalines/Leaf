//! Versioned portable egg documents for export and import.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;
use domain_eggs::{
    ConfigFile, DEFAULT_EGG_VERSION, Egg, EggSpec, EggVariable, InstallScript, LogConfiguration,
    StartupDetection, VariableSpec, deserialize_rules, is_reserved_env_name,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{EggId, EggVariableId};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::{EggService, NewEgg, NewEggVariable};

/// The document format version this crate exports and imports.
pub const EGG_DOCUMENT_VERSION: u32 = 1;

/// The prefix given to a reserved environment name when an imported document
/// is rewritten.
pub const RESERVED_ENV_PREFIX: &str = "EGG_";

/// The wire format of a portable egg document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EggDocumentFormat {
    /// Compact JSON.
    Json,
    /// YAML.
    Yaml,
}

impl EggDocumentFormat {
    /// Parse a format name from a query parameter or header.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unsupported format name.
    pub fn parse(raw: &str) -> Result<Self, DomainError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "json" => Ok(Self::Json),
            "yaml" | "yml" => Ok(Self::Yaml),
            other => Err(DomainError::validation(
                "format",
                format!("unsupported egg document format `{other}`"),
            )),
        }
    }
}

/// Serialize a document value in the requested format.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when serialization fails.
pub fn encode_document<T: Serialize>(
    document: &T,
    format: EggDocumentFormat,
) -> Result<Vec<u8>, DomainError> {
    match format {
        EggDocumentFormat::Json => serde_json::to_vec(document)
            .map_err(|error| DomainError::validation("document", error.to_string())),
        EggDocumentFormat::Yaml => serde_yaml::to_string(document)
            .map(String::into_bytes)
            .map_err(|error| DomainError::validation("document", error.to_string())),
    }
}

/// Parse a JSON or YAML document, using the content type when given.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the document is malformed.
pub fn decode_document<T: DeserializeOwned>(
    body: &[u8],
    content_type: Option<&str>,
) -> Result<T, DomainError> {
    let content_type = content_type.unwrap_or_default().to_ascii_lowercase();
    if content_type.contains("yaml") {
        return serde_yaml::from_slice(body)
            .map_err(|error| DomainError::validation("document", error.to_string()));
    }
    if content_type.contains("json") {
        return serde_json::from_slice(body)
            .map_err(|error| DomainError::validation("document", error.to_string()));
    }
    match serde_json::from_slice(body) {
        Ok(document) => Ok(document),
        Err(_) => serde_yaml::from_slice(body)
            .map_err(|error| DomainError::validation("document", error.to_string())),
    }
}

/// A portable egg definition and its variables.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EggDocument {
    /// The document format version.
    pub version: u32,
    /// Semantic version of the egg definition.
    #[serde(default = "default_egg_version")]
    pub egg_version: String,
    /// Operator-facing name.
    pub name: String,
    /// Unique slug; derived from the name when blank.
    #[serde(default)]
    pub identifier: String,
    /// Author name.
    #[serde(default)]
    pub author: String,
    /// Description.
    #[serde(default)]
    pub description: String,
    /// Icon URL or identifier.
    #[serde(default)]
    pub icon: Option<String>,
    /// Docker images the egg may run, at least one.
    pub docker_images: Vec<String>,
    /// Startup commands, at least one and distinct.
    pub startup_commands: Vec<String>,
    /// Install script, when set.
    #[serde(default)]
    pub install_script: Option<InstallScript>,
    /// Configuration files, when set.
    #[serde(default)]
    pub config_files: Option<Vec<ConfigFile>>,
    /// Startup detection, when set.
    #[serde(default)]
    pub startup_detection: Option<StartupDetection>,
    /// Stop command or `^`-prefixed signal, when set.
    #[serde(default)]
    pub stop_command: Option<String>,
    /// Log configuration, when set.
    #[serde(default)]
    pub log_configuration: Option<LogConfiguration>,
    /// Supported feature names.
    #[serde(default)]
    pub features: Vec<String>,
    /// Files hidden from the file manager.
    #[serde(default)]
    pub file_denylist: Vec<String>,
    /// Whether outbound traffic uses the server's primary allocation.
    #[serde(default)]
    pub force_outgoing_ip: bool,
    /// URL the panel checks for updates.
    #[serde(default)]
    pub update_url: Option<String>,
    /// Free-form tags.
    #[serde(default)]
    pub tags: Vec<String>,
    /// The egg's variables.
    #[serde(default)]
    pub variables: Vec<EggVariableDocument>,
}

/// One variable in a portable egg document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EggVariableDocument {
    /// Display name.
    pub name: String,
    /// Description.
    #[serde(default)]
    pub description: String,
    /// Environment variable name.
    pub env_variable: String,
    /// Default value.
    #[serde(default)]
    pub default_value: String,
    /// Validation rules.
    #[serde(default, deserialize_with = "deserialize_rules")]
    pub rules: Vec<String>,
    /// Sort order.
    #[serde(default)]
    pub sort_order: i32,
    /// Whether users may view the value.
    #[serde(default = "default_true")]
    pub user_viewable: bool,
    /// Whether users may edit the value.
    #[serde(default = "default_true")]
    pub user_editable: bool,
}

fn default_true() -> bool {
    true
}

fn default_egg_version() -> String {
    DEFAULT_EGG_VERSION.to_owned()
}

impl EggDocument {
    fn from_egg(egg: &Egg, variables: &[EggVariable]) -> Self {
        Self {
            version: EGG_DOCUMENT_VERSION,
            egg_version: egg.version().to_owned(),
            name: egg.name().to_owned(),
            identifier: egg.identifier().to_owned(),
            author: egg.author().to_owned(),
            description: egg.description().to_owned(),
            icon: egg.icon().map(str::to_owned),
            docker_images: egg.docker_images().to_vec(),
            startup_commands: egg.startup_commands().to_vec(),
            install_script: egg.install_script().cloned(),
            config_files: egg.config_files().cloned(),
            startup_detection: egg.startup_detection().cloned(),
            stop_command: egg.stop_command().map(str::to_owned),
            log_configuration: egg.log_configuration().cloned(),
            features: egg.features().to_vec(),
            file_denylist: egg.file_denylist().to_vec(),
            force_outgoing_ip: egg.force_outgoing_ip(),
            update_url: egg.update_url().map(str::to_owned),
            tags: egg.tags().to_vec(),
            variables: variables
                .iter()
                .map(EggVariableDocument::from_variable)
                .collect(),
        }
    }
}

impl EggVariableDocument {
    fn from_variable(variable: &EggVariable) -> Self {
        Self {
            name: variable.name().to_owned(),
            description: variable.description().to_owned(),
            env_variable: variable.env_variable().to_owned(),
            default_value: variable.default_value().to_owned(),
            rules: variable.rules().to_vec(),
            sort_order: variable.sort_order(),
            user_viewable: variable.user_viewable(),
            user_editable: variable.user_editable(),
        }
    }
}

impl EggService {
    /// Export an egg and its variables as a portable document.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown egg and rejects a broken
    /// parent chain.
    pub async fn export_egg(&self, id: EggId) -> Result<EggDocument, DomainError> {
        let egg = self.get_egg(id).await?;
        let mut variables = self.variables.list_by_egg(id).await?;
        variables.sort_by(|left, right| {
            left.sort_order()
                .cmp(&right.sort_order())
                .then_with(|| left.env_variable().cmp(right.env_variable()))
        });
        Ok(EggDocument::from_egg(&egg, &variables))
    }

    /// Import an egg from a portable document as a new egg.
    ///
    /// Reserved environment names are renamed with a safe prefix and the
    /// startup commands are rewritten to match. Everything is validated before
    /// the egg is stored, so a rejected document creates nothing.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unsupported document version,
    /// an invalid egg field, or an invalid or duplicate variable, and
    /// [`DomainError::Conflict`] when no unique identifier can be derived.
    pub async fn import_egg(&self, document: EggDocument) -> Result<Egg, DomainError> {
        if document.version != EGG_DOCUMENT_VERSION {
            return Err(DomainError::validation(
                "version",
                format!("unsupported document version {}", document.version),
            ));
        }
        let mut document = document;
        rewrite_reserved_names(&mut document.variables, &mut document.startup_commands);

        let spec = egg_spec(&document);
        let egg = Egg::new(EggId::new(), spec.clone())?;
        let identifier = self.unique_identifier(egg.identifier()).await?;
        let egg = if identifier == egg.identifier() {
            egg
        } else {
            Egg::new(egg.id(), EggSpec { identifier, ..spec })?
        };
        let variables = build_variables(&document, egg.id())?;

        self.eggs.create(&egg).await?;
        for (index, variable) in variables.iter().enumerate() {
            if let Err(error) = self.variables.create(variable).await {
                for created in &variables[..index] {
                    let _ = self.variables.delete(egg.id(), created.id()).await;
                }
                let _ = self.eggs.delete(egg.id()).await;
                return Err(error);
            }
        }
        Ok(egg)
    }

    async fn unique_identifier(&self, base: &str) -> Result<String, DomainError> {
        if self.eggs.find_by_identifier(base).await?.is_none() {
            return Ok(base.to_owned());
        }
        for suffix in 2..=1000 {
            let candidate = format!("{base}-{suffix}");
            if self.eggs.find_by_identifier(&candidate).await?.is_none() {
                return Ok(candidate);
            }
        }
        Err(DomainError::conflict("an egg with this identifier exists"))
    }
}

fn egg_spec(document: &EggDocument) -> EggSpec {
    EggSpec {
        version: document.egg_version.clone(),
        name: document.name.clone(),
        identifier: document.identifier.clone(),
        author: document.author.clone(),
        description: document.description.clone(),
        icon: document.icon.clone(),
        docker_images: document.docker_images.clone(),
        startup_commands: document.startup_commands.clone(),
        install_script: document.install_script.clone(),
        config_files: document.config_files.clone(),
        startup_detection: document.startup_detection.clone(),
        stop_command: document.stop_command.clone(),
        log_configuration: document.log_configuration.clone(),
        features: document.features.clone(),
        file_denylist: document.file_denylist.clone(),
        force_outgoing_ip: document.force_outgoing_ip,
        update_url: document.update_url.clone(),
        tags: document.tags.clone(),
        parent_id: None,
    }
}

fn build_variables(document: &EggDocument, egg_id: EggId) -> Result<Vec<EggVariable>, DomainError> {
    let mut seen = BTreeSet::new();
    let mut variables = Vec::with_capacity(document.variables.len());
    for variable in &document.variables {
        let built = EggVariable::new(
            EggVariableId::new(),
            egg_id,
            VariableSpec {
                name: variable.name.clone(),
                description: variable.description.clone(),
                env_variable: variable.env_variable.clone(),
                default_value: variable.default_value.clone(),
                rules: variable.rules.clone(),
                sort_order: variable.sort_order,
                user_viewable: variable.user_viewable,
                user_editable: variable.user_editable,
            },
        )?;
        if !seen.insert(built.env_variable().to_ascii_uppercase()) {
            return Err(DomainError::validation(
                "env_variable",
                format!("duplicate environment name `{}`", built.env_variable()),
            ));
        }
        variables.push(built);
    }
    Ok(variables)
}

/// Rename reserved environment names and rewrite their startup placeholders.
fn rewrite_reserved_names(variables: &mut [EggVariableDocument], startup_commands: &mut [String]) {
    let mut taken: BTreeSet<String> = variables
        .iter()
        .map(|variable| variable.env_variable.to_ascii_uppercase())
        .collect();
    for variable in variables {
        if !is_reserved_env_name(&variable.env_variable) {
            continue;
        }
        let original = variable.env_variable.clone();
        let mut candidate = format!("{RESERVED_ENV_PREFIX}{original}");
        let mut counter = 2;
        while is_reserved_env_name(&candidate) || taken.contains(&candidate.to_ascii_uppercase()) {
            candidate = format!("{RESERVED_ENV_PREFIX}{counter}_{original}");
            counter += 1;
        }
        taken.insert(candidate.to_ascii_uppercase());
        variable.env_variable.clone_from(&candidate);

        let placeholder = format!("{{{{{original}}}}}");
        let replacement = format!("{{{{{candidate}}}}}");
        for command in startup_commands.iter_mut() {
            *command = command.replace(&placeholder, &replacement);
        }
    }
}
/// A parsed and validated egg document, ready to store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedEgg {
    /// The egg to create.
    pub egg: NewEgg,
    /// The variables to create on the egg.
    pub variables: Vec<NewEggVariable>,
}

/// Parses and validates an egg document.
#[async_trait]
pub trait EggDocumentImporter: Send + Sync {
    /// Parse, validate, and normalize an egg document.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the document is malformed or
    /// an egg or variable field breaks its invariant.
    async fn import_document(&self, document: &str) -> Result<ImportedEgg, DomainError>;
}

/// A JSON egg document importer that validates through the egg domain.
#[derive(Debug, Clone, Copy, Default)]
pub struct JsonEggDocumentImporter;

#[derive(Debug, Deserialize)]
struct CatalogEggDocument {
    #[serde(default)]
    name: String,
    #[serde(default)]
    identifier: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default, deserialize_with = "deserialize_docker_images")]
    docker_images: Vec<String>,
    #[serde(
        default,
        alias = "startup",
        deserialize_with = "deserialize_startup_commands"
    )]
    startup_commands: Vec<String>,
    #[serde(default)]
    install_script: Option<InstallScript>,
    #[serde(default)]
    config_files: Option<Vec<ConfigFile>>,
    #[serde(default)]
    startup_detection: Option<StartupDetection>,
    #[serde(default)]
    stop_command: Option<String>,
    #[serde(default)]
    log_configuration: Option<LogConfiguration>,
    #[serde(default)]
    features: Vec<String>,
    #[serde(default)]
    file_denylist: Vec<String>,
    #[serde(default)]
    force_outgoing_ip: bool,
    #[serde(default)]
    update_url: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    variables: Vec<VariableDocument>,
}

#[derive(Debug, Deserialize)]
struct VariableDocument {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    env_variable: String,
    #[serde(default)]
    default_value: String,
    #[serde(default, deserialize_with = "deserialize_rules")]
    rules: Vec<String>,
    #[serde(default)]
    sort_order: i32,
    #[serde(default = "default_true")]
    user_viewable: bool,
    #[serde(default = "default_true")]
    user_editable: bool,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum DockerImagesDocument {
    List(Vec<String>),
    Map(BTreeMap<String, String>),
}

fn deserialize_docker_images<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<DockerImagesDocument>::deserialize(deserializer).map(|images| match images {
        None => Vec::new(),
        Some(DockerImagesDocument::List(images)) => images,
        Some(DockerImagesDocument::Map(images)) => images.into_values().collect(),
    })
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum StartupCommandsDocument {
    One(String),
    Many(Vec<String>),
}

fn deserialize_startup_commands<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<StartupCommandsDocument>::deserialize(deserializer).map(|commands| match commands {
        None => Vec::new(),
        Some(StartupCommandsDocument::One(command)) => vec![command],
        Some(StartupCommandsDocument::Many(commands)) => commands,
    })
}

#[async_trait]
impl EggDocumentImporter for JsonEggDocumentImporter {
    async fn import_document(&self, document: &str) -> Result<ImportedEgg, DomainError> {
        let document: CatalogEggDocument = serde_json::from_str(document)
            .map_err(|error| DomainError::validation("document", error.to_string()))?;

        let egg_spec = EggSpec {
            version: domain_eggs::DEFAULT_EGG_VERSION.to_owned(),
            name: document.name,
            identifier: document.identifier,
            author: document.author,
            description: document.description,
            icon: document.icon,
            docker_images: document.docker_images,
            startup_commands: document.startup_commands,
            install_script: document.install_script,
            config_files: document.config_files,
            startup_detection: document.startup_detection,
            stop_command: document.stop_command,
            log_configuration: document.log_configuration,
            features: document.features,
            file_denylist: document.file_denylist,
            force_outgoing_ip: document.force_outgoing_ip,
            update_url: document.update_url,
            tags: document.tags,
            parent_id: None,
        };
        let egg = Egg::new(EggId::new(), egg_spec.clone())?;

        let mut env_names = BTreeSet::new();
        let mut variables = Vec::with_capacity(document.variables.len());
        for variable in document.variables {
            let spec = VariableSpec {
                name: variable.name,
                description: variable.description,
                env_variable: variable.env_variable,
                default_value: variable.default_value,
                rules: variable.rules,
                sort_order: variable.sort_order,
                user_viewable: variable.user_viewable,
                user_editable: variable.user_editable,
            };
            let validated = EggVariable::new(EggVariableId::new(), egg.id(), spec.clone())?;
            if !env_names.insert(validated.env_variable().to_owned()) {
                return Err(DomainError::validation(
                    "env_variable",
                    format!(
                        "duplicate environment name `{}` in the document",
                        validated.env_variable()
                    ),
                ));
            }
            variables.push(NewEggVariable::from(spec));
        }

        Ok(ImportedEgg {
            egg: NewEgg::from(egg_spec),
            variables,
        })
    }
}
