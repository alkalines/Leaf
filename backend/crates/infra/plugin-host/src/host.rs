//! Extension host lifecycle: discovery, import, enable, disable, update,
//! uninstall, load order, settings, safe mode, and development mode.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use domain_extensions::{
    ExtensionPoints, ExtensionSettingField, ExtensionSettingsForm, LanguagePack,
    ResolvedExtensionPoints,
};
use semver::Version;
use uuid::Uuid;

use crate::archive::{self, ParsedArchive};
use crate::error::ExtensionError;
use crate::limits::HostLimits;
use crate::manifest::{ExtensionCategory, ExtensionId, Manifest, validate_http_url};
use crate::ports::HostPorts;
use crate::sandbox::{ExecutionInput, ExecutionOutput, Sandbox};
use crate::state;
use crate::status::{Extension, ExtensionStatus, LoadError, LoadReport, LoadedExtension};

/// Configuration for an [`ExtensionHost`].
#[derive(Debug, Clone)]
pub struct HostConfig {
    /// Managed extensions directory.
    pub extensions_dir: PathBuf,
    /// Panel version checked against manifest `panel_version`.
    pub panel_version: Version,
    /// Extension API version checked against manifest `api_version`.
    pub api_version: Version,
    /// When true, discovery reports every extension disabled and nothing
    /// loads or enables.
    pub safe_mode: bool,
    /// When true, sandbox errors include guest stderr.
    pub development_mode: bool,
    /// Archive and sandbox limits.
    pub limits: HostLimits,
}

impl HostConfig {
    /// Configuration with the default panel `0.1.0`, extension API `1.0.0`,
    /// safe and development modes off, and default limits.
    #[must_use]
    pub fn new(extensions_dir: impl Into<PathBuf>) -> Self {
        Self {
            extensions_dir: extensions_dir.into(),
            panel_version: Version::new(0, 1, 0),
            api_version: Version::new(1, 0, 0),
            safe_mode: false,
            development_mode: false,
            limits: HostLimits::default(),
        }
    }

    /// Enable or disable safe mode.
    #[must_use]
    pub fn with_safe_mode(mut self, safe_mode: bool) -> Self {
        self.safe_mode = safe_mode;
        self
    }

    /// Enable or disable development mode.
    #[must_use]
    pub fn with_development_mode(mut self, development_mode: bool) -> Self {
        self.development_mode = development_mode;
        self
    }

    /// Override the panel and extension API versions.
    #[must_use]
    pub fn with_versions(mut self, panel_version: Version, api_version: Version) -> Self {
        self.panel_version = panel_version;
        self.api_version = api_version;
        self
    }
}

/// The extension host over one managed extensions directory.
pub struct ExtensionHost {
    config: HostConfig,
    extensions: BTreeMap<ExtensionId, Extension>,
    loaded: Vec<ExtensionId>,
    sandbox: Sandbox,
    ports: HostPorts,
}

impl ExtensionHost {
    /// Open the host: create the directory when missing, load persisted state,
    /// and discover installed extensions. Malformed manifests become failed
    /// entries rather than an error.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError::Io`] when the directory cannot be created or
    /// [`ExtensionError::Runtime`] when the WASI engine cannot start.
    pub fn open(config: HostConfig, ports: HostPorts) -> Result<Self, ExtensionError> {
        fs::create_dir_all(&config.extensions_dir).map_err(|error| {
            ExtensionError::Io(format!(
                "create extensions directory `{}`: {error}",
                config.extensions_dir.display()
            ))
        })?;
        let persisted = state::load_state(&config.extensions_dir);
        let extensions = state::discover(&config.extensions_dir, &config, &persisted);
        let sandbox = Sandbox::new(config.limits.clone())?;
        Ok(Self {
            config,
            extensions,
            loaded: Vec::new(),
            sandbox,
            ports,
        })
    }

    /// The managed extensions directory.
    #[must_use]
    pub fn extensions_dir(&self) -> &Path {
        &self.config.extensions_dir
    }

