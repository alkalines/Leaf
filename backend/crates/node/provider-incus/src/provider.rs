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

type PoolCache = Arc<Mutex<Option<(Instant, Vec<agent_core::status::PoolSnapshot>)>>>;
/// The provider that hosts containers and virtual machines on Incus.
#[derive(Clone)]
pub struct IncusProvider {
    api: Arc<IncusApi>,
    vnc_host: String,
    fetcher: Arc<dyn UrlFetcher>,
    transfers: Arc<Mutex<BTreeMap<String, ActiveTransfer>>>,
    cpu_samples: Arc<Mutex<BTreeMap<String, (u64, Instant)>>>,
    pool_cache: PoolCache,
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
            pool_cache: Arc::new(Mutex::new(None)),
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

    /// The cached pool snapshot and when it was read, when one is held.
    pub(crate) fn cached_pools(&self) -> Option<(Instant, Vec<agent_core::status::PoolSnapshot>)> {
        self.pool_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Replace the cached pool snapshot.
    pub(crate) fn store_pools(&self, at: Instant, pools: Vec<agent_core::status::PoolSnapshot>) {
        *self
            .pool_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((at, pools));
    }
}

/// Turn a client failure into the domain's vocabulary.
pub(crate) fn domain_error(error: &IncusError) -> DomainError {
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
        IncusStatus::Starting => InstanceState::Starting,
        IncusStatus::Running => InstanceState::Running,
        IncusStatus::Stopping => InstanceState::Stopping,
        IncusStatus::Stopped => InstanceState::Stopped,
        IncusStatus::Error => InstanceState::Error,
        IncusStatus::Deleting => InstanceState::Deleting,
    }
}

/// The CPU load between two cumulative Incus readings, as a percentage of one
/// core. The first reading has no previous sample and reports zero.
#[allow(
    clippy::cast_precision_loss,
    reason = "nanosecond counters become a percentage where f64 precision is enough"
)]
fn cpu_percent(previous: Option<(u64, Instant)>, current_ns: u64, now: Instant) -> f64 {
    let Some((previous_ns, previous_at)) = previous else {
        return 0.0;
    };
    if current_ns < previous_ns {
        return 0.0;
    }
    let elapsed_ns = now.duration_since(previous_at).as_nanos() as f64;
    if elapsed_ns <= 0.0 {
        return 0.0;
    }
    let used_ns = (current_ns - previous_ns) as f64;

    (used_ns / elapsed_ns) * 100.0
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
                pool: spec.pool().unwrap_or("leaf").to_owned(),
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
            .get(&name)
            .await
            .map_err(|error| domain_error(&error))?;
        let state = self
            .api
            .state(&name)
            .await
            .map_err(|error| domain_error(&error))?;
        let now = Instant::now();
        let previous = self
            .cpu_samples
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(name, (state.cpu_usage_ns, now));

        Ok(InstanceStats {
            provider_id: id.as_str().to_owned(),
            cpu_percent: cpu_percent(previous, state.cpu_usage_ns, now),
            memory_used_mb: state.memory_usage_bytes / (1024 * 1024),
            memory_limit_mb: instance.memory_limit_mb,
            disk_used_bytes: state.disk_usage_bytes,
            rx_bytes: state.rx_bytes,
            tx_bytes: state.tx_bytes,
            guest_ip: state.guest_ip,
        })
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
        assert_eq!(state_of(IncusStatus::Starting), InstanceState::Starting);
        assert_eq!(state_of(IncusStatus::Running), InstanceState::Running);
        assert_eq!(state_of(IncusStatus::Stopping), InstanceState::Stopping);
        assert_eq!(state_of(IncusStatus::Stopped), InstanceState::Stopped);
        assert_eq!(state_of(IncusStatus::Error), InstanceState::Error);
        assert_eq!(state_of(IncusStatus::Deleting), InstanceState::Deleting);
    }

    #[test]
    fn an_instance_name_carries_the_panels_prefix() {
        assert_eq!(IncusProvider::name_of(&ExternalId::new("b1")), "leaf-b1");
    }

    #[test]
    fn cpu_usage_is_the_delta_over_wall_time_as_one_core() {
        let start = Instant::now();
        let now = start + std::time::Duration::from_secs(1);

        assert_eq!(cpu_percent(None, 1_000_000_000, now), 0.0);
        assert!(
            (cpu_percent(Some((0, start)), 500_000_000, now) - 50.0).abs() < f64::EPSILON,
            "half a core over one second is 50 percent"
        );
        assert!(
            (cpu_percent(Some((0, start)), 2_000_000_000, now) - 200.0).abs() < f64::EPSILON,
            "two cores over one second is 200 percent of one core"
        );
        assert_eq!(
            cpu_percent(Some((1_000, start)), 500, now),
            0.0,
            "a counter reset reports zero instead of a negative load"
        );
    }
}
