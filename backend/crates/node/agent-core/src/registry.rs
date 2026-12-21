//! The provider registry: which provider serves which instance kind and which
//! capability operations each provider supports.
//!
//! Dispatch lives here and nowhere else. Adding a provider is registering it;
//! the service layer asks the registry and never branches on kind or provider.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use leaf_kernel::error::DomainError;

use crate::backups::BackupProvider;
use crate::capabilities::{CapabilityOperation, ProviderDeclaration};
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

/// One registered provider with its capability traits and declared operations.
pub(crate) struct Entry {
    instance: Arc<dyn InstanceProvider>,
    declared: BTreeSet<CapabilityOperation>,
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
    pub(crate) fn instance(&self) -> Arc<dyn InstanceProvider> {
        Arc::clone(&self.instance)
    }

    /// The capability handler for `operation`, when the declaration and the
    /// registered trait both serve it.
    fn handler<T: ?Sized>(
        &self,
        operation: CapabilityOperation,
        provider: Option<&Arc<T>>,
    ) -> Result<Arc<T>, DomainError> {
        if !self.supports(operation) {
            return Err(DomainError::unsupported(operation.as_str()));
        }
        provider
            .cloned()
            .ok_or_else(|| DomainError::unsupported(operation.as_str()))
    }

    pub(crate) fn media(&self) -> Result<Arc<dyn MediaProvider>, DomainError> {
        self.handler(CapabilityOperation::Media, self.media.as_ref())
    }

    pub(crate) fn storage(&self) -> Result<Arc<dyn StorageProvider>, DomainError> {
        self.handler(CapabilityOperation::Storage, self.storage.as_ref())
    }

    pub(crate) fn lifecycle(&self) -> Result<Arc<dyn LifecycleProvider>, DomainError> {
        self.handler(CapabilityOperation::Lifecycle, self.lifecycle.as_ref())
    }

    pub(crate) fn transfer(&self) -> Result<Arc<dyn TransferProvider>, DomainError> {
        self.handler(CapabilityOperation::Transfers, self.transfer.as_ref())
    }

    pub(crate) fn console(&self) -> Result<Arc<dyn ConsoleProvider>, DomainError> {
        self.handler(CapabilityOperation::Vnc, self.console.as_ref())
    }

    pub(crate) fn network(&self) -> Result<Arc<dyn NetworkProvider>, DomainError> {
        self.handler(CapabilityOperation::Network, self.network.as_ref())
    }

    pub(crate) fn passthrough(&self) -> Result<Arc<dyn PassthroughProvider>, DomainError> {
        self.handler(CapabilityOperation::Passthrough, self.passthrough.as_ref())
    }

    pub(crate) fn exec(&self) -> Result<Arc<dyn ExecProvider>, DomainError> {
        self.handler(CapabilityOperation::Exec, self.exec.as_ref())
    }

    pub(crate) fn files(&self) -> Result<Arc<dyn FileProvider>, DomainError> {
        self.handler(CapabilityOperation::Files, self.files.as_ref())
    }

    pub(crate) fn backups(&self) -> Result<Arc<dyn BackupProvider>, DomainError> {
        self.handler(CapabilityOperation::Backups, self.backups.as_ref())
    }