    /// Whether safe mode is active.
    #[must_use]
    pub fn is_safe_mode(&self) -> bool {
        self.config.safe_mode
    }

    /// Whether development mode is active.
    #[must_use]
    pub fn is_development_mode(&self) -> bool {
        self.config.development_mode
    }

    /// Every discovered extension ordered by load order and identifier.
    #[must_use]
    pub fn list(&self) -> Vec<Extension> {
        let mut list: Vec<Extension> = self.extensions.values().cloned().collect();
        list.sort_by(|left, right| {
            left.load_order
                .cmp(&right.load_order)
                .then_with(|| left.id.cmp(&right.id))
        });
        list
    }

    /// Extensions in one category, ordered by load order and identifier.
    #[must_use]
    pub fn list_by_category(&self, category: ExtensionCategory) -> Vec<Extension> {
        self.list()
            .into_iter()
            .filter(|extension| extension.category() == Some(category))
            .collect()
    }

    /// One extension by identifier.
    #[must_use]
    pub fn get(&self, id: &ExtensionId) -> Option<&Extension> {
        self.extensions.get(id)
    }

    /// Enabled extensions whose declared compatibility excludes
    /// `target_version`.
    #[must_use]
    pub fn incompatible_enabled(&self, target_version: &Version) -> Vec<String> {
        self.list()
            .into_iter()
            .filter(|extension| extension.enabled)
            .filter(|extension| {
                extension.manifest.as_ref().is_some_and(|manifest| {
                    manifest
                        .incompatibility(target_version, &self.config.api_version)
                        .is_some()
                })
            })
            .map(|extension| extension.id.to_string())
            .collect()
    }

    /// Identifiers loaded by the last [`Self::start`].
    #[must_use]
    pub fn loaded(&self) -> &[ExtensionId] {
        &self.loaded
    }

    /// Import an archive, validating checksum, traversal, limits, layout, and
    /// manifest before writing anything. An existing installation is replaced
    /// atomically and keeps its settings, load order, and enabled state.
    ///
    /// # Errors
    ///
    /// Returns an [`ExtensionError`] when the archive or manifest is rejected
    /// or the installation cannot be written.
    pub fn import_archive(
        &mut self,
        archive: &[u8],
        checksum: Option<&str>,
    ) -> Result<ExtensionId, ExtensionError> {
        self.install_archive(None, archive, checksum)
    }

    /// Import an archive that must belong to `expected`, used by the hub.
    pub(crate) fn import_expected(
        &mut self,
        expected: &ExtensionId,
        archive: &[u8],
        checksum: Option<&str>,
    ) -> Result<ExtensionId, ExtensionError> {
        self.install_archive(Some(expected), archive, checksum)
    }

    fn install_archive(
        &mut self,
        expected: Option<&ExtensionId>,
        archive: &[u8],
        checksum: Option<&str>,
    ) -> Result<ExtensionId, ExtensionError> {
        let parsed = archive::read_archive(archive, checksum, &self.config.limits)?;
        let id = parsed.manifest.id.clone();
        if let Some(expected) = expected
            && id != *expected
        {
            return Err(ExtensionError::Validation(format!(
                "archive identifier `{id}` does not match extension `{expected}`"
            )));
        }
        let existing = self.extensions.get(&id).cloned();
        self.install_files(&id, &parsed.files)?;
        let record = self.installed_record(&id, parsed, existing.as_ref(), true);
        self.extensions.insert(id.clone(), record);
        self.loaded.retain(|loaded| loaded != &id);
        if existing.is_some() {
            self.ports.registration_hook.unregister(&id);
        }
        self.persist()?;
        Ok(id)
    }

    /// Download an archive from `url` and import it.
    ///
    /// # Errors
    ///
    /// Returns an [`ExtensionError`] when the URL is invalid, the download
    /// fails, or the archive is rejected.
    pub async fn import_from_url(&mut self, url: &str) -> Result<ExtensionId, ExtensionError> {
        validate_http_url(url)?;
        let fetched = self.ports.archive_fetcher.fetch(url).await?;
        self.import_archive(&fetched.bytes, fetched.checksum.as_deref())
    }

