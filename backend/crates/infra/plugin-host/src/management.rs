//! Adapter from the extension host to the domain extension host port.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use domain_extensions::{
    ExtensionCategory, ExtensionCompatibility, ExtensionExecutor, ExtensionHostPort,
    ExtensionHubClient, ExtensionHubConfig, ExtensionManifestSummary, ExtensionPointRegistry,
    ExtensionSettingsForm, ExtensionSummary, HubExtension, HubQuery,
};
use leaf_kernel::error::DomainError;
use semver::Version;

use crate::error::ExtensionError;
use crate::host::{ExtensionHost, HostConfig};
use crate::hub::{ExtensionHub, HttpExtensionHubClient};
use crate::manifest::{ExtensionId, validate_http_url};
use crate::ports::{HostPorts, RegistryRegistrationHook};
use crate::status::{Extension, LoadReport};
use crate::updates::{HttpExtensionArchiveFetcher, HttpExtensionUpdateSource};

/// State guarded together so a configuration change can reopen the host.
struct HostState {
    config: HostConfig,
    host: ExtensionHost,
}

/// The extension host behind the panel's extension management port.
pub struct ExtensionHostAdapter {
    state: Mutex<HostState>,
    ports: HostPorts,
    registry: Arc<ExtensionPointRegistry>,
    hub_client: Arc<dyn ExtensionHubClient>,
}

impl ExtensionHostAdapter {
    /// Open the host over `config`, load every enabled extension, and
    /// register their contributions in `registry`.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError`] when the extensions directory cannot be
    /// created or the WASI engine cannot start.
    pub fn open(
        config: HostConfig,
        registry: Arc<ExtensionPointRegistry>,
    ) -> Result<Self, ExtensionError> {
        let ports = HostPorts {
            update_source: Arc::new(HttpExtensionUpdateSource::new()),
            archive_fetcher: Arc::new(HttpExtensionArchiveFetcher::new()),
            registration_hook: Arc::new(RegistryRegistrationHook::new(Arc::clone(&registry))),
            ..HostPorts::default()
        };
        Self::open_with_ports(config, ports, registry)
    }

    /// Open the host with explicit external services.
    ///
    /// # Errors
    ///
    /// Returns [`ExtensionError`] when the extensions directory cannot be
    /// created or the WASI engine cannot start.
    pub fn open_with_ports(
        config: HostConfig,
        ports: HostPorts,
        registry: Arc<ExtensionPointRegistry>,
    ) -> Result<Self, ExtensionError> {
        let mut host = ExtensionHost::open(config.clone(), ports.clone())?;
        start_and_log(&mut host);
        Ok(Self {
            state: Mutex::new(HostState { config, host }),
            ports,
            registry,
            hub_client: Arc::new(HttpExtensionHubClient::new()),
        })
    }

    /// Replace the hub transport, used by tests with a fake client.
    #[must_use]
    pub fn with_hub_client(mut self, client: Arc<dyn ExtensionHubClient>) -> Self {
        self.hub_client = client;
        self
    }

    fn lock(&self) -> MutexGuard<'_, HostState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn hub(&self, config: &ExtensionHubConfig) -> ExtensionHub {
        ExtensionHub::new(
            config.base_url.clone(),
            config.username.clone(),
            config.token.clone(),
            Arc::clone(&self.hub_client),
        )
    }
}

#[async_trait]
impl ExtensionHostPort for ExtensionHostAdapter {
    fn list(
        &self,
        category: Option<ExtensionCategory>,
    ) -> Result<Vec<ExtensionSummary>, DomainError> {
        let guard = self.lock();
        let extensions = match category {
            Some(category) => guard.host.list_by_category(category),
            None => guard.host.list(),
        };
        Ok(extensions.iter().map(extension_summary).collect())
    }

    fn get(&self, id: &str) -> Result<ExtensionSummary, DomainError> {
        let id = parse_id(id)?;
        let guard = self.lock();
        summary_for(&guard.host, &id)
    }

    fn import_archive(
        &self,
        archive: Vec<u8>,
        checksum: Option<String>,
    ) -> Result<ExtensionSummary, DomainError> {
        let mut guard = self.lock();
        let id = guard.host.import_archive(&archive, checksum.as_deref())?;
        start_and_log(&mut guard.host);
        summary_for(&guard.host, &id)
    }

    async fn install_from_url(
        &self,
        url: &str,
        checksum: Option<String>,
    ) -> Result<ExtensionSummary, DomainError> {
        validate_http_url(url)?;
        let fetched = self.ports.archive_fetcher.fetch(url).await?;
        let mut guard = self.lock();
        let id = guard
            .host
            .import_archive(&fetched.bytes, checksum.as_deref())?;
        start_and_log(&mut guard.host);
        summary_for(&guard.host, &id)
    }

