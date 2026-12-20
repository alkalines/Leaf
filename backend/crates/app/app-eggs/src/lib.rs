//! Egg administration: CRUD, inheritance, deletion guards, and variables.

pub mod catalog;
pub mod document;

pub use catalog::EggCatalogService;
pub use document::{
    EGG_DOCUMENT_VERSION, EggDocument, EggDocumentFormat, EggDocumentImporter, EggVariableDocument,
    ImportedEgg, JsonEggDocumentImporter, RESERVED_ENV_PREFIX, decode_document, encode_document,
    normalize_document, parse_document_text,
};

use std::collections::BTreeSet;
use std::sync::Arc;

use domain_eggs::{
    ConfigFile, Egg, EggRepository, EggSpec, EggUpdateSource, EggUsage, EggVariable,
    EggVariableRepository, InstallScript, LogConfiguration, StartupDetection, VariableSpec,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{EggId, EggVariableId};

/// What an administrator supplies to create an egg.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewEgg {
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
    /// Install script override.
    pub install_script: Option<InstallScript>,
    /// Configuration files override.
    pub config_files: Option<Vec<ConfigFile>>,
    /// Startup detection override.
    pub startup_detection: Option<StartupDetection>,
    /// Stop command or `^`-prefixed signal override.
    pub stop_command: Option<String>,
    /// Log configuration override.
    pub log_configuration: Option<LogConfiguration>,
    /// Supported feature names.
    pub features: Vec<String>,
    /// Files hidden from the file manager.
    pub file_denylist: Vec<String>,
    /// Whether outbound traffic uses the primary allocation.
    pub force_outgoing_ip: bool,
    /// URL the panel checks for updates.
    pub update_url: Option<String>,
    /// Free-form tags.
    pub tags: Vec<String>,
    /// Parent egg whose unset configuration and script fields are inherited.
    pub parent_id: Option<EggId>,
}

/// What an administrator can change about an egg.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EggChanges {
    /// A new semantic version.
    pub version: Option<String>,
    /// A new name.
    pub name: Option<String>,
    /// A new identifier.
    pub identifier: Option<String>,
    /// A new author.
    pub author: Option<String>,
    /// A new description.
    pub description: Option<String>,
    /// A new icon.
    pub icon: Option<String>,
    /// New Docker images.
    pub docker_images: Option<Vec<String>>,
    /// New startup commands.
    pub startup_commands: Option<Vec<String>>,
    /// A new install script override.
    pub install_script: Option<InstallScript>,
    /// New configuration files override.
    pub config_files: Option<Vec<ConfigFile>>,
    /// A new startup detection override.
    pub startup_detection: Option<StartupDetection>,
    /// A new stop command override.
    pub stop_command: Option<String>,
    /// A new log configuration override.
    pub log_configuration: Option<LogConfiguration>,
    /// New features.
    pub features: Option<Vec<String>>,
    /// A new file denylist.
    pub file_denylist: Option<Vec<String>>,
    /// A new force-outgoing-IP flag.
    pub force_outgoing_ip: Option<bool>,
    /// A new update URL.
    pub update_url: Option<String>,
    /// New tags.
    pub tags: Option<Vec<String>>,
    /// A new parent egg.
    pub parent_id: Option<EggId>,
}

/// What an administrator supplies to add an egg variable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewEggVariable {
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

/// What an administrator can change about a variable.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EggVariableChanges {
    /// A new display name.
    pub name: Option<String>,
    /// A new description.
    pub description: Option<String>,
    /// A new environment variable name.
    pub env_variable: Option<String>,
    /// A new default value.
    pub default_value: Option<String>,
    /// New validation rules.
    pub rules: Option<Vec<String>>,
    /// A new sort order.
    pub sort_order: Option<i32>,
    /// A new viewable flag.
    pub user_viewable: Option<bool>,
    /// A new editable flag.
    pub user_editable: Option<bool>,
}

/// Egg administration use cases.
pub struct EggService {
    eggs: Arc<dyn EggRepository>,
    variables: Arc<dyn EggVariableRepository>,
    usage: Arc<dyn EggUsage>,
    updates: Arc<dyn EggUpdateSource>,
}