    /// Enable an installed extension after checking panel and API
    /// compatibility and the entrypoint file.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError::SafeMode`] in safe mode,
    /// [`ExtensionError::NotFound`] for an unknown identifier,
    /// [`ExtensionError::Incompatible`] when a version requirement fails, or
    /// [`ExtensionError::Validation`] when the manifest or entrypoint is
    /// invalid.
    pub fn enable(&mut self, id: &ExtensionId) -> Result<(), ExtensionError> {
        if self.config.safe_mode {
            return Err(ExtensionError::SafeMode);
        }
        let directory = self.extension_dir(id);
        let Some(extension) = self.extensions.get_mut(id) else {
            return Err(ExtensionError::NotFound(id.clone()));
        };
        let Some(manifest) = extension.manifest.clone() else {
            return Err(ExtensionError::Validation(format!(
                "extension `{id}` has no valid manifest"
            )));
        };
        if let Some(message) =
            manifest.incompatibility(&self.config.panel_version, &self.config.api_version)
        {
            extension.enabled = false;
            extension.status = ExtensionStatus::Incompatible {
                message: message.clone(),
            };
            self.persist()?;
            return Err(ExtensionError::Incompatible(message));
        }
        if !directory.join(&manifest.entrypoint).is_file() {
            let message = format!("entrypoint `{}` is missing", manifest.entrypoint);
            extension.enabled = false;
            extension.status = ExtensionStatus::Errored {
                message: message.clone(),
            };
            self.persist()?;
            return Err(ExtensionError::Validation(message));
        }
        if manifest.capabilities.storage {
            let storage = directory.join("storage");
            fs::create_dir_all(&storage).map_err(|error| {
                ExtensionError::Io(format!("create `{}`: {error}", storage.display()))
            })?;
        }
        extension.enabled = true;
        extension.status = ExtensionStatus::Enabled;
        self.persist()
    }

    /// Disable an installed extension and unload it.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError::NotFound`] for an unknown identifier or
    /// [`ExtensionError::Io`] when state cannot be persisted.
    pub fn disable(&mut self, id: &ExtensionId) -> Result<(), ExtensionError> {
        let Some(extension) = self.extensions.get_mut(id) else {
            return Err(ExtensionError::NotFound(id.clone()));
        };
        extension.enabled = false;
        extension.status = ExtensionStatus::Disabled;
        self.loaded.retain(|loaded| loaded != id);
        self.ports.registration_hook.unregister(id);
        self.persist()
    }

    /// Execute every enabled extension in load order. Safe mode loads nothing.
    /// A failing extension is disabled with its error recorded and the
    /// remaining extensions still load.
    #[must_use]
    pub fn start(&mut self) -> LoadReport {
        self.loaded.clear();
        let mut report = LoadReport::default();
        if self.config.safe_mode {
            return report;
        }
        let mut ordered: Vec<(i64, ExtensionId)> = self
            .extensions
            .values()
            .filter(|extension| extension.enabled && extension.manifest.is_some())
            .map(|extension| (extension.load_order, extension.id.clone()))
            .collect();
        ordered.sort();

        for (_, id) in ordered {
            self.start_one(&id, &mut report);
        }
        report
    }

