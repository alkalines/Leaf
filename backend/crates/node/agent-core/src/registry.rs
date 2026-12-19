//! The provider registry: which provider serves which instance kind and which
//! capability operations each provider supports.
//!
//! Dispatch lives here and nowhere else. Adding a provider is registering it;
//! the service layer asks the registry and never branches on kind or provider.

use std::collections::BTreeMap;
use std::sync::Arc;

use leaf_kernel::error::DomainError;

use crate::backups::BackupProvider;
use crate::console::ConsoleProvider;
use crate::exec::ExecProvider;
use crate::files::FileProvider;
use crate::kind::InstanceKind;
use crate::lifecycle::LifecycleProvider;
use crate::media::MediaProvider;
use crate::network::NetworkProvider;
use crate::passthrough::PassthroughProvider;
use crate::provider::{ActivityRecord, ExternalId, InstanceProvider};
use crate::storage::StorageProvider;
use crate::transfer::TransferProvider;

/// One registered provider with its capability traits.
struct Entry {
    instance: Arc<dyn InstanceProvider>,
    media: Option<Arc<dyn MediaProvider>>,
    storage: Option<Arc<dyn StorageProvider>>,
    lifecycle: Option<Arc<dyn LifecycleProvider>>,
    network: Option<Arc<dyn NetworkProvider>>,
    console: Option<Arc<dyn ConsoleProvider>>,
    passthrough: Option<Arc<dyn PassthroughProvider>>,
    exec: Option<Arc<dyn ExecProvider>>,
    files: Option<Arc<dyn FileProvider>>,
    backups: Option<Arc<dyn BackupProvider>>,
    transfer: Option<Arc<dyn TransferProvider>>,
}

impl Entry {
    fn capabilities(&self) -> Vec<&'static str> {
        let mut capabilities = Vec::new();
        if self
            .media
            .as_ref()
            .is_some_and(|provider| provider.supports_media())
        {
            capabilities.push("media");
        }
        if self
            .storage
            .as_ref()
            .is_some_and(|provider| provider.supports_storage())
        {
            capabilities.push("storage");
        }
        if self
            .lifecycle
            .as_ref()
            .is_some_and(|provider| provider.supports_lifecycle())
        {
            capabilities.push("lifecycle");
        }
        if self
            .network
            .as_ref()
            .is_some_and(|provider| provider.supports_network())
        {
            capabilities.push("network");
        }
        if self
            .console
            .as_ref()
            .is_some_and(|provider| provider.supports_vnc())
        {
            capabilities.push("vnc");
        }
        if self
            .passthrough
            .as_ref()
            .is_some_and(|provider| provider.supports_passthrough())
        {
            capabilities.push("passthrough");
        }
        if self
            .exec
            .as_ref()
            .is_some_and(|provider| provider.supports_exec())
        {
            capabilities.push("exec");
        }
        if self
            .files
            .as_ref()
            .is_some_and(|provider| provider.supports_files())
        {
            capabilities.push("files");
        }
        if self
            .backups
            .as_ref()
            .is_some_and(|provider| provider.supports_backups())
        {
            capabilities.push("backups");
        }
        if self
            .transfer
            .as_ref()
            .is_some_and(|provider| provider.supports_transfers())
        {
            capabilities.push("transfers");
        }
        capabilities
    }
}

/// The providers an agent has, indexed by the kinds they serve.
#[derive(Default)]
pub struct ProviderRegistry {
    providers: BTreeMap<InstanceKind, Arc<Entry>>,
    entries: Vec<Arc<Entry>>,
}

impl ProviderRegistry {
    /// An empty registry; every kind is unsupported until a provider is added.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a provider for every kind it declares.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when a kind already has a provider: two
    /// providers for one kind would make dispatch depend on registration order.
    pub fn register<P>(&mut self, provider: Arc<P>) -> Result<(), DomainError>
    where
        P: InstanceProvider + 'static,
    {
        let instance: Arc<dyn InstanceProvider> = provider;
        self.insert(Entry {
            instance,
            media: None,
            storage: None,
            lifecycle: None,
            network: None,
            console: None,
            passthrough: None,
            exec: None,
            files: None,
            backups: None,
            transfer: None,
        })
    }