impl EggService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        eggs: Arc<dyn EggRepository>,
        variables: Arc<dyn EggVariableRepository>,
        usage: Arc<dyn EggUsage>,
        updates: Arc<dyn EggUpdateSource>,
    ) -> Self {
        Self {
            eggs,
            variables,
            usage,
            updates,
        }
    }

    /// Create an egg after validating its fields, parent, and unique
    /// identifier.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for invalid fields or an unknown or
    /// cyclic parent, and [`DomainError::Conflict`] when the identifier is
    /// taken.
    pub async fn create_egg(&self, new: NewEgg) -> Result<Egg, DomainError> {
        let egg = Egg::new(EggId::new(), spec_from_new(new))?;
        if let Some(parent_id) = egg.parent_id() {
            self.ensure_parent(egg.id(), parent_id).await?;
        }
        if self
            .eggs
            .find_by_identifier(egg.identifier())
            .await?
            .is_some_and(|existing| existing.id() != egg.id())
        {
            return Err(DomainError::conflict("an egg with this identifier exists"));
        }
        self.eggs.create(&egg).await?;
        Ok(egg)
    }

    /// Every egg, with inherited configuration resolved.
    ///
    /// # Errors
    ///
    /// Propagates storage failures and rejects a broken parent chain.
    pub async fn list_eggs(&self) -> Result<Vec<Egg>, DomainError> {
        let eggs = self.eggs.list().await?;
        let mut resolved = Vec::with_capacity(eggs.len());
        for egg in &eggs {
            resolved.push(self.resolve_effective(egg).await?);
        }
        Ok(resolved)
    }

    /// One egg, with inherited configuration resolved.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown egg and rejects a
    /// broken parent chain.
    pub async fn get_egg(&self, id: EggId) -> Result<Egg, DomainError> {
        let egg = self
            .eggs
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("egg"))?;
        self.resolve_effective(&egg).await
    }

    /// Change an egg's fields, keeping unset ones unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown egg,
    /// [`DomainError::Validation`] for invalid fields or a cyclic parent, and
    /// [`DomainError::Conflict`] when the identifier is taken by another egg.
    pub async fn update_egg(&self, id: EggId, changes: EggChanges) -> Result<Egg, DomainError> {
        let existing = self
            .eggs
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("egg"))?;
        let mut spec = existing.to_spec();
        apply_egg_changes(&mut spec, changes.clone());
        let egg = Egg::new(id, spec)?;

        if let Some(parent_id) = changes.parent_id {
            self.ensure_parent(id, parent_id).await?;
        }
        if let Some(other) = self.eggs.find_by_identifier(egg.identifier()).await?
            && other.id() != egg.id()
        {
            return Err(DomainError::conflict("an egg with this identifier exists"));
        }

        self.eggs.update(&egg).await?;
        self.resolve_effective(&egg).await
    }

    /// Delete an egg that no server uses and that has no child eggs.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown egg and
    /// [`DomainError::Conflict`] when a server uses it or a child inherits
    /// from it.
    pub async fn delete_egg(&self, id: EggId) -> Result<(), DomainError> {
        let egg = self
            .eggs
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("egg"))?;
        let children = self
            .eggs
            .list()
            .await?
            .iter()
            .filter(|candidate| candidate.parent_id() == Some(id))
            .count();
        let children = u64::try_from(children).unwrap_or(u64::MAX);
        let servers_using = self.usage.servers_using(id).await?;
        egg.ensure_deletable(servers_using, children)?;
        self.variables.delete_by_egg(id).await?;
        self.eggs.delete(id).await
    }

    /// Every variable of an egg.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown egg.
    pub async fn list_variables(&self, egg_id: EggId) -> Result<Vec<EggVariable>, DomainError> {
        self.require_egg(egg_id).await?;
        self.variables.list_by_egg(egg_id).await
    }

    /// One variable of an egg.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown variable.
    pub async fn get_variable(
        &self,
        egg_id: EggId,
        id: EggVariableId,
    ) -> Result<EggVariable, DomainError> {
        self.variables
            .find_by_id(egg_id, id)
            .await?
            .ok_or_else(|| DomainError::not_found("variable"))
    }

    /// Add a variable to an egg after validating its environment name.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown egg,
    /// [`DomainError::Validation`] for an invalid or reserved environment
    /// name, and [`DomainError::Conflict`] when the environment name is
    /// already used by the egg.
    pub async fn create_variable(
        &self,
        egg_id: EggId,
        new: NewEggVariable,
    ) -> Result<EggVariable, DomainError> {
        self.require_egg(egg_id).await?;
        let variable = EggVariable::new(EggVariableId::new(), egg_id, spec_from_new_variable(new))?;
        if self
            .variables
            .find_by_env(egg_id, variable.env_variable())
            .await?
            .is_some()
        {
            return Err(DomainError::conflict(
                "a variable with this environment name exists",
            ));
        }
        self.variables.create(&variable).await?;
        Ok(variable)
    }

    /// Change a variable, keeping unset fields unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown variable,
    /// [`DomainError::Validation`] for an invalid or reserved environment
    /// name, and [`DomainError::Conflict`] when the environment name is
    /// already used by another variable of the egg.
    pub async fn update_variable(
        &self,
        egg_id: EggId,
        id: EggVariableId,
        changes: EggVariableChanges,
    ) -> Result<EggVariable, DomainError> {
        let existing = self.get_variable(egg_id, id).await?;
        let mut spec = existing.to_spec();
        apply_variable_changes(&mut spec, changes);
        let variable = EggVariable::new(id, egg_id, spec)?;
        if let Some(other) = self
            .variables
            .find_by_env(egg_id, variable.env_variable())
            .await?
            && other.id() != id
        {
            return Err(DomainError::conflict(
                "a variable with this environment name exists",
            ));
        }
        self.variables.update(&variable).await?;
        Ok(variable)
    }

    /// Remove a variable from an egg.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown variable.
    pub async fn delete_variable(
        &self,
        egg_id: EggId,
        id: EggVariableId,
    ) -> Result<(), DomainError> {
        let _ = self.get_variable(egg_id, id).await?;
        self.variables.delete(egg_id, id).await
    }

    async fn require_egg(&self, egg_id: EggId) -> Result<(), DomainError> {
        if self.eggs.find_by_id(egg_id).await?.is_none() {
            return Err(DomainError::not_found("egg"));
        }
        Ok(())
    }

    /// Reject a parent that does not exist, is the egg itself, or loops.
    async fn ensure_parent(&self, egg_id: EggId, parent_id: EggId) -> Result<(), DomainError> {
        let mut current = Some(parent_id);
        let mut visited = BTreeSet::from([egg_id]);
        while let Some(id) = current {
            if !visited.insert(id) {
                return Err(DomainError::validation("parent_id", "parent cycle"));
            }
            let parent = self
                .eggs
                .find_by_id(id)
                .await?
                .ok_or_else(|| DomainError::validation("parent_id", "unknown parent egg"))?;
            current = parent.parent_id();
        }
        Ok(())
    }

    /// Check an egg's update URL and cache the newer advertised version.
    ///
    /// Returns the advertised version when it is newer than the egg's current
    /// version, or `None` when no update is available or no update URL is set.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown egg, propagates the
    /// update source failure, and returns [`DomainError::Validation`] when the
    /// advertised version is malformed.
    pub async fn check_update(&self, id: EggId) -> Result<Option<String>, DomainError> {
        let mut egg = self
            .eggs
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("egg"))?;
        let available = match egg.update_url().map(str::to_owned) {
            Some(url) => match self.updates.latest_version(&url).await? {
                Some(advertised) => egg.newer_version(&advertised)?,
                None => None,
            },
            None => None,
        };
        if egg.update_available() != available.as_deref() {
            egg.record_update_available(available.clone());
            self.eggs.update(&egg).await?;
        }
        Ok(available)
    }

    /// Resolve inherited configuration and script fields through the parent
    /// chain, applying ancestors from the root down to the direct parent.
    async fn resolve_effective(&self, egg: &Egg) -> Result<Egg, DomainError> {
        let mut chain = Vec::new();
        let mut visited = BTreeSet::from([egg.id()]);
        let mut current = egg.parent_id();
        while let Some(parent_id) = current {
            if !visited.insert(parent_id) {
                return Err(DomainError::validation("parent_id", "parent cycle"));
            }
            let parent = self
                .eggs
                .find_by_id(parent_id)
                .await?
                .ok_or_else(|| DomainError::validation("parent_id", "unknown parent egg"))?;
            current = parent.parent_id();
            chain.push(parent);
        }

        let mut resolved_parent: Option<Egg> = None;
        for ancestor in chain.iter().rev() {
            let mut resolved = ancestor.clone();
            if let Some(parent) = &resolved_parent {
                resolved.apply_parent(parent);
            }
            resolved_parent = Some(resolved);
        }

        let mut effective = egg.clone();
        if let Some(parent) = &resolved_parent {
            effective.apply_parent(parent);
        }
        Ok(effective)
    }
}