    /// Whether a registered trait actually handles `operation`.
    fn handler_present(&self, operation: CapabilityOperation) -> bool {
        match operation {
            // The base trait serves these; node-level operations are handled
            // by the node runtime, not a provider trait, so declaring one says
            // the provider's kinds support it.
            CapabilityOperation::InstanceCreate
            | CapabilityOperation::InstanceDelete
            | CapabilityOperation::InstancePower
            | CapabilityOperation::InstanceStatus
            | CapabilityOperation::InstanceStats
            | CapabilityOperation::Console
            | CapabilityOperation::Firewall
            | CapabilityOperation::DynamicMapping
            | CapabilityOperation::SystemInfo
            | CapabilityOperation::Diagnostics => true,
            CapabilityOperation::Vnc => self
                .console
                .as_ref()
                .is_some_and(|provider| provider.supports_vnc()),
            CapabilityOperation::Media => self
                .media
                .as_ref()
                .is_some_and(|provider| provider.supports_media()),
            CapabilityOperation::OsImages => self
                .media
                .as_ref()
                .is_some_and(|provider| provider.supports_os_images()),
            CapabilityOperation::Storage => self
                .storage
                .as_ref()
                .is_some_and(|provider| provider.supports_storage()),
            CapabilityOperation::Lifecycle => self
                .lifecycle
                .as_ref()
                .is_some_and(|provider| provider.supports_lifecycle()),
            CapabilityOperation::Network => self
                .network
                .as_ref()
                .is_some_and(|provider| provider.supports_network()),
            CapabilityOperation::Passthrough => self
                .passthrough
                .as_ref()
                .is_some_and(|provider| provider.supports_passthrough()),
            CapabilityOperation::Exec => self
                .exec
                .as_ref()
                .is_some_and(|provider| provider.supports_exec()),
            CapabilityOperation::Files => self
                .files
                .as_ref()
                .is_some_and(|provider| provider.supports_files()),
            CapabilityOperation::Backups => self
                .backups
                .as_ref()
                .is_some_and(|provider| provider.supports_backups()),
            CapabilityOperation::Transfers => self
                .transfer
                .as_ref()
                .is_some_and(|provider| provider.supports_transfers()),
        }
    }

    /// Whether the provider declares `operation` and a registered handler
    /// serves it.
    pub(crate) fn supports(&self, operation: CapabilityOperation) -> bool {
        self.declared.contains(&operation) && self.handler_present(operation)
    }