    /// Save administrator-provided settings for declared keys. Values are
    /// exposed to the sandbox on the next start.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError::NotFound`] for an unknown identifier,
    /// [`ExtensionError::Settings`] when a key is undeclared or a value is
    /// too large, or [`ExtensionError::Io`] when state cannot be persisted.
    pub fn save_settings(
        &mut self,
        id: &ExtensionId,
        values: BTreeMap<String, String>,
    ) -> Result<(), ExtensionError> {
        let Some(extension) = self.extensions.get(id) else {
            return Err(ExtensionError::NotFound(id.clone()));
        };
        let Some(manifest) = extension.manifest.as_ref() else {
            return Err(ExtensionError::Validation(format!(
                "extension `{id}` has no valid manifest"
            )));
        };
        if manifest.settings.is_empty() {
            return Err(ExtensionError::Settings(format!(
                "extension `{id}` declares no settings"
            )));
        }
        for (key, value) in &values {
            if !manifest.declares_setting(key) {
                return Err(ExtensionError::Settings(format!(
                    "extension `{id}` does not declare setting `{key}`"
                )));
            }
            if value.len() > self.config.limits.max_setting_value_bytes {
                return Err(ExtensionError::Settings(format!(
                    "setting `{key}` exceeds the {} byte limit",
                    self.config.limits.max_setting_value_bytes
                )));
            }
        }
        let mut settings = extension.settings.clone();
        settings.extend(values);
        if let Some(extension) = self.extensions.get_mut(id) {
            extension.settings = settings;
        }
        self.persist()
    }

    /// Effective settings for an installed extension.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError::NotFound`] for an unknown identifier.
    pub fn settings(&self, id: &ExtensionId) -> Result<BTreeMap<String, String>, ExtensionError> {
        self.extensions
            .get(id)
            .map(|extension| extension.settings.clone())
            .ok_or_else(|| ExtensionError::NotFound(id.clone()))
    }

    /// The settings form an administrator views for an installed extension.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError::NotFound`] for an unknown identifier and
    /// [`ExtensionError::Validation`] when the manifest is unreadable.
    pub fn settings_form(&self, id: &ExtensionId) -> Result<ExtensionSettingsForm, ExtensionError> {
        let extension = self
            .extensions
            .get(id)
            .ok_or_else(|| ExtensionError::NotFound(id.clone()))?;
        let manifest = extension.manifest.as_ref().ok_or_else(|| {
            ExtensionError::Validation(format!("extension `{id}` has no valid manifest"))
        })?;
        let fields = manifest
            .settings
            .iter()
            .map(|field| ExtensionSettingField {
                key: field.key.clone(),
                label: field.label.clone(),
                default: field.default.clone(),
                value: extension
                    .settings
                    .get(&field.key)
                    .cloned()
                    .or_else(|| field.default.clone())
                    .unwrap_or_default(),
            })
            .collect();
        Ok(ExtensionSettingsForm {
            extension: id.to_string(),
            fields,
        })
    }

    /// The update source URL declared by an installed extension, when any.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError::NotFound`] for an unknown identifier and
    /// [`ExtensionError::Validation`] when the manifest is unreadable.
    pub fn update_source(&self, id: &ExtensionId) -> Result<Option<String>, ExtensionError> {
        let Some(extension) = self.extensions.get(id) else {
            return Err(ExtensionError::NotFound(id.clone()));
        };
        let Some(manifest) = extension.manifest.as_ref() else {
            return Err(ExtensionError::Validation(format!(
                "extension `{id}` has no valid manifest"
            )));
        };
        Ok(manifest.update_source.clone())
    }

    /// Record the version advertised by the update source, keeping it only
    /// when it is newer than the installed version. Returns the recorded
    /// newer version, or `None` when no update is available.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError::NotFound`] for an unknown identifier and
    /// [`ExtensionError::Validation`] when the manifest is unreadable.
    pub fn record_update_available(
        &mut self,
        id: &ExtensionId,
        advertised: Option<Version>,
    ) -> Result<Option<Version>, ExtensionError> {
        let Some(extension) = self.extensions.get(id) else {
            return Err(ExtensionError::NotFound(id.clone()));
        };
        let Some(current) = extension
            .manifest
            .as_ref()
            .map(|manifest| manifest.version.clone())
        else {
            return Err(ExtensionError::Validation(format!(
                "extension `{id}` has no valid manifest"
            )));
        };
        let available = advertised.filter(|version| *version > current);
        if let Some(extension) = self.extensions.get_mut(id) {
            extension.update_available.clone_from(&available);
        }
        Ok(available)
    }

