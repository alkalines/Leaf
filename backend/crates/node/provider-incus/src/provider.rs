//! `IncusProvider`: the `InstanceProvider` adapter over [`IncusApi`].
//!
//! A container and a virtual machine are the same flow with a different kind, so
//! one provider serves both. Incus reports what actually happened, and the
//! provider asks it rather than tracking state of its own.

use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use agent_core::kind::InstanceKind;
use agent_core::provider::{
    ConsoleInput, ConsoleSession, ExternalId, InstanceProvider, PowerAction, ProgressSink,
};
use agent_core::spec::InstanceSpec;
use agent_core::state::InstanceState;
use agent_core::stats::InstanceStats;
use async_trait::async_trait;
use futures::{StreamExt, stream};
use leaf_kernel::error::DomainError;
use tokio::sync::mpsc;

use crate::api::{IncusApi, IncusCreate, IncusError, IncusKind, IncusStatus};
use crate::files::{HttpFetcher, UrlFetcher};
use agent_core::firewall::{PrivateNetwork, instance_network_name};

/// The prefix every instance this panel creates carries, so a node's own
/// instances are never mistaken for the panel's.
const PREFIX: &str = "leaf-";

/// One transfer the provider is running for an instance.
#[derive(Clone)]
pub(crate) struct ActiveTransfer {
    /// What the transfer is doing and what state it has staged.
    pub(crate) kind: TransferKind,
    /// Set when the panel asks for cancellation.
    pub(crate) cancelled: Arc<AtomicBool>,
}

/// The staged state of one active transfer.
#[derive(Clone)]
pub(crate) enum TransferKind {
    /// An export with its temporary backup name.
    Export {
        /// The temporary backup name.
        backup: String,
    },
    /// An import with its Incus operation, once Incus reported it.
    Import {
        /// The operation id to cancel, once Incus reported it.
        operation: Option<String>,
    },
}

/// The provider that hosts containers and virtual machines on Incus.
#[derive(Clone)]
pub struct IncusProvider {
    api: Arc<IncusApi>,
    vnc_host: String,
    fetcher: Arc<dyn UrlFetcher>,
    transfers: Arc<Mutex<BTreeMap<String, ActiveTransfer>>>,
    cpu_samples: Arc<Mutex<BTreeMap<String, (u64, Instant)>>>,
}

impl IncusProvider {
    /// A provider talking to Incus through `api`. The VNC websocket host is
    /// loopback until [`Self::with_vnc_host`] names the node's address.
    #[must_use]
    pub fn new(api: Arc<IncusApi>) -> Self {
        Self {
            api,
            vnc_host: "127.0.0.1".to_owned(),
            fetcher: Arc::new(HttpFetcher),
            transfers: Arc::new(Mutex::new(BTreeMap::new())),
            cpu_samples: Arc::new(Mutex::new(BTreeMap::new())),
        }
    }