    fn capabilities(&self) -> Vec<&'static str> {
        [
            CapabilityOperation::Media,
            CapabilityOperation::Storage,
            CapabilityOperation::Lifecycle,
            CapabilityOperation::Network,
            CapabilityOperation::Vnc,
            CapabilityOperation::Passthrough,
            CapabilityOperation::Exec,
            CapabilityOperation::Files,
            CapabilityOperation::Backups,
            CapabilityOperation::Transfers,
        ]
        .into_iter()
        .filter(|operation| self.supports(*operation))
        .map(|operation| operation.as_str())
        .collect()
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
    /// A plain registration advertises only the operations every
    /// [`InstanceProvider`] serves; capability traits are not attached.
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
            declared: CapabilityOperation::base_operations().into_iter().collect(),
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
    /// The declaration combines the operations its capability traits report as
    /// supported with the operations the provider declares explicitly, so a
    /// provider that only implements the traits keeps its previous capabilities
    /// while a provider with a declaration advertises it too.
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
        let mut operations = supported_operations(provider.as_ref());
        for operation in provider.declared_operations() {
            if !operations.contains(&operation) {
                operations.push(operation);
            }
        }
        let declaration = ProviderDeclaration::new(provider.kinds(), &operations);
        self.register_declared(provider, declaration)
    }

    /// Register a provider with the capability operations it declares.
    ///
    /// The declaration must name the same kinds the provider serves. The
    /// registry intersects it with the handlers the provider implements: a
    /// declared operation without a handler is reported unsupported, and an
    /// implemented operation left out is not advertised and is refused.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when a kind already has a provider, and
    /// [`DomainError::Validation`] when the declaration's kinds differ from the
    /// provider's kinds.
    pub fn register_declared<P>(
        &mut self,
        provider: Arc<P>,
        declaration: ProviderDeclaration,
    ) -> Result<(), DomainError>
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
        let (mut declared_kinds, operations) = declaration.into_parts();
        declared_kinds.sort_unstable();
        let mut provider_kinds = provider.kinds().to_vec();
        provider_kinds.sort_unstable();
        if declared_kinds != provider_kinds {
            return Err(DomainError::validation(
                "kinds",
                "the declaration kinds do not match the provider kinds",
            ));
        }

        let declared: BTreeSet<CapabilityOperation> = operations.into_iter().collect();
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
            declared,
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

    /// The entry that serves a kind, without probing instance ids.
    pub(crate) fn entry_for_kind(&self, kind: InstanceKind) -> Option<Arc<Entry>> {
        self.providers.get(&kind).map(Arc::clone)
    }

    /// Whether the provider serving a kind supports an operation.
    pub(crate) fn supports_instance_operation(
        &self,
        kind: InstanceKind,
        operation: CapabilityOperation,
    ) -> bool {
        self.entry_for_kind(kind)
            .is_some_and(|entry| entry.supports(operation))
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
        entry.media()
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
        entry.storage()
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
        entry.lifecycle()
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
        entry.network()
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
        entry.console()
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
        entry.passthrough()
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
        entry.exec()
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
        entry.files()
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
        entry.backups()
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
        entry.transfer()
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
            && let Ok(provider) = entry.transfer()
        {
            return Ok(provider);
        }
        self.entries
            .iter()
            .find(|entry| entry.supports(CapabilityOperation::Transfers))
            .and_then(|entry| entry.transfer.clone())
            .ok_or_else(|| DomainError::unsupported("transfers"))
    }

    /// Every provider that serves media.
    #[must_use]
    pub fn media_providers(&self) -> Vec<Arc<dyn MediaProvider>> {
        self.entries
            .iter()
            .filter(|entry| entry.supports(CapabilityOperation::Media))
            .filter_map(|entry| entry.media.clone())
            .collect()
    }

    /// Every provider that serves the OS image catalog.
    #[must_use]
    pub fn os_image_providers(&self) -> Vec<Arc<dyn MediaProvider>> {
        self.entries
            .iter()
            .filter(|entry| entry.supports(CapabilityOperation::OsImages))
            .filter_map(|entry| entry.media.clone())
            .collect()
    }

    /// Every provider that serves storage.
    #[must_use]
    pub fn storage_providers(&self) -> Vec<Arc<dyn StorageProvider>> {
        self.entries
            .iter()
            .filter(|entry| entry.supports(CapabilityOperation::Storage))
            .filter_map(|entry| entry.storage.clone())
            .collect()
    }

    /// Every provider that serves network operations.
    #[must_use]
    pub fn network_providers(&self) -> Vec<Arc<dyn NetworkProvider>> {
        self.entries
            .iter()
            .filter(|entry| entry.supports(CapabilityOperation::Network))
            .filter_map(|entry| entry.network.clone())
            .collect()
    }

    /// Every provider that serves passthrough devices.
    #[must_use]
    pub fn passthrough_providers(&self) -> Vec<Arc<dyn PassthroughProvider>> {
        self.entries
            .iter()
            .filter(|entry| entry.supports(CapabilityOperation::Passthrough))
            .filter_map(|entry| entry.passthrough.clone())
            .collect()
    }

    /// The VNC keymaps the registered console providers support.
    #[must_use]
    pub fn vnc_keymaps(&self) -> Vec<String> {
        let mut keymaps: Vec<String> = Vec::new();
        for entry in &self.entries {
            if !entry.supports(CapabilityOperation::Vnc) {
                continue;
            }
            if let Some(provider) = entry.console.as_ref() {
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

/// Every operation the provider's capability traits report as supported, plus
/// the operations every [`InstanceProvider`] serves.
fn supported_operations<P>(provider: &P) -> Vec<CapabilityOperation>
where
    P: MediaProvider
        + StorageProvider
        + LifecycleProvider
        + NetworkProvider
        + ConsoleProvider
        + PassthroughProvider
        + ExecProvider
        + FileProvider
        + BackupProvider
        + TransferProvider,
{
    let mut operations = CapabilityOperation::base_operations().to_vec();
    let candidates = [
        (provider.supports_vnc(), CapabilityOperation::Vnc),
        (provider.supports_media(), CapabilityOperation::Media),
        (provider.supports_os_images(), CapabilityOperation::OsImages),
        (provider.supports_storage(), CapabilityOperation::Storage),
        (
            provider.supports_lifecycle(),
            CapabilityOperation::Lifecycle,
        ),
        (provider.supports_network(), CapabilityOperation::Network),
        (
            provider.supports_passthrough(),
            CapabilityOperation::Passthrough,
        ),
        (provider.supports_exec(), CapabilityOperation::Exec),
        (provider.supports_files(), CapabilityOperation::Files),
        (provider.supports_backups(), CapabilityOperation::Backups),
        (
            provider.supports_transfers(),
            CapabilityOperation::Transfers,
        ),
    ];
    for (supported, operation) in candidates {
        if supported {
            operations.push(operation);
        }
    }
    operations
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

    #[tokio::test]
    async fn a_declaration_is_intersected_with_the_handlers_the_provider_implements() {
        use crate::mock::MockProvider;
        use crate::provider::{RecordingSink, spec};

        let provider = Arc::new(MockProvider::serving(&[InstanceKind::Vm]));
        let id = provider
            .create(spec(InstanceKind::Vm), Box::new(RecordingSink::default()))
            .await
            .expect("created");
        let mut operations = CapabilityOperation::base_operations().to_vec();
        operations.push(CapabilityOperation::Files);
        let declaration = ProviderDeclaration::new(&[InstanceKind::Vm], &operations);
        let mut registry = ProviderRegistry::new();
        registry
            .register_declared(Arc::clone(&provider), declaration)
            .expect("free kind");

        assert!(registry.supports_instance_operation(InstanceKind::Vm, CapabilityOperation::Files));
        assert!(
            !registry.supports_instance_operation(InstanceKind::Vm, CapabilityOperation::Backups)
        );
        assert!(
            !registry.supports_instance_operation(InstanceKind::Vm, CapabilityOperation::Media)
        );
        assert!(registry.files_for_instance(&id).await.is_ok());
        assert!(matches!(
            registry.backups_for_instance(&id).await,
            Err(DomainError::Unsupported(_))
        ));
    }

    #[tokio::test]
    async fn a_declared_operation_without_a_handler_is_unsupported() {
        use crate::provider::{RecordingSink, spec};

        let provider = Arc::new(FakeProvider::serving(&[InstanceKind::Vm]));
        let id = provider
            .create(spec(InstanceKind::Vm), Box::new(RecordingSink::default()))
            .await
            .expect("created");
        let mut operations = CapabilityOperation::base_operations().to_vec();
        operations.push(CapabilityOperation::Files);
        operations.push(CapabilityOperation::Vnc);
        let declaration = ProviderDeclaration::new(&[InstanceKind::Vm], &operations);
        let mut registry = ProviderRegistry::new();
        registry
            .register_declared(Arc::clone(&provider), declaration)
            .expect("free kind");

        assert!(
            !registry.supports_instance_operation(InstanceKind::Vm, CapabilityOperation::Files)
        );
        assert!(!registry.supports_instance_operation(InstanceKind::Vm, CapabilityOperation::Vnc));
        assert!(
            registry
                .supports_instance_operation(InstanceKind::Vm, CapabilityOperation::InstanceCreate)
        );
        assert!(matches!(
            registry.files_for_instance(&id).await,
            Err(DomainError::Unsupported(_))
        ));
    }

    #[test]
    fn register_declared_refuses_a_declaration_with_other_kinds() {
        use crate::mock::MockProvider;

        let mut registry = ProviderRegistry::new();
        let declaration =
            ProviderDeclaration::new(&[InstanceKind::Game], &CapabilityOperation::all());
        let error = registry
            .register_declared(
                Arc::new(MockProvider::serving(&[InstanceKind::Vm])),
                declaration,
            )
            .expect_err("the kinds do not match");

        assert!(
            matches!(error, DomainError::Validation { field: "kinds", .. }),
            "{error}"
        );
    }

    #[test]
    fn two_declared_providers_for_one_kind_are_refused() {
        use crate::mock::MockProvider;

        let first = Arc::new(MockProvider::serving(&[InstanceKind::Vm]));
        let second = Arc::new(MockProvider::serving(&[InstanceKind::Vm]));
        let mut registry = ProviderRegistry::new();
        registry
            .register_declared(Arc::clone(&first), first.declaration())
            .expect("a free kind");

        let error = registry
            .register_declared(Arc::clone(&second), second.declaration())
            .expect_err("the kind is taken");

        assert!(matches!(error, DomainError::Conflict(_)), "{error}");
    }
}