    fn enable(&self, id: &str) -> Result<ExtensionSummary, DomainError> {
        let id = parse_id(id)?;
        let mut guard = self.lock();
        guard.host.enable(&id)?;
        start_and_log(&mut guard.host);
        summary_for(&guard.host, &id)
    }

    fn disable(&self, id: &str) -> Result<ExtensionSummary, DomainError> {
        let id = parse_id(id)?;
        let mut guard = self.lock();
        guard.host.disable(&id)?;
        summary_for(&guard.host, &id)
    }

    fn update(
        &self,
        id: &str,
        archive: Vec<u8>,
        checksum: Option<String>,
    ) -> Result<ExtensionSummary, DomainError> {
        let id = parse_id(id)?;
        let mut guard = self.lock();
        guard.host.update(&id, &archive, checksum.as_deref())?;
        start_and_log(&mut guard.host);
        summary_for(&guard.host, &id)
    }

    fn uninstall(&self, id: &str) -> Result<(), DomainError> {
        let id = parse_id(id)?;
        let mut guard = self.lock();
        guard.host.uninstall(&id)?;
        Ok(())
    }

    fn reorder(&self, ids: &[String]) -> Result<(), DomainError> {
        let parsed = ids
            .iter()
            .map(|id| parse_id(id))
            .collect::<Result<Vec<_>, _>>()?;
        let mut guard = self.lock();
        guard.host.reorder(&parsed)?;
        Ok(())
    }

    fn settings_form(&self, id: &str) -> Result<ExtensionSettingsForm, DomainError> {
        let id = parse_id(id)?;
        let guard = self.lock();
        guard.host.settings_form(&id).map_err(DomainError::from)
    }

    fn save_settings(
        &self,
        id: &str,
        values: BTreeMap<String, String>,
    ) -> Result<ExtensionSettingsForm, DomainError> {
        let id = parse_id(id)?;
        let mut guard = self.lock();
        guard.host.save_settings(&id, values)?;
        start_and_log(&mut guard.host);
        guard.host.settings_form(&id).map_err(DomainError::from)
    }

    async fn check_updates(&self) -> Result<Vec<ExtensionSummary>, DomainError> {
        let entries: Vec<(ExtensionId, Option<String>)> = {
            let guard = self.lock();
            guard
                .host
                .list()
                .into_iter()
                .filter_map(|extension| {
                    let manifest = extension.manifest.as_ref()?;
                    Some((extension.id, manifest.update_source.clone()))
                })
                .collect()
        };
        for (id, source) in entries {
            let advertised = match source {
                Some(source) => match self.ports.update_source.latest_update(&source).await {
                    Ok(update) => update.map(|update| update.version),
                    Err(error) => {
                        tracing::warn!(
                            extension = %id,
                            %error,
                            "cannot check extension update source"
                        );
                        continue;
                    }
                },
                None => None,
            };
            let mut guard = self.lock();
            if let Err(error) = guard.host.record_update_available(&id, advertised) {
                tracing::warn!(extension = %id, %error, "cannot record extension update");
            }
        }
        let guard = self.lock();
        Ok(guard.host.list().iter().map(extension_summary).collect())
    }

    async fn check_update(&self, id: &str) -> Result<ExtensionSummary, DomainError> {
        let id = parse_id(id)?;
        let source = {
            let guard = self.lock();
            guard.host.update_source(&id)?
        };
        let advertised = match source {
            Some(source) => self
                .ports
                .update_source
                .latest_update(&source)
                .await?
                .map(|update| update.version),
            None => None,
        };
        let mut guard = self.lock();
        guard.host.record_update_available(&id, advertised)?;
        summary_for(&guard.host, &id)
    }

    async fn update_from_source(&self, id: &str) -> Result<ExtensionSummary, DomainError> {
        let id = parse_id(id)?;
        let (source, current) = {
            let guard = self.lock();
            let source = guard.host.update_source(&id)?;
            let current = guard
                .host
                .get(&id)
                .and_then(|extension| extension.manifest.as_ref())
                .map(|manifest| manifest.version.clone())
                .ok_or_else(|| {
                    DomainError::validation(
                        "extension",
                        format!("extension `{id}` has no valid manifest"),
                    )
                })?;
            (source, current)
        };
        let Some(source) = source else {
            return Err(DomainError::validation(
                "update_source",
                format!("extension `{id}` declares no update source"),
            ));
        };
        let update = self
            .ports
            .update_source
            .latest_update(&source)
            .await?
            .ok_or_else(|| {
                DomainError::validation("update_source", "the update source advertises no update")
            })?;
        if update.version <= current {
            return Err(DomainError::validation(
                "update_source",
                format!(
                    "advertised version `{}` is not newer than installed `{current}`",
                    update.version
                ),
            ));
        }
        validate_http_url(&update.archive_url)?;
        let fetched = self
            .ports
            .archive_fetcher
            .fetch(&update.archive_url)
            .await?;
        let checksum = update.checksum.or(fetched.checksum);
        let mut guard = self.lock();
        guard
            .host
            .update(&id, &fetched.bytes, checksum.as_deref())?;
        start_and_log(&mut guard.host);
        summary_for(&guard.host, &id)
    }
    async fn browse_hub(
        &self,
        config: &ExtensionHubConfig,
        query: &HubQuery,
    ) -> Result<Vec<HubExtension>, DomainError> {
        self.hub(config)
            .browse(query)
            .await
            .map_err(DomainError::from)
    }

