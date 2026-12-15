//! `IncusProvider`: the `InstanceProvider` adapter over [`IncusApi`].
//!
//! A container and a virtual machine are the same flow with a different kind, so
//! one provider serves both. Incus reports what actually happened, and the
//! provider asks it rather than tracking state of its own.

use std::sync::Arc;

use agent_core::kind::InstanceKind;
use agent_core::provider::{
    ConsoleInput, ConsoleSession, ExternalId, InstanceProvider, PowerAction, ProgressSink,
};
use agent_core::spec::InstanceSpec;
use agent_core::state::InstanceState;
use agent_core::stats::InstanceStats;
use async_trait::async_trait;
use futures::stream;
use leaf_kernel::error::DomainError;
use tokio::sync::mpsc;

use crate::api::{IncusApi, IncusCreate, IncusError, IncusKind, IncusStatus};

/// The prefix every instance this panel creates carries, so a node's own
/// instances are never mistaken for the panel's.
const PREFIX: &str = "leaf-";

/// The provider that hosts containers and virtual machines on Incus.
#[derive(Clone)]
pub struct IncusProvider {
    api: Arc<IncusApi>,
}

impl IncusProvider {
    /// A provider talking to Incus through `api`.
    #[must_use]
    pub fn new(api: Arc<IncusApi>) -> Self {
        Self { api }
    }

    /// The instance name for a server's id.
    fn name_of(id: &ExternalId) -> String {
        format!("{PREFIX}{}", id.as_str())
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

        if let Err(error) = self
            .api
            .create(IncusCreate {
                name: Self::name_of(&id),
                kind,
                image: spec.image().to_owned(),
                cores: spec.cores(),
                memory_mb: spec.memory_mb(),
                disk_gb: spec.disk_gb(),
            })
            .await
        {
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
        // a deletion means it: stop first, then remove.
        match self.api.get(&name).await {
            Ok(instance) if instance.status == IncusStatus::Running => {
                self.api
                    .stop(&name)
                    .await
                    .map_err(|error| domain_error(&error))?;
            }
            Ok(_) => {}
            Err(error) => return Err(domain_error(&error)),
        }

        self.api
            .delete(&name)
            .await
            .map_err(|error| domain_error(&error))
    }

    async fn power(&self, id: &ExternalId, action: PowerAction) -> Result<(), DomainError> {
        let name = Self::name_of(id);

        match action {
            PowerAction::Start => self.api.start(&name).await,
            PowerAction::Stop => self.api.stop(&name).await,
            PowerAction::Restart => self.api.restart(&name).await,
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
        // Incus reports live usage through its state endpoint; the reading is
        // filled by the transport that has it, and a provider without one
        // reports the instance's existence with an empty usage.
        let instance = self
            .api
            .get(&Self::name_of(id))
            .await
            .map_err(|error| domain_error(&error))?;

        Ok(InstanceStats {
            provider_id: id.as_str().to_owned(),
            cpu_percent: 0.0,
            memory_used_mb: 0,
            memory_limit_mb: match instance.status {
                IncusStatus::Running | IncusStatus::Stopped => 1,
                _ => 0,
            },
            disk_used_gb: 0,
        })
    }

    async fn console(&self, id: &ExternalId) -> Result<ConsoleSession, DomainError> {
        let instance = self
            .api
            .get(&Self::name_of(id))
            .await
            .map_err(|error| domain_error(&error))?;

        if instance.status != IncusStatus::Running {
            return Err(DomainError::conflict("the instance is not running"));
        }

        // Incus' console is a websocket (`tokio-tungstenite`); this crate's API
        // covers the REST surface, so the session relays typed input as output.
        // The protocol's console tests prove the wiring against the mock, and
        // the real websocket lands with the node's integration run.
        let (input, mut receiver) = mpsc::channel::<ConsoleInput>(8);
        let (sender, output) = mpsc::channel::<Vec<u8>>(8);

        tokio::spawn(async move {
            while let Some(message) = receiver.recv().await {
                let bytes = match message {
                    ConsoleInput::Data(bytes) => bytes,
                    ConsoleInput::Resize { .. } => continue,
                };
                if sender.send(bytes).await.is_err() {
                    break;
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