fn spec_from_new(new: NewEgg) -> EggSpec {
    EggSpec {
        version: new.version,
        name: new.name,
        identifier: new.identifier,
        author: new.author,
        description: new.description,
        icon: new.icon,
        docker_images: new.docker_images,
        startup_commands: new.startup_commands,
        install_script: new.install_script,
        config_files: new.config_files,
        startup_detection: new.startup_detection,
        stop_command: new.stop_command,
        log_configuration: new.log_configuration,
        features: new.features,
        file_denylist: new.file_denylist,
        force_outgoing_ip: new.force_outgoing_ip,
        update_url: new.update_url,
        tags: new.tags,
        parent_id: new.parent_id,
    }
}

fn apply_egg_changes(spec: &mut EggSpec, changes: EggChanges) {
    if let Some(value) = changes.version {
        spec.version = value;
    }
    if let Some(value) = changes.name {
        spec.name = value;
    }
    if let Some(value) = changes.identifier {
        spec.identifier = value;
    }
    if let Some(value) = changes.author {
        spec.author = value;
    }
    if let Some(value) = changes.description {
        spec.description = value;
    }
    if let Some(value) = changes.icon {
        spec.icon = Some(value);
    }
    if let Some(value) = changes.docker_images {
        spec.docker_images = value;
    }
    if let Some(value) = changes.startup_commands {
        spec.startup_commands = value;
    }
    if let Some(value) = changes.install_script {
        spec.install_script = Some(value);
    }
    if let Some(value) = changes.config_files {
        spec.config_files = Some(value);
    }
    if let Some(value) = changes.startup_detection {
        spec.startup_detection = Some(value);
    }
    if let Some(value) = changes.stop_command {
        spec.stop_command = Some(value);
    }
    if let Some(value) = changes.log_configuration {
        spec.log_configuration = Some(value);
    }
    if let Some(value) = changes.features {
        spec.features = value;
    }
    if let Some(value) = changes.file_denylist {
        spec.file_denylist = value;
    }
    if let Some(value) = changes.force_outgoing_ip {
        spec.force_outgoing_ip = value;
    }
    if let Some(value) = changes.update_url {
        spec.update_url = Some(value);
    }
    if let Some(value) = changes.tags {
        spec.tags = value;
    }
    if let Some(value) = changes.parent_id {
        spec.parent_id = Some(value);
    }
}