    /// Ask the update source for a newer version. Updates the reported
    /// `update_available` and returns the newer version when one exists.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError::NotFound`] for an unknown identifier,
    /// [`ExtensionError::Validation`] when the manifest is unreadable, or
    /// [`ExtensionError::Unavailable`] when the update source fails.
    pub async fn check_update(
        &mut self,
        id: &ExtensionId,
    ) -> Result<Option<Version>, ExtensionError> {
        let advertised = match self.update_source(id)? {
            Some(source) => self
                .ports
                .update_source
                .latest_update(&source)
                .await?
                .map(|update| update.version),
            None => None,
        };
        self.record_update_available(id, advertised)
    }

    /// Replace an installed extension with a newer archive, keeping its
    /// settings, load order, and enabled state.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError::NotFound`] for an unknown identifier,
    /// [`ExtensionError::Validation`] when the archive belongs to another
    /// identifier or is not newer, or an archive/installation error.
    pub fn update(
        &mut self,
        id: &ExtensionId,
        archive: &[u8],
        checksum: Option<&str>,
    ) -> Result<(), ExtensionError> {
        let Some(existing) = self.extensions.get(id).cloned() else {
            return Err(ExtensionError::NotFound(id.clone()));
        };
        let Some(current) = existing
            .manifest
            .as_ref()
            .map(|manifest| manifest.version.clone())
        else {
            return Err(ExtensionError::Validation(format!(
                "extension `{id}` has no valid manifest"
            )));
        };
        let parsed = archive::read_archive(archive, checksum, &self.config.limits)?;
        if parsed.manifest.id != *id {
            return Err(ExtensionError::Validation(format!(
                "archive identifier `{}` does not match extension `{id}`",
                parsed.manifest.id
            )));
        }
        if parsed.manifest.version <= current {
            return Err(ExtensionError::Validation(format!(
                "update version `{}` must be newer than installed `{current}`",
                parsed.manifest.version
            )));
        }
        self.install_files(id, &parsed.files)?;
        let record = self.installed_record(id, parsed, Some(&existing), true);
        self.extensions.insert(id.clone(), record);
        self.loaded.retain(|loaded| loaded != id);
        self.ports.registration_hook.unregister(id);
        self.persist()
    }

    /// Remove an installed extension directory, its persisted state, and its
    /// registered extension points.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError::NotFound`] when the extension is unknown or
    /// [`ExtensionError::Io`] when files or state cannot be removed.
    pub fn uninstall(&mut self, id: &ExtensionId) -> Result<(), ExtensionError> {
        let directory = self.extension_dir(id);
        let known = self.extensions.remove(id).is_some();
        if !known && !directory.exists() {
            return Err(ExtensionError::NotFound(id.clone()));
        }
        if directory.exists() {
            fs::remove_dir_all(&directory).map_err(|error| {
                ExtensionError::Io(format!("remove `{}`: {error}", directory.display()))
            })?;
        }
        self.loaded.retain(|loaded| loaded != id);
        self.persist()?;
        self.ports.registration_hook.unregister(id);
        Ok(())
    }

    /// Assign load orders `0..n` in the given order.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError::NotFound`] for an unknown identifier or
    /// [`ExtensionError::Validation`] for a duplicate.
    pub fn reorder(&mut self, ordered: &[ExtensionId]) -> Result<(), ExtensionError> {
        let mut seen = BTreeSet::new();
        for id in ordered {
            if !seen.insert(id) {
                return Err(ExtensionError::Validation(format!(
                    "duplicate identifier `{id}` in load order"
                )));
            }
            if !self.extensions.contains_key(id) {
                return Err(ExtensionError::NotFound(id.clone()));
            }
        }
        for (index, id) in ordered.iter().enumerate() {
            let order = i64::try_from(index)
                .map_err(|_| ExtensionError::Validation("load order overflow".into()))?;
            if let Some(extension) = self.extensions.get_mut(id) {
                extension.load_order = order;
            }
        }
        self.persist()
    }