    async fn install_from_hub(
        &self,
        config: &ExtensionHubConfig,
        id: &str,
    ) -> Result<ExtensionSummary, DomainError> {
        let id = parse_id(id)?;
        let (archive, checksum) = self.hub(config).fetch_archive(&id).await?;
        let mut guard = self.lock();
        guard.host.import_expected(&id, &archive, Some(&checksum))?;
        start_and_log(&mut guard.host);
        summary_for(&guard.host, &id)
    }

    async fn update_from_hub(
        &self,
        config: &ExtensionHubConfig,
        id: &str,
    ) -> Result<ExtensionSummary, DomainError> {
        let id = parse_id(id)?;
        if self.lock().host.get(&id).is_none() {
            return Err(DomainError::not_found("extension"));
        }
        let (archive, checksum) = self.hub(config).fetch_archive(&id).await?;
        let mut guard = self.lock();
        guard.host.update(&id, &archive, Some(&checksum))?;
        start_and_log(&mut guard.host);
        summary_for(&guard.host, &id)
    }

    fn apply_settings(
        &self,
        safe_mode: bool,
        development_mode: bool,
        import_size_limit_bytes: u64,
    ) -> Result<(), DomainError> {
        let mut guard = self.lock();
        if guard.config.safe_mode == safe_mode
            && guard.config.development_mode == development_mode
            && guard.config.limits.max_archive_bytes == import_size_limit_bytes
        {
            return Ok(());
        }
        let mut config = guard.config.clone();
        config.safe_mode = safe_mode;
        config.development_mode = development_mode;
        config.limits.max_archive_bytes = import_size_limit_bytes;
        for id in self.registry.extensions() {
            self.registry.unregister(&id);
        }
        let mut host = ExtensionHost::open(config.clone(), self.ports.clone())?;
        start_and_log(&mut host);
        guard.config = config;
        guard.host = host;
        Ok(())
    }
}

impl ExtensionExecutor for ExtensionHostAdapter {
    fn execute_task(
        &self,
        extension: &str,
        action: &str,
        payload: &str,
    ) -> Result<(), DomainError> {
        let id = parse_id(extension)?;
        let mut guard = self.lock();
        guard.host.execute_task(&id, action, payload)?;
        Ok(())
    }

    fn execute_background_task(&self, extension: &str, name: &str) -> Result<(), DomainError> {
        let id = parse_id(extension)?;
        let mut guard = self.lock();
        guard.host.execute_background_task(&id, name)?;
        Ok(())
    }
}

impl ExtensionCompatibility for ExtensionHostAdapter {
    fn incompatible_enabled_extensions(
        &self,
        target_version: &str,
    ) -> Result<Vec<String>, DomainError> {
        let target = Version::parse(target_version).map_err(|error| {
            DomainError::validation(
                "version",
                format!("invalid target version `{target_version}`: {error}"),
            )
        })?;
        let guard = self.lock();
        Ok(guard.host.incompatible_enabled(&target))
    }
}

fn parse_id(raw: &str) -> Result<ExtensionId, DomainError> {
    ExtensionId::parse(raw).map_err(DomainError::from)
}

fn summary_for(host: &ExtensionHost, id: &ExtensionId) -> Result<ExtensionSummary, DomainError> {
    host.get(id)
        .map(extension_summary)
        .ok_or_else(|| DomainError::not_found("extension"))
}

fn extension_summary(extension: &Extension) -> ExtensionSummary {
    ExtensionSummary {
        id: extension.id.to_string(),
        manifest: extension
            .manifest
            .as_ref()
            .map(|manifest| ExtensionManifestSummary {
                name: manifest.name.clone(),
                author: manifest.author.clone(),
                version: manifest.version.clone(),
                description: manifest.description.clone(),
                category: manifest.category,
                panels: manifest.panels.clone(),
                update_source: manifest.update_source.clone(),
            }),
        status: extension.status.clone(),
        enabled: extension.enabled,
        load_order: extension.load_order,
        settings: extension.settings.clone(),
        readme: extension.readme.clone(),
        update_available: extension.update_available.clone(),
    }
}

fn start_and_log(host: &mut ExtensionHost) {
    let report = host.start();
    log_report(&report);
}

fn log_report(report: &LoadReport) {
    for loaded in &report.loaded {
        tracing::info!(extension = %loaded.id, "extension loaded");
    }
    for error in &report.errors {
        tracing::warn!(
            extension = %error.id,
            message = %error.message,
            crashed = error.crashed,
            "extension failed to load"
        );
    }
}