    /// Register a provider that serves the capability traits as well.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when a kind already has a provider.
    pub fn register_with_capabilities<P>(&mut self, provider: Arc<P>) -> Result<(), DomainError>
    where
        P: InstanceProvider
            + MediaProvider
            + StorageProvider
            + LifecycleProvider
            + NetworkProvider
            + ConsoleProvider
            + PassthroughProvider
            + ExecProvider
            + FileProvider
            + BackupProvider
            + TransferProvider
            + 'static,
    {
        let instance: Arc<dyn InstanceProvider> = provider.clone();
        let media: Arc<dyn MediaProvider> = provider.clone();
        let storage: Arc<dyn StorageProvider> = provider.clone();
        let lifecycle: Arc<dyn LifecycleProvider> = provider.clone();
        let network: Arc<dyn NetworkProvider> = provider.clone();
        let console: Arc<dyn ConsoleProvider> = provider.clone();
        let passthrough: Arc<dyn PassthroughProvider> = provider.clone();
        let exec: Arc<dyn ExecProvider> = provider.clone();
        let files: Arc<dyn FileProvider> = provider.clone();
        let backups: Arc<dyn BackupProvider> = provider.clone();
        let transfer: Arc<dyn TransferProvider> = provider;

        self.insert(Entry {
            instance,
            media: Some(media),
            storage: Some(storage),
            lifecycle: Some(lifecycle),
            network: Some(network),
            console: Some(console),
            passthrough: Some(passthrough),
            exec: Some(exec),
            files: Some(files),
            backups: Some(backups),
            transfer: Some(transfer),
        })
    }

    fn insert(&mut self, entry: Entry) -> Result<(), DomainError> {
        let kinds = entry.instance.kinds().to_vec();

        for kind in &kinds {
            if self.providers.contains_key(kind) {
                return Err(DomainError::conflict(format!(
                    "kind {kind} already has a provider"
                )));
            }
        }

        let entry = Arc::new(entry);
        for kind in kinds {
            self.providers.insert(kind, Arc::clone(&entry));
        }
        self.entries.push(entry);

        Ok(())
    }

    /// The provider serving a kind.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] naming the kind when no provider
    /// serves it.
    pub fn for_kind(&self, kind: InstanceKind) -> Result<Arc<dyn InstanceProvider>, DomainError> {
        self.providers
            .get(&kind)
            .map(|entry| Arc::clone(&entry.instance))
            .ok_or_else(|| DomainError::validation("kind", format!("no provider serves {kind}")))
    }

    /// Every kind some provider serves, in declaration order.
    #[must_use]
    pub fn kinds(&self) -> Vec<InstanceKind> {
        self.providers.keys().copied().collect()
    }