    /// Set one extension's load order.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError::NotFound`] for an unknown identifier.
    pub fn set_load_order(&mut self, id: &ExtensionId, order: i64) -> Result<(), ExtensionError> {
        let Some(extension) = self.extensions.get_mut(id) else {
            return Err(ExtensionError::NotFound(id.clone()));
        };
        extension.load_order = order;
        self.persist()
    }

    fn start_one(&mut self, id: &ExtensionId, report: &mut LoadReport) {
        let Some(extension) = self.extensions.get(id).cloned() else {
            return;
        };
        let Some(manifest) = extension.manifest.clone() else {
            return;
        };
        if let Some(message) =
            manifest.incompatibility(&self.config.panel_version, &self.config.api_version)
        {
            self.fail(
                id,
                ExtensionStatus::Incompatible {
                    message: message.clone(),
                },
                false,
                report,
            );
            return;
        }
        let directory = self.extension_dir(id);
        let Some(points) = self.resolve_extension_points(id, &directory, &manifest, report) else {
            return;
        };
        let module_bytes = match fs::read(directory.join(&manifest.entrypoint)) {
            Ok(bytes) => bytes,
            Err(error) => {
                let message = format!("read entrypoint `{}`: {error}", manifest.entrypoint);
                self.fail(
                    id,
                    ExtensionStatus::Errored {
                        message: message.clone(),
                    },
                    false,
                    report,
                );
                return;
            }
        };
        let storage = if manifest.capabilities.storage {
            let path = directory.join("storage");
            if let Err(error) = fs::create_dir_all(&path) {
                let message = format!("create storage `{}`: {error}", path.display());
                self.fail(
                    id,
                    ExtensionStatus::Errored {
                        message: message.clone(),
                    },
                    false,
                    report,
                );
                return;
            }
            Some(path)
        } else {
            None
        };
        let result = self.sandbox.execute(&ExecutionInput {
            module_bytes: &module_bytes,
            extension_id: id,
            capabilities: &manifest.capabilities,
            storage_dir: storage.as_deref(),
            settings: &extension.settings,
            extra_env: &[],
            http_client: self.ports.http_client.clone(),
            development_mode: self.config.development_mode,
        });
        match result {
            Ok(output) => {
                if let Some(record) = self.extensions.get_mut(id) {
                    record.status = ExtensionStatus::Enabled;
                }
                self.loaded.push(id.clone());
                self.ports.registration_hook.register(id, &points);
                report.loaded.push(LoadedExtension {
                    id: id.clone(),
                    stdout: output.stdout,
                    stderr: output.stderr,
                });
            }
            Err(error) => {
                let (status, crashed) = match &error {
                    ExtensionError::Runtime(message) => (
                        ExtensionStatus::Crashed {
                            message: message.clone(),
                        },
                        true,
                    ),
                    other => (
                        ExtensionStatus::Errored {
                            message: other.to_string(),
                        },
                        false,
                    ),
                };
                self.fail(id, status, crashed, report);
            }
        }
    }

    /// Execute a schedule task action in an enabled extension's sandbox.
    ///
    /// The extension sees the action and payload in the
    /// `LEAF_TASK_ACTION` and `LEAF_TASK_PAYLOAD` environment variables.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError::SafeMode`] in safe mode,
    /// [`ExtensionError::NotFound`] for an unknown extension,
    /// [`ExtensionError::Validation`] when the extension is not enabled, and
    /// [`ExtensionError::Runtime`] when the sandbox fails.
    pub fn execute_task(
        &mut self,
        id: &ExtensionId,
        action: &str,
        payload: &str,
    ) -> Result<ExecutionOutput, ExtensionError> {
        self.invoke(
            id,
            &[
                ("LEAF_TASK_ACTION".to_owned(), action.to_owned()),
                ("LEAF_TASK_PAYLOAD".to_owned(), payload.to_owned()),
            ],
        )
    }

