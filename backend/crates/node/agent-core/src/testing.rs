//! Test doubles for the provider port.
//!
//! `FakeProvider` is what the registry and the service layer test against;
//! `MockProvider` (behind the `mock` feature) is the real development backend.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use futures::stream;
use leaf_kernel::error::DomainError;
use tokio::sync::mpsc;

use crate::capabilities::{CapabilityOperation, ProviderDeclaration};
use crate::kind::InstanceKind;
use crate::provider::{
    ConsoleInput, ConsoleSession, ExternalId, InstanceProvider, PowerAction, ProgressSink,
};
use crate::spec::InstanceSpec;
use crate::state::InstanceState;
use crate::stats::InstanceStats;

/// A provider that serves the kinds it was built with and remembers instances in
/// memory. It exists so registry and service tests need no real backend.
#[derive(Debug)]
pub struct FakeProvider {
    kinds: Vec<InstanceKind>,
    instances: Mutex<BTreeMap<ExternalId, (InstanceState, InstanceSpec)>>,
    status_calls: AtomicUsize,
}

impl FakeProvider {
    /// A provider serving exactly these kinds.
    #[must_use]
    pub fn serving(kinds: &[InstanceKind]) -> Self {
        Self {
            kinds: kinds.to_vec(),
            instances: Mutex::new(BTreeMap::new()),
            status_calls: AtomicUsize::new(0),
        }
    }

    /// The capability operations the fake declares: every operation the base
    /// provider trait serves.
    #[must_use]
    pub fn declaration(&self) -> ProviderDeclaration {
        ProviderDeclaration::new(self.kinds(), &CapabilityOperation::base_operations())
    }

    /// How many times `status` was called, so ownership tests can prove a
    /// foreign provider was never probed.
    #[must_use]
    pub fn status_calls(&self) -> usize {
        self.status_calls.load(Ordering::SeqCst)
    }

    fn lock(
        &self,
    ) -> std::sync::MutexGuard<'_, BTreeMap<ExternalId, (InstanceState, InstanceSpec)>> {
        self.instances
            .lock()
            .expect("no test panics while holding it")
    }
}

#[async_trait]
impl InstanceProvider for FakeProvider {
    fn kinds(&self) -> &[InstanceKind] {
        &self.kinds
    }

    fn declared_operations(&self) -> Vec<CapabilityOperation> {
        CapabilityOperation::base_operations().to_vec()
    }

    async fn create(
        &self,
        spec: InstanceSpec,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError> {
        if !self.kinds.contains(&spec.kind()) {
            return Err(DomainError::validation(
                "kind",
                format!("no provider serves {}", spec.kind()),
            ));
        }

        progress.step("creating", Some(50)).await;
        let id = ExternalId::new(format!("fake-{}-{}", spec.kind(), self.lock().len()));
        self.lock()
            .insert(id.clone(), (InstanceState::Running, spec));
        progress.succeeded(&id).await;

        Ok(id)
    }

    async fn delete(&self, id: &ExternalId) -> Result<(), DomainError> {
        self.lock()
            .remove(id)
            .map(|_| ())
            .ok_or_else(|| DomainError::not_found("instance"))
    }

    async fn power(&self, id: &ExternalId, action: PowerAction) -> Result<(), DomainError> {
        let mut instances = self.lock();
        let (state, _) = instances
            .get_mut(id)
            .ok_or_else(|| DomainError::not_found("instance"))?;

        match (action, *state) {
            (PowerAction::Start | PowerAction::Restart, _) => *state = InstanceState::Running,
            (PowerAction::Stop | PowerAction::ForceStop, InstanceState::Running) => {
                *state = InstanceState::Stopped;
            }
            (PowerAction::Stop | PowerAction::ForceStop, other) => {
                return Err(DomainError::conflict(format!(
                    "a {other} instance cannot stop"
                )));
            }
        }

        Ok(())
    }

    async fn status(&self, id: &ExternalId) -> Result<InstanceState, DomainError> {
        self.status_calls.fetch_add(1, Ordering::SeqCst);
        self.lock()
            .get(id)
            .map(|(state, _)| *state)
            .ok_or_else(|| DomainError::not_found("instance"))
    }

    async fn stats(&self, id: &ExternalId) -> Result<InstanceStats, DomainError> {
        let instances = self.lock();
        let (_, spec) = instances
            .get(id)
            .ok_or_else(|| DomainError::not_found("instance"))?;

        Ok(InstanceStats {
            provider_id: id.as_str().to_owned(),
            cpu_percent: 0.0,
            memory_used_mb: spec.memory_mb() / 2,
            memory_limit_mb: spec.memory_mb(),
            disk_used_bytes: spec.disk_gb() / 2 * 1024 * 1024 * 1024,
            rx_bytes: 0,
            tx_bytes: 0,
            guest_ip: None,
        })
    }

    async fn console(&self, id: &ExternalId) -> Result<ConsoleSession, DomainError> {
        if !self.lock().contains_key(id) {
            return Err(DomainError::not_found("instance"));
        }

        let (input_tx, mut input_rx) = mpsc::channel::<ConsoleInput>(8);
        let (output_tx, output_rx) = mpsc::channel::<Vec<u8>>(8);

        tokio::spawn(async move {
            while let Some(message) = input_rx.recv().await {
                if let ConsoleInput::Data(bytes) = message
                    && output_tx.send(bytes).await.is_err()
                {
                    break;
                }
            }
        });

        Ok(ConsoleSession {
            output: Box::pin(stream::unfold(output_rx, |mut rx| async move {
                rx.recv().await.map(|bytes| (bytes, rx))
            })),
            input: input_tx,
        })
    }
}

impl crate::media::MediaProvider for FakeProvider {}
impl crate::storage::StorageProvider for FakeProvider {}
impl crate::lifecycle::LifecycleProvider for FakeProvider {}
impl crate::network::NetworkProvider for FakeProvider {}
impl crate::console::ConsoleProvider for FakeProvider {}
impl crate::files::FileProvider for FakeProvider {}
impl crate::backups::BackupProvider for FakeProvider {}
impl crate::passthrough::PassthroughProvider for FakeProvider {}
impl crate::exec::ExecProvider for FakeProvider {}
impl crate::transfer::TransferProvider for FakeProvider {}

/// A provider built from one shared handle, for tests that need to inspect it
/// after the registry took ownership.
#[must_use]
pub fn fake_provider(kinds: &[InstanceKind]) -> Arc<FakeProvider> {
    Arc::new(FakeProvider::serving(kinds))
}