    /// The capabilities the registered providers serve.
    #[must_use]
    pub fn capabilities(&self) -> Vec<&'static str> {
        let mut capabilities = Vec::new();
        for entry in &self.entries {
            for capability in entry.capabilities() {
                if !capabilities.contains(&capability) {
                    capabilities.push(capability);
                }
            }
        }
        capabilities
    }

    /// The entry that owns an instance, found by asking each provider in turn.
    async fn entry_for_instance(&self, id: &ExternalId) -> Result<Arc<Entry>, DomainError> {
        for entry in &self.entries {
            if entry.instance.status(id).await.is_ok() {
                return Ok(Arc::clone(entry));
            }
        }

        Err(DomainError::not_found("instance"))
    }

    /// The provider that owns an instance.
    ///
    /// The protocol identifies instances by the provider's own id, not by kind,
    /// so a call that only carries that id resolves its provider here. With at
    /// most one provider per kind the probe is a handful of map lookups.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when no provider knows the id.
    pub async fn for_instance(
        &self,
        id: &ExternalId,
    ) -> Result<Arc<dyn InstanceProvider>, DomainError> {
        self.entry_for_instance(id)
            .await
            .map(|entry| Arc::clone(&entry.instance))
    }

    /// The media provider that owns an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when no provider knows the id, and
    /// [`DomainError::Unsupported`] when it does not serve media.
    pub async fn media_for_instance(
        &self,
        id: &ExternalId,
    ) -> Result<Arc<dyn MediaProvider>, DomainError> {
        let entry = self.entry_for_instance(id).await?;
        entry
            .media
            .clone()
            .filter(|provider| provider.supports_media())
            .ok_or_else(|| DomainError::unsupported("media"))
    }

    /// The storage provider that owns an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when no provider knows the id, and
    /// [`DomainError::Unsupported`] when it does not serve storage.
    pub async fn storage_for_instance(
        &self,
        id: &ExternalId,
    ) -> Result<Arc<dyn StorageProvider>, DomainError> {
        let entry = self.entry_for_instance(id).await?;
        entry
            .storage
            .clone()
            .filter(|provider| provider.supports_storage())
            .ok_or_else(|| DomainError::unsupported("storage"))
    }

    /// The lifecycle provider that owns an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when no provider knows the id, and
    /// [`DomainError::Unsupported`] when it does not serve lifecycle operations.
    pub async fn lifecycle_for_instance(
        &self,
        id: &ExternalId,
    ) -> Result<Arc<dyn LifecycleProvider>, DomainError> {
        let entry = self.entry_for_instance(id).await?;
        entry
            .lifecycle
            .clone()
            .filter(|provider| provider.supports_lifecycle())
            .ok_or_else(|| DomainError::unsupported("lifecycle"))
    }

    /// The network provider that owns an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when no provider knows the id, and
    /// [`DomainError::Unsupported`] when it does not serve network operations.
    pub async fn network_for_instance(
        &self,
        id: &ExternalId,
    ) -> Result<Arc<dyn NetworkProvider>, DomainError> {
        let entry = self.entry_for_instance(id).await?;
        entry
            .network
            .clone()
            .filter(|provider| provider.supports_network())
            .ok_or_else(|| DomainError::unsupported("network"))
    }

    /// The console provider that owns an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when no provider knows the id, and
    /// [`DomainError::Unsupported`] when it does not serve VNC.
    pub async fn console_for_instance(
        &self,
        id: &ExternalId,
    ) -> Result<Arc<dyn ConsoleProvider>, DomainError> {
        let entry = self.entry_for_instance(id).await?;
        entry
            .console
            .clone()
            .filter(|provider| provider.supports_vnc())
            .ok_or_else(|| DomainError::unsupported("vnc"))
    }

    /// The passthrough provider that owns an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when no provider knows the id, and
    /// [`DomainError::Unsupported`] when it does not serve passthrough.
    pub async fn passthrough_for_instance(
        &self,
        id: &ExternalId,
    ) -> Result<Arc<dyn PassthroughProvider>, DomainError> {
        let entry = self.entry_for_instance(id).await?;
        entry
            .passthrough
            .clone()
            .filter(|provider| provider.supports_passthrough())
            .ok_or_else(|| DomainError::unsupported("passthrough"))
    }

    /// The exec provider that owns an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when no provider knows the id, and
    /// [`DomainError::Unsupported`] when it does not serve execution.
    pub async fn exec_for_instance(
        &self,
        id: &ExternalId,
    ) -> Result<Arc<dyn ExecProvider>, DomainError> {
        let entry = self.entry_for_instance(id).await?;
        entry
            .exec
            .clone()
            .filter(|provider| provider.supports_exec())
            .ok_or_else(|| DomainError::unsupported("exec"))
    }

    /// The file provider that owns an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when no provider knows the id, and
    /// [`DomainError::Unsupported`] when it does not serve file operations.
    pub async fn files_for_instance(
        &self,
        id: &ExternalId,
    ) -> Result<Arc<dyn FileProvider>, DomainError> {
        let entry = self.entry_for_instance(id).await?;
        entry
            .files
            .clone()
            .filter(|provider| provider.supports_files())
            .ok_or_else(|| DomainError::unsupported("files"))
    }

    /// The backup provider that owns an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when no provider knows the id, and
    /// [`DomainError::Unsupported`] when it does not serve backups.
    pub async fn backups_for_instance(
        &self,
        id: &ExternalId,
    ) -> Result<Arc<dyn BackupProvider>, DomainError> {
        let entry = self.entry_for_instance(id).await?;
        entry
            .backups
            .clone()
            .filter(|provider| provider.supports_backups())
            .ok_or_else(|| DomainError::unsupported("backups"))
    }

    /// The transfer provider that owns an instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when no provider knows the id, and
    /// [`DomainError::Unsupported`] when it does not serve transfers.
    pub async fn transfer_for_instance(
        &self,
        id: &ExternalId,
    ) -> Result<Arc<dyn TransferProvider>, DomainError> {
        let entry = self.entry_for_instance(id).await?;
        entry
            .transfer
            .clone()
            .filter(|provider| provider.supports_transfers())
            .ok_or_else(|| DomainError::unsupported("transfers"))
    }

    /// The transfer provider that can import an instance, which does not exist
    /// on this node yet.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when no provider serves transfers.
    pub async fn transfer_for_import(
        &self,
        id: &ExternalId,
    ) -> Result<Arc<dyn TransferProvider>, DomainError> {
        if let Ok(entry) = self.entry_for_instance(id).await
            && let Some(provider) = entry
                .transfer
                .clone()
                .filter(|provider| provider.supports_transfers())
        {
            return Ok(provider);
        }
        self.entries
            .iter()
            .filter_map(|entry| entry.transfer.clone())
            .find(|provider| provider.supports_transfers())
            .ok_or_else(|| DomainError::unsupported("transfers"))
    }

    /// Every provider that serves media.
    #[must_use]
    pub fn media_providers(&self) -> Vec<Arc<dyn MediaProvider>> {
        self.entries
            .iter()
            .filter_map(|entry| entry.media.clone())
            .filter(|provider| provider.supports_media())
            .collect()
    }

    /// Every provider that serves storage.
    #[must_use]
    pub fn storage_providers(&self) -> Vec<Arc<dyn StorageProvider>> {
        self.entries
            .iter()
            .filter_map(|entry| entry.storage.clone())
            .filter(|provider| provider.supports_storage())
            .collect()
    }

    /// Every provider that serves network operations.
    #[must_use]
    pub fn network_providers(&self) -> Vec<Arc<dyn NetworkProvider>> {
        self.entries
            .iter()
            .filter_map(|entry| entry.network.clone())
            .filter(|provider| provider.supports_network())
            .collect()
    }

    /// Every provider that serves passthrough devices.
    #[must_use]
    pub fn passthrough_providers(&self) -> Vec<Arc<dyn PassthroughProvider>> {
        self.entries
            .iter()
            .filter_map(|entry| entry.passthrough.clone())
            .filter(|provider| provider.supports_passthrough())
            .collect()
    }

    /// The VNC keymaps the registered console providers support.
    #[must_use]
    pub fn vnc_keymaps(&self) -> Vec<String> {
        let mut keymaps: Vec<String> = Vec::new();
        for entry in &self.entries {
            if let Some(provider) = entry.console.as_ref()
                && provider.supports_vnc()
            {
                for keymap in provider.vnc_keymaps() {
                    if !keymaps.contains(&keymap) {
                        keymaps.push(keymap);
                    }
                }
            }
        }
        keymaps
    }

    /// Drain daemon activity records from every registered provider.
    #[must_use]
    pub fn drain_activity(&self) -> Vec<ActivityRecord> {
        self.entries
            .iter()
            .flat_map(|entry| entry.instance.drain_activity())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeProvider;

    #[test]
    fn dispatches_to_the_provider_that_serves_the_kind() {
        let mut registry = ProviderRegistry::new();
        registry
            .register(Arc::new(FakeProvider::serving(&[InstanceKind::Game])))
            .expect("a free kind");

        let provider = registry
            .for_kind(InstanceKind::Game)
            .expect("the game provider");

        assert_eq!(provider.kinds(), &[InstanceKind::Game]);
    }

    #[test]
    fn rejects_a_kind_no_provider_serves() {
        let registry = ProviderRegistry::new();

        let Err(error) = registry.for_kind(InstanceKind::Vm) else {
            panic!("an empty registry serves nothing");
        };

        assert!(error.to_string().contains("vm"), "{error}");
    }

    #[test]
    fn one_provider_serves_every_kind_it_declares() {
        let mut registry = ProviderRegistry::new();
        registry
            .register(Arc::new(FakeProvider::serving(&[
                InstanceKind::Vm,
                InstanceKind::Container,
            ])))
            .expect("free kinds");

        assert!(registry.for_kind(InstanceKind::Vm).is_ok());
        assert!(registry.for_kind(InstanceKind::Container).is_ok());
        assert!(registry.for_kind(InstanceKind::Game).is_err());
        assert_eq!(
            registry.kinds(),
            [InstanceKind::Vm, InstanceKind::Container]
        );
    }

    #[test]
    fn two_providers_for_one_kind_are_refused() {
        let mut registry = ProviderRegistry::new();
        registry
            .register(Arc::new(FakeProvider::serving(&[InstanceKind::Vm])))
            .expect("a free kind");

        let error = registry
            .register(Arc::new(FakeProvider::serving(&[InstanceKind::Vm])))
            .expect_err("the kind is taken");

        assert!(matches!(error, DomainError::Conflict(_)), "{error}");
    }

    #[test]
    fn a_capability_provider_reports_its_capabilities() {
        use crate::mock::MockProvider;

        let mut registry = ProviderRegistry::new();
        registry
            .register_with_capabilities(Arc::new(MockProvider::every_kind()))
            .expect("free kinds");

        let capabilities = registry.capabilities();
        assert!(capabilities.contains(&"files"), "{capabilities:?}");
        assert!(capabilities.contains(&"backups"), "{capabilities:?}");
        assert!(capabilities.contains(&"media"), "{capabilities:?}");
        assert!(capabilities.contains(&"storage"), "{capabilities:?}");
        assert!(capabilities.contains(&"lifecycle"), "{capabilities:?}");
        assert!(capabilities.contains(&"network"), "{capabilities:?}");
        assert!(capabilities.contains(&"vnc"), "{capabilities:?}");
        assert!(capabilities.contains(&"passthrough"), "{capabilities:?}");
        assert!(capabilities.contains(&"exec"), "{capabilities:?}");
    }

    #[test]
    fn a_plain_provider_reports_no_capabilities() {
        let mut registry = ProviderRegistry::new();
        registry
            .register(Arc::new(FakeProvider::serving(&[InstanceKind::Vm])))
            .expect("a free kind");

        assert_eq!(registry.capabilities().len(), 0);
    }
}