    /// Execute a background task in an enabled extension's sandbox.
    ///
    /// The extension sees the task name in the `LEAF_BACKGROUND_TASK`
    /// environment variable.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError::SafeMode`] in safe mode,
    /// [`ExtensionError::NotFound`] for an unknown extension,
    /// [`ExtensionError::Validation`] when the extension is not enabled, and
    /// [`ExtensionError::Runtime`] when the sandbox fails.
    pub fn execute_background_task(
        &mut self,
        id: &ExtensionId,
        name: &str,
    ) -> Result<ExecutionOutput, ExtensionError> {
        self.invoke(id, &[("LEAF_BACKGROUND_TASK".to_owned(), name.to_owned())])
    }

    fn invoke(
        &mut self,
        id: &ExtensionId,
        extra_env: &[(String, String)],
    ) -> Result<ExecutionOutput, ExtensionError> {
        if self.config.safe_mode {
            return Err(ExtensionError::SafeMode);
        }
        let Some(extension) = self.extensions.get(id).cloned() else {
            return Err(ExtensionError::NotFound(id.clone()));
        };
        if !extension.enabled {
            return Err(ExtensionError::Validation(format!(
                "extension `{id}` is not enabled"
            )));
        }
        let Some(manifest) = extension.manifest.clone() else {
            return Err(ExtensionError::Validation(format!(
                "extension `{id}` has no valid manifest"
            )));
        };
        let directory = self.extension_dir(id);
        let module_bytes = fs::read(directory.join(&manifest.entrypoint)).map_err(|error| {
            ExtensionError::Io(format!(
                "read entrypoint `{}`: {error}",
                manifest.entrypoint
            ))
        })?;
        let storage = if manifest.capabilities.storage {
            let path = directory.join("storage");
            fs::create_dir_all(&path).map_err(|error| {
                ExtensionError::Io(format!("create storage `{}`: {error}", path.display()))
            })?;
            Some(path)
        } else {
            None
        };
        self.sandbox.execute(&ExecutionInput {
            module_bytes: &module_bytes,
            extension_id: id,
            capabilities: &manifest.capabilities,
            storage_dir: storage.as_deref(),
            settings: &extension.settings,
            extra_env,
            http_client: self.ports.http_client.clone(),
            development_mode: self.config.development_mode,
        })
    }

    fn resolve_extension_points(
        &mut self,
        id: &ExtensionId,
        directory: &Path,
        manifest: &Manifest,
        report: &mut LoadReport,
    ) -> Option<ResolvedExtensionPoints> {
        match resolve_points(directory, &manifest.extension_points) {
            Ok(points) => Some(points),
            Err(error) => {
                self.fail(
                    id,
                    ExtensionStatus::Errored {
                        message: error.to_string(),
                    },
                    false,
                    report,
                );
                None
            }
        }
    }

    fn fail(
        &mut self,
        id: &ExtensionId,
        status: ExtensionStatus,
        crashed: bool,
        report: &mut LoadReport,
    ) {
        let message = status.message().unwrap_or("extension failed").to_owned();
        if let Some(record) = self.extensions.get_mut(id) {
            record.enabled = false;
            record.status = status;
        }
        self.loaded.retain(|loaded| loaded != id);
        self.ports.registration_hook.unregister(id);
        if let Err(error) = self.persist() {
            tracing::error!(%id, %error, "cannot persist extension failure");
        }
        report.errors.push(LoadError {
            id: id.clone(),
            message,
            crashed,
        });
    }