fn spec_from_new_variable(new: NewEggVariable) -> VariableSpec {
    VariableSpec {
        name: new.name,
        description: new.description,
        env_variable: new.env_variable,
        default_value: new.default_value,
        rules: new.rules,
        sort_order: new.sort_order,
        user_viewable: new.user_viewable,
        user_editable: new.user_editable,
    }
}

impl From<EggSpec> for NewEgg {
    fn from(spec: EggSpec) -> Self {
        Self {
            version: spec.version,
            name: spec.name,
            identifier: spec.identifier,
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
        }
    }
}

impl From<VariableSpec> for NewEggVariable {
    fn from(spec: VariableSpec) -> Self {
        Self {
            name: spec.name,
            description: spec.description,
            env_variable: spec.env_variable,
            default_value: spec.default_value,
            rules: spec.rules,
            sort_order: spec.sort_order,
            user_viewable: spec.user_viewable,
            user_editable: spec.user_editable,
        }
    }
}

fn apply_variable_changes(spec: &mut VariableSpec, changes: EggVariableChanges) {
    if let Some(value) = changes.name {
        spec.name = value;
    }
    if let Some(value) = changes.description {
        spec.description = value;
    }
    if let Some(value) = changes.env_variable {
        spec.env_variable = value;
    }
    if let Some(value) = changes.default_value {
        spec.default_value = value;
    }
    if let Some(value) = changes.rules {
        spec.rules = value;
    }
    if let Some(value) = changes.sort_order {
        spec.sort_order = value;
    }
    if let Some(value) = changes.user_viewable {
        spec.user_viewable = value;
    }
    if let Some(value) = changes.user_editable {
        spec.user_editable = value;
    }
}