    /// The active transfer state for an instance, when one is running.
    pub(crate) fn transfers(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, ActiveTransfer>> {
        self.transfers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Replace the HTTP client used to pull remote files into an instance.
    #[must_use]
    pub fn with_url_fetcher(mut self, fetcher: Arc<dyn UrlFetcher>) -> Self {
        self.fetcher = fetcher;
        self
    }

    /// Advertise `host` as the VNC websocket host the panel connects to.
    #[must_use]
    pub fn with_vnc_host(mut self, host: String) -> Self {
        self.vnc_host = host;
        self
    }

    /// The VNC websocket host the panel connects to.
    pub(crate) fn vnc_host(&self) -> &str {
        &self.vnc_host
    }

    /// The HTTP client used to pull remote files into an instance.
    pub(crate) fn fetcher(&self) -> &Arc<dyn UrlFetcher> {
        &self.fetcher
    }

    /// Start a stopped instance so exec-based guest changes can run.
    pub(crate) async fn ensure_running(&self, instance: &str) -> Result<(), DomainError> {
        let current = self
            .api()
            .request("GET", &format!("/instances/{instance}"), None)
            .await
            .map_err(|error| domain_error(&error))?;
        if current
            .pointer("/metadata/status")
            .and_then(serde_json::Value::as_str)
            == Some("Running")
        {
            return Ok(());
        }
        self.api()
            .request(
                "PUT",
                &format!("/instances/{instance}/state"),
                Some(serde_json::json!({ "action": "start" })),
            )
            .await
            .map_err(|error| domain_error(&error))
            .map(|_| ())
    }

    /// The instance name for a server's id.
    pub(crate) fn name_of(id: &ExternalId) -> String {
        format!("{PREFIX}{}", id.as_str())
    }

    /// The API behind this provider.
    pub(crate) fn api(&self) -> &IncusApi {
        &self.api
    }
}

/// Turn a client failure into the domain's vocabulary.
fn domain_error(error: &IncusError) -> DomainError {
    match error {
        IncusError::Refused { status, .. } if *status == 404 => DomainError::not_found("instance"),
        IncusError::Refused { status, detail } if *status == 409 => {
            DomainError::conflict(detail.clone())
        }
        IncusError::Refused { detail, .. } | IncusError::Transport(detail) => {
            DomainError::unavailable(detail.clone())
        }
    }
}

/// The agent's state for an Incus status.
fn state_of(status: IncusStatus) -> InstanceState {
    match status {
        IncusStatus::Creating => InstanceState::Provisioning,
        IncusStatus::Running => InstanceState::Running,
        IncusStatus::Stopped => InstanceState::Stopped,
        IncusStatus::Error => InstanceState::Error,
        IncusStatus::Deleting => InstanceState::Deleting,
    }
}

#[async_trait]
impl InstanceProvider for IncusProvider {
    fn kinds(&self) -> &[InstanceKind] {
        &[InstanceKind::Container, InstanceKind::Vm]
    }

    async fn create(
        &self,
        spec: InstanceSpec,
        mut progress: Box<dyn ProgressSink>,
    ) -> Result<ExternalId, DomainError> {
        let kind = match spec.kind() {
            InstanceKind::Container => IncusKind::Container,
            InstanceKind::Vm => IncusKind::VirtualMachine,
            other @ InstanceKind::Game => {
                return Err(DomainError::validation(
                    "kind",
                    format!("incus does not serve {other}"),
                ));
            }
        };

        // The panel names the id in the spec's extras; without one the provider
        // mints it and the panel adopts what the create reports.
        let id = spec.extras().get("id").cloned().map_or_else(
            || ExternalId::new(uuid::Uuid::now_v7().to_string()),
            ExternalId::new,
        );

        progress.step("creating the instance", Some(10)).await;

        let private = match PrivateNetwork::for_instance(spec.kind(), id.as_str()) {
            Ok(private) => private,
            Err(error) => {
                progress.failed(&error).await;
                return Err(error);
            }
        };
        let network = match instance_network_name(id.as_str()) {
            Ok(network) => network,
            Err(error) => {
                progress.failed(&error).await;
                return Err(error);
            }
        };
        if let Err(error) = self
            .api
            .ensure_network(
                &network,
                private.gateway(),
                private.address(),
                private.v6_gateway(),
                private.v6_address(),
            )
            .await
        {
            let error = domain_error(&error);
            progress.failed(&error).await;
            return Err(error);
        }

        if let Err(error) = self
            .api
            .create(IncusCreate {
                name: Self::name_of(&id),
                kind,
                image: spec.image().to_owned(),
                cores: spec.cores(),
                memory_mb: spec.memory_mb(),
                disk_gb: spec.disk_gb(),
                network: Some(network.clone()),
            })
            .await
        {
            let _ = self.api.delete_network(&network).await;
            let error = domain_error(&error);
            progress.failed(&error).await;

            return Err(error);
        }

        progress.step("starting the instance", Some(80)).await;

        if let Err(error) = self.api.start(&Self::name_of(&id)).await {
            let error = domain_error(&error);
            progress.failed(&error).await;

            return Err(error);
        }

        progress.succeeded(&id).await;

        Ok(id)
    }

    async fn delete(&self, id: &ExternalId) -> Result<(), DomainError> {
        let name = Self::name_of(id);

        // Incus refuses to delete a running instance, and a caller that asks for
        // a deletion means it: stop first, then remove. An instance that is
        // already gone is reconciled rather than treated as a failure.
        match self.api.get(&name).await {
            Ok(instance) if instance.status == IncusStatus::Running => {
                // A graceful stop waits for the guest to answer ACPI, which a
                // VM without a guest agent never does; a delete means delete.
                self.api
                    .force_stop(&name)
                    .await
                    .map_err(|error| domain_error(&error))?;
            }
            Ok(_) | Err(IncusError::Refused { status: 404, .. }) => {}
            Err(error) => return Err(domain_error(&error)),
        }

        match self.api.delete(&name).await {
            Ok(()) | Err(IncusError::Refused { status: 404, .. }) => {}
            Err(error) => return Err(domain_error(&error)),
        }
        let network = instance_network_name(id.as_str())?;
        match self.api.delete_network(&network).await {
            Ok(()) | Err(IncusError::Refused { status: 404, .. }) => Ok(()),
            Err(error) => Err(domain_error(&error)),
        }
    }

    async fn power(&self, id: &ExternalId, action: PowerAction) -> Result<(), DomainError> {
        let name = Self::name_of(id);

        match action {
            PowerAction::Start => self.api.start(&name).await,
            PowerAction::Stop => self.api.stop(&name).await,
            PowerAction::Restart => self.api.restart(&name).await,
            PowerAction::ForceStop => self
                .api
                .request(
                    "PUT",
                    &format!("/instances/{name}/state"),
                    Some(serde_json::json!({ "action": "stop", "force": true })),
                )
                .await
                .map(|_| ()),
        }
        .map_err(|error| domain_error(&error))
    }

    async fn status(&self, id: &ExternalId) -> Result<InstanceState, DomainError> {
        let instance = self
            .api
            .get(&Self::name_of(id))
            .await
            .map_err(|error| domain_error(&error))?;

        Ok(state_of(instance.status))
    }

    async fn stats(&self, id: &ExternalId) -> Result<InstanceStats, DomainError> {
        let name = Self::name_of(id);
        let instance = self
            .api
            .request("GET", &format!("/instances/{name}"), None)
            .await
            .map_err(|error| domain_error(&error))?;
        let state = self
            .api
            .request("GET", &format!("/instances/{name}/state"), None)
            .await
            .map_err(|error| domain_error(&error))?;

        let cpu_percent = match crate::stats::cpu_usage(&state) {
            Some(usage) => {
                let now = Instant::now();
                let mut samples = self
                    .cpu_samples
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let previous = samples.insert(name, (usage, now));
                previous.map_or(0.0, |(previous_usage, previous_at)| {
                    crate::stats::cpu_percent((previous_usage, previous_at), usage, now)
                })
            }
            None => 0.0,
        };

        Ok(crate::stats::build_stats(
            id.as_str(),
            &instance,
            &state,
            cpu_percent,
        ))
    }

    async fn console(&self, id: &ExternalId) -> Result<ConsoleSession, DomainError> {
        let name = Self::name_of(id);
        let instance = self
            .api
            .get(&name)
            .await
            .map_err(|error| domain_error(&error))?;

        if instance.status != IncusStatus::Running {
            return Err(DomainError::conflict("the instance is not running"));
        }

        let console = self
            .api
            .console(&name, 80, 24)
            .await
            .map_err(|error| domain_error(&error))?;
        let (input, mut receiver) = mpsc::channel::<ConsoleInput>(16);
        let (sender, output) = mpsc::channel::<Vec<u8>>(32);

        let data_input = console.data.input;
        let control_input = console.control.input;
        let mut data_output = console.data.output;
        let mut control_output = console.control.output;

        tokio::spawn(async move { while control_output.next().await.is_some() {} });
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    message = receiver.recv() => {
                        match message {
                            Some(ConsoleInput::Data(bytes)) => {
                                if data_input.send(bytes).await.is_err() {
                                    break;
                                }
                            }
                            Some(ConsoleInput::Resize { columns, rows }) => {
                                let resize = serde_json::json!({
                                    "command": "window-resize",
                                    "args": {
                                        "width": columns.to_string(),
                                        "height": rows.to_string(),
                                    },
                                });
                                if control_input
                                    .send(resize.to_string().into_bytes())
                                    .await
                                    .is_err()
                                {
                                    break;
                                }
                            }
                            None => break,
                        }
                    }
                    chunk = data_output.next() => {
                        match chunk {
                            Some(bytes) => {
                                if sender.send(bytes).await.is_err() {
                                    break;
                                }
                            }
                            None => break,
                        }
                    }
                }
            }
        });

        Ok(ConsoleSession {
            output: Box::pin(stream::unfold(output, |mut receiver| async move {
                receiver.recv().await.map(|bytes| (bytes, receiver))
            })),
            input,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_incus_status_has_an_agent_state() {
        assert_eq!(state_of(IncusStatus::Creating), InstanceState::Provisioning);
        assert_eq!(state_of(IncusStatus::Running), InstanceState::Running);
        assert_eq!(state_of(IncusStatus::Stopped), InstanceState::Stopped);
        assert_eq!(state_of(IncusStatus::Error), InstanceState::Error);
        assert_eq!(state_of(IncusStatus::Deleting), InstanceState::Deleting);
    }

    #[test]
    fn an_instance_name_carries_the_panels_prefix() {
        assert_eq!(IncusProvider::name_of(&ExternalId::new("b1")), "leaf-b1");
    }
}