    fn installed_record(
        &self,
        id: &ExtensionId,
        parsed: ParsedArchive,
        existing: Option<&Extension>,
        preserve_enabled: bool,
    ) -> Extension {
        let directory = self.extension_dir(id);
        let readme = state::read_readme(&directory, self.config.limits.max_readme_bytes);
        let load_order = existing.map_or(parsed.manifest.load_order, |record| record.load_order);
        let settings =
            state::effective_settings(&parsed.manifest, existing.map(|record| &record.settings));
        let incompatible = parsed
            .manifest
            .incompatibility(&self.config.panel_version, &self.config.api_version);
        let previously_enabled = preserve_enabled && existing.is_some_and(|record| record.enabled);
        let enabled = previously_enabled && incompatible.is_none() && !self.config.safe_mode;
        let status = if let Some(message) = incompatible {
            ExtensionStatus::Incompatible { message }
        } else if enabled {
            ExtensionStatus::Enabled
        } else {
            ExtensionStatus::Disabled
        };
        Extension {
            id: id.clone(),
            manifest: Some(parsed.manifest),
            status,
            enabled,
            load_order,
            settings,
            readme,
            update_available: None,
        }
    }

    fn install_files(
        &self,
        id: &ExtensionId,
        files: &[(String, Vec<u8>)],
    ) -> Result<(), ExtensionError> {
        let root = &self.config.extensions_dir;
        let staging_root = root.join(".staging");
        fs::create_dir_all(&staging_root).map_err(|error| {
            ExtensionError::Io(format!(
                "create staging directory `{}`: {error}",
                staging_root.display()
            ))
        })?;
        let staging = staging_root.join(Uuid::new_v4().to_string());
        fs::create_dir_all(&staging).map_err(|error| {
            ExtensionError::Io(format!("create `{}`: {error}", staging.display()))
        })?;
        if let Err(error) = archive::extract_files(files, &staging) {
            let _ = fs::remove_dir_all(&staging);
            return Err(error);
        }

        let final_dir = root.join(id.as_str());
        let backup = staging_root.join(format!("{id}-backup-{}", Uuid::new_v4()));
        let had_existing = final_dir.exists();
        if had_existing && let Err(error) = fs::rename(&final_dir, &backup) {
            let _ = fs::remove_dir_all(&staging);
            return Err(ExtensionError::Io(format!(
                "stage existing `{}`: {error}",
                final_dir.display()
            )));
        }
        if let Err(error) = fs::rename(&staging, &final_dir) {
            if had_existing {
                let _ = fs::rename(&backup, &final_dir);
            }
            let _ = fs::remove_dir_all(&staging);
            return Err(ExtensionError::Io(format!(
                "install extension `{id}`: {error}"
            )));
        }
        if had_existing {
            let old_storage = backup.join("storage");
            let new_storage = final_dir.join("storage");
            if old_storage.is_dir() && !new_storage.exists() {
                let _ = fs::rename(&old_storage, &new_storage);
            }
            let _ = fs::remove_dir_all(&backup);
        }
        Ok(())
    }

    fn extension_dir(&self, id: &ExtensionId) -> PathBuf {
        self.config.extensions_dir.join(id.as_str())
    }

    fn persist(&self) -> Result<(), ExtensionError> {
        let snapshot = state::snapshot_state(&self.extensions);
        state::save_state(&self.config.extensions_dir, &snapshot)
    }
}

fn resolve_points(
    directory: &Path,
    declared: &ExtensionPoints,
) -> Result<ResolvedExtensionPoints, ExtensionError> {
    let mut packs = Vec::with_capacity(declared.language_packs.len());
    for decl in &declared.language_packs {
        let path = directory.join(&decl.path);
        let bytes = fs::read(&path).map_err(|error| {
            ExtensionError::Validation(format!("language pack `{}`: {error}", decl.path))
        })?;
        let keys: BTreeMap<String, String> = serde_json::from_slice(&bytes).map_err(|error| {
            ExtensionError::Validation(format!("language pack `{}`: {error}", decl.path))
        })?;
        packs.push(LanguagePack {
            locale: decl.locale.clone(),
            keys,
        });
    }
    let resolved = declared.clone().resolve(packs);
    resolved
        .validate()
        .map_err(|error| ExtensionError::Validation(error.to_string()))?;
    Ok(resolved)
}
