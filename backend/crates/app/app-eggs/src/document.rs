//! Versioned portable egg documents for export and import.

use std::collections::BTreeSet;

use async_trait::async_trait;
use domain_eggs::{
    ConfigFile, DEFAULT_EGG_VERSION, Egg, EggSpec, EggVariable, InstallScript, LogConfiguration,
    StartupDetection, VariableSpec, deserialize_rules, is_reserved_env_name,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{EggId, EggVariableId};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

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

/// Parse a JSON or YAML egg document text into a JSON value.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the text is neither valid JSON nor
/// valid YAML.
pub fn parse_document_text(text: &str) -> Result<Value, DomainError> {
    match serde_json::from_str::<Value>(text) {
        Ok(value) => Ok(value),
        Err(_) => serde_yaml::from_str::<Value>(text)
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
    #[serde(default)]
    pub docker_images: Vec<String>,
    /// Startup commands, at least one and distinct.
    #[serde(default)]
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

pub(crate) fn egg_spec(document: &EggDocument) -> EggSpec {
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

/// Normalize a JSON egg document into the Leaf portable document shape.
///
/// Accepts Leaf documents (with `version`), Pelican egg exports (`meta` with
/// `PLCN_v1` to `PLCN_v3` or `PTDL_v1` to `PTDL_v2`, nested `config` and
/// `scripts`), and the flat catalog shape.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the document is not an object,
/// names an unknown Pelican version, or carries a nested value that is not
/// valid JSON.
pub fn normalize_document(value: serde_json::Value) -> Result<EggDocument, DomainError> {
    let Some(object) = value.as_object() else {
        return Err(DomainError::validation("document", "expected an object"));
    };
    if object.contains_key("version") && !object.contains_key("meta") {
        return serde_json::from_value(value)
            .map_err(|error| DomainError::validation("document", error.to_string()));
    }
    let normalized = normalize_value(value)?;
    serde_json::from_value(normalized)
        .map_err(|error| DomainError::validation("document", error.to_string()))
}

fn normalize_value(value: serde_json::Value) -> Result<serde_json::Value, DomainError> {
    let Value::Object(mut object) = value else {
        return Err(DomainError::validation("document", "expected an object"));
    };
    if object.contains_key("meta")
        || object.contains_key("config")
        || object.contains_key("scripts")
    {
        normalize_pelican(&mut object)?;
    }
    normalize_lists(&mut object);
    normalize_variables(&mut object);
    for key in ["features", "file_denylist", "tags", "variables"] {
        let empty = object.get(key).is_some_and(|value| {
            value.is_null() || value.as_object().is_some_and(serde_json::Map::is_empty)
        });
        if empty {
            object.insert(key.into(), Value::Array(Vec::new()));
        }
    }
    object
        .entry("version")
        .or_insert_with(|| Value::from(EGG_DOCUMENT_VERSION));
    Ok(Value::Object(object))
}

fn normalize_pelican(object: &mut serde_json::Map<String, Value>) -> Result<(), DomainError> {
    let meta = object.get("meta").and_then(Value::as_object).cloned();
    if let Some(meta) = meta {
        if let Some(version) = meta.get("version").and_then(Value::as_str)
            && !matches!(
                version,
                "PTDL_v1" | "PTDL_v2" | "PLCN_v1" | "PLCN_v2" | "PLCN_v3"
            )
        {
            return Err(DomainError::validation(
                "document",
                format!("unsupported Pelican egg version `{version}`"),
            ));
        }
        if let Some(update_url) = meta.get("update_url").and_then(Value::as_str) {
            object
                .entry("update_url")
                .or_insert_with(|| Value::String(update_url.to_owned()));
        }
    }
    if object
        .get("image")
        .and_then(Value::as_str)
        .is_some_and(|image| image.starts_with("data:"))
    {
        object.remove("image");
    }
    if !object.contains_key("docker_images") {
        if let Some(image) = object.remove("image") {
            object.insert("docker_images".into(), Value::Array(vec![image]));
        } else if let Some(images) = object.remove("images") {
            object.insert("docker_images".into(), images);
        }
    }
    normalize_pelican_config(object)?;
    normalize_pelican_scripts(object)?;
    if object
        .get("icon")
        .and_then(Value::as_str)
        .is_some_and(|icon| icon.starts_with("data:"))
    {
        object.remove("icon");
    }
    Ok(())
}

fn normalize_pelican_config(
    object: &mut serde_json::Map<String, Value>,
) -> Result<(), DomainError> {
    let Some(config) = object.remove("config") else {
        return Ok(());
    };
    let config = nested_object(config)?;
    if let Some(files) = config.get("files") {
        let files = nested_value(files.clone())?;
        if let Value::Object(map) = files {
            let list = map
                .into_iter()
                .map(|(path, mut file)| {
                    if let Value::Object(entry) = &mut file {
                        entry.insert("path".into(), Value::String(path));
                    }
                    file
                })
                .collect();
            object.insert("config_files".into(), Value::Array(list));
        }
    }
    if let Some(startup) = config.get("startup") {
        object.insert("startup_detection".into(), nested_value(startup.clone())?);
    }
    if let Some(logs) = config.get("logs") {
        object.insert("log_configuration".into(), nested_value(logs.clone())?);
    }
    if let Some(stop) = config.get("stop") {
        object.insert("stop_command".into(), stop.clone());
    }
    Ok(())
}

fn normalize_pelican_scripts(
    object: &mut serde_json::Map<String, Value>,
) -> Result<(), DomainError> {
    let Some(scripts) = object.remove("scripts") else {
        return Ok(());
    };
    let scripts = nested_object(scripts)?;
    if let Some(installation) = scripts.get("installation") {
        object.insert("install_script".into(), nested_value(installation.clone())?);
    }
    Ok(())
}

fn normalize_lists(object: &mut serde_json::Map<String, Value>) {
    if let Some(images) = object.remove("docker_images") {
        let images = match images {
            Value::Object(map) => Value::Array(map.into_values().collect()),
            other => other,
        };
        object.insert("docker_images".into(), images);
    }
    if let Some(commands) = object
        .remove("startup_commands")
        .or_else(|| object.remove("startup"))
    {
        let commands = match commands {
            Value::Object(map) => {
                let mut ordered = Vec::with_capacity(map.len());
                if let Some(default) = map.get("Default") {
                    ordered.push(default.clone());
                }
                for (key, value) in map {
                    if key != "Default" {
                        ordered.push(value);
                    }
                }
                Value::Array(ordered)
            }
            Value::String(text) => Value::Array(vec![Value::String(text)]),
            other => other,
        };
        object.insert("startup_commands".into(), commands);
    }
}

fn normalize_variables(object: &mut serde_json::Map<String, Value>) {
    if let Some(Value::Array(variables)) = object.remove("variables") {
        let variables = variables
            .into_iter()
            .map(|mut variable| {
                if let Value::Object(entry) = &mut variable {
                    if !entry.contains_key("sort_order")
                        && let Some(sort) = entry.remove("sort")
                    {
                        entry.insert("sort_order".into(), sort);
                    }
                    match entry.get("default_value").cloned() {
                        Some(Value::Bool(flag)) => {
                            entry.insert("default_value".into(), Value::String(flag.to_string()));
                        }
                        Some(Value::Number(number)) => {
                            entry.insert("default_value".into(), Value::String(number.to_string()));
                        }
                        Some(Value::Null) => {
                            entry.insert("default_value".into(), Value::String(String::new()));
                        }
                        _ => {}
                    }
                    let empty_rules = entry.get("rules").is_some_and(|rules| {
                        rules.is_null() || rules.as_object().is_some_and(serde_json::Map::is_empty)
                    });
                    if empty_rules {
                        entry.insert("rules".into(), Value::Array(Vec::new()));
                    }
                }
                variable
            })
            .collect();
        object.insert("variables".into(), Value::Array(variables));
    }
}

fn nested_value(value: serde_json::Value) -> Result<serde_json::Value, DomainError> {
    match value {
        Value::String(text) => serde_json::from_str(&text)
            .map_err(|error| DomainError::validation("document", error.to_string())),
        other => Ok(other),
    }
}

fn nested_object(
    value: serde_json::Value,
) -> Result<serde_json::Map<String, serde_json::Value>, DomainError> {
    match nested_value(value)? {
        Value::Object(map) => Ok(map),
        _ => Err(DomainError::validation("document", "expected an object")),
    }
}

/// A JSON egg document importer that validates through the egg domain.
#[derive(Debug, Clone, Copy, Default)]
pub struct JsonEggDocumentImporter;

#[async_trait]
impl EggDocumentImporter for JsonEggDocumentImporter {
    async fn import_document(&self, document: &str) -> Result<ImportedEgg, DomainError> {
        let value = parse_document_text(document)?;
        let mut document = normalize_document(value)?;
        rewrite_reserved_names(&mut document.variables, &mut document.startup_commands);

        let spec = egg_spec(&document);
        let egg = Egg::new(EggId::new(), spec.clone())?;

        let mut env_names = BTreeSet::new();
        let mut variables = Vec::with_capacity(document.variables.len());
        for variable in &document.variables {
            let spec = VariableSpec {
                name: variable.name.clone(),
                description: variable.description.clone(),
                env_variable: variable.env_variable.clone(),
                default_value: variable.default_value.clone(),
                rules: variable.rules.clone(),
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
            egg: NewEgg::from(spec),
            variables,
        })
    }
}
