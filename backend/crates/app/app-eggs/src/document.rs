//! Versioned portable egg documents for export and import.

use std::collections::BTreeSet;

use domain_eggs::{
    ConfigFile, Egg, EggSpec, EggVariable, InstallScript, LogConfiguration, StartupDetection,
    VariableSpec, deserialize_rules, is_reserved_env_name,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{EggId, EggVariableId};
use serde::{Deserialize, Serialize};

use crate::EggService;

/// The document format version this crate exports and imports.
pub const EGG_DOCUMENT_VERSION: u32 = 1;

/// The prefix given to a reserved environment name when an imported document
/// is rewritten.
pub const RESERVED_ENV_PREFIX: &str = "EGG_";

/// A portable egg definition and its variables.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EggDocument {
    /// The document format version.
    pub version: u32,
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

impl EggDocument {
    fn from_egg(egg: &Egg, variables: &[EggVariable]) -> Self {
        Self {
            version: EGG_DOCUMENT_VERSION,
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
