//! Maps the agent's observed-state model to the node protocol DTOs and holds
//! the tracker a connection streams from.
//!
//! Every conversion lives here so a field change breaks one place and the
//! envelope loop only moves protocol messages.

use std::sync::Arc;

use agent_core::observed_state::{
    AppliedConfigState, AppliedConfigStatus, BootId, FirewallEnforcement, NodeHealth,
    ObservedDelta, ObservedDelta as CoreDelta, ObservedInstance, ObservedState,
};
use agent_core::{CapabilitySnapshot, CapabilityState};
use node_protocol::observed_state::{
    AppliedConfigDto, AppliedConfigStatusDto, CapabilityEntryDto, CapabilityStateKind,
    FirewallEnforcementDto, InstanceKindDto, NodeHealthDto, ObservedDataRootDto, ObservedDeltaDto,
    ObservedInstanceDto, ObservedLifecycleDto, ObservedStateDto, StateDeltaPayload,
    StateSnapshotPayload,
};
use node_protocol::{ControlKind, ControlMessage, ProtocolError};
use tokio::sync::watch;

/// The tracker a service currently streams from.
///
/// Replacing the tracker models a node reboot: every active subscription
/// observes the change and sends a fresh snapshot for the new boot id.
#[derive(Clone)]
pub(crate) struct ObservedStateSource {
    current: Arc<watch::Sender<Arc<agent_core::ObservedStateTracker>>>,
}

impl ObservedStateSource {
    /// Wrap one tracker.
    pub(crate) fn new(tracker: Arc<agent_core::ObservedStateTracker>) -> Self {
        let (current, _) = watch::channel(tracker);
        Self {
            current: Arc::new(current),
        }
    }

    /// The tracker in use right now.
    pub(crate) fn current(&self) -> Arc<agent_core::ObservedStateTracker> {
        let guard = self.current.borrow();
        Arc::clone(&guard)
    }

    /// Replace the tracker, notifying every active subscription.
    #[cfg(test)]
    pub(crate) fn replace(&self, tracker: Arc<agent_core::ObservedStateTracker>) {
        self.current.send_replace(tracker);
    }

    /// Observe tracker replacements.
    pub(crate) fn subscribe(&self) -> watch::Receiver<Arc<agent_core::ObservedStateTracker>> {
        self.current.subscribe()
    }
}

/// Build a full snapshot control message for `tracker`.
pub(crate) fn snapshot_control(
    tracker: &agent_core::ObservedStateTracker,
) -> Result<ControlMessage, ProtocolError> {
    let snapshot = tracker.snapshot();
    snapshot_control_for(tracker.boot_id(), &snapshot)
}

/// Build a full snapshot control message for an already-read snapshot.
pub(crate) fn snapshot_control_for(
    boot_id: &BootId,
    snapshot: &ObservedState,
) -> Result<ControlMessage, ProtocolError> {
    let payload =
        StateSnapshotPayload::new(boot_id.as_str(), snapshot.revision(), state_dto(snapshot)?)?;
    ControlMessage::from_payload(ControlKind::StateSnapshot, &payload)
}

/// Build a delta control message for `delta`.
pub(crate) fn delta_control(
    boot_id: &BootId,
    delta: &ObservedDelta,
) -> Result<ControlMessage, ProtocolError> {
    let payload = StateDeltaPayload::new(boot_id.as_str(), delta_dto(delta)?)?;
    ControlMessage::from_payload(ControlKind::StateDelta, &payload)
}

fn state_dto(state: &ObservedState) -> Result<ObservedStateDto, ProtocolError> {
    let capabilities = capabilities_dto(state.capabilities())?;
    let data_roots = state
        .data_roots()
        .iter()
        .map(data_root_dto)
        .collect::<Result<Vec<_>, _>>()?;
    let applied_config = state.applied_config().map(applied_config_dto).transpose()?;
    let instances = state
        .instances()
        .iter()
        .map(instance_dto)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ObservedStateDto::new(
        health_dto(state.health()),
        state.software_versions().clone(),
        capabilities,
        data_roots,
        firewall_dto(state.firewall()),
        applied_config,
        instances,
    ))
}

fn delta_dto(delta: &CoreDelta) -> Result<ObservedDeltaDto, ProtocolError> {
    match delta {
        ObservedDelta::InstanceUpserted { revision, instance } => {
            Ok(ObservedDeltaDto::InstanceUpserted {
                revision: *revision,
                instance: instance_dto(instance)?,
            })
        }
        ObservedDelta::InstanceRemoved {
            revision,
            provider_id,
            kind,
        } => Ok(ObservedDeltaDto::InstanceRemoved {
            revision: *revision,
            provider_id: provider_id.clone(),
            kind: kind_dto(*kind),
        }),
        ObservedDelta::HealthChanged { revision, health } => Ok(ObservedDeltaDto::HealthChanged {
            revision: *revision,
            health: health_dto(health),
        }),
        ObservedDelta::SoftwareVersionsChanged {
            revision,
            software_versions,
        } => Ok(ObservedDeltaDto::SoftwareVersionsChanged {
            revision: *revision,
            software_versions: software_versions.clone(),
        }),
        ObservedDelta::CapabilitiesChanged {
            revision,
            capabilities,
        } => Ok(ObservedDeltaDto::CapabilitiesChanged {
            revision: *revision,
            capabilities: capabilities_dto(capabilities)?,
        }),
        ObservedDelta::DataRootsChanged {
            revision,
            data_roots,
        } => Ok(ObservedDeltaDto::DataRootsChanged {
            revision: *revision,
            data_roots: data_roots
                .iter()
                .map(data_root_dto)
                .collect::<Result<Vec<_>, _>>()?,
        }),
        ObservedDelta::FirewallChanged { revision, firewall } => {
            Ok(ObservedDeltaDto::FirewallChanged {
                revision: *revision,
                firewall: firewall_dto(firewall),
            })
        }
        ObservedDelta::AppliedConfigChanged {
            revision,
            applied_config,
        } => Ok(ObservedDeltaDto::AppliedConfigChanged {
            revision: *revision,
            applied_config: applied_config
                .as_ref()
                .map(applied_config_dto)
                .transpose()?,
        }),
        ObservedDelta::OperationProgress {
            revision,
            kind,
            provider_id,
            operation_id,
            progress,
            step,
        } => Ok(ObservedDeltaDto::OperationProgress {
            revision: *revision,
            provider_id: provider_id.clone(),
            kind: kind_dto(*kind),
            operation_id: operation_id.clone(),
            progress: *progress,
            step: step.clone(),
        }),
    }
}

fn capabilities_dto(
    snapshot: &CapabilitySnapshot,
) -> Result<Vec<CapabilityEntryDto>, ProtocolError> {
    snapshot
        .iter()
        .map(|((scope, operation), state)| {
            let (kind, reason) = match state {
                CapabilityState::Ready => (CapabilityStateKind::Ready, None),
                CapabilityState::Unavailable { reason } => (
                    CapabilityStateKind::Unavailable,
                    (!reason.trim().is_empty()).then(|| reason.clone()),
                ),
                CapabilityState::Unsupported => (CapabilityStateKind::Unsupported, None),
            };
            CapabilityEntryDto::new(scope.as_str(), operation.as_str(), kind, reason)
        })
        .collect()
}

fn health_dto(health: &NodeHealth) -> NodeHealthDto {
    match health {
        NodeHealth::Healthy => NodeHealthDto::Healthy,
        NodeHealth::Degraded { reason } => NodeHealthDto::Degraded {
            reason: reason.clone(),
        },
        NodeHealth::Unhealthy { reason } => NodeHealthDto::Unhealthy {
            reason: reason.clone(),
        },
    }
}

fn firewall_dto(firewall: &FirewallEnforcement) -> FirewallEnforcementDto {
    match firewall {
        FirewallEnforcement::Enforced => FirewallEnforcementDto::Enforced,
        FirewallEnforcement::Unavailable { reason } => FirewallEnforcementDto::Unavailable {
            reason: reason.clone(),
        },
    }
}

fn applied_config_dto(config: &AppliedConfigState) -> Result<AppliedConfigDto, ProtocolError> {
    let status = match config.status() {
        AppliedConfigStatus::Applied => AppliedConfigStatusDto::Applied,
        AppliedConfigStatus::Degraded { reason } => AppliedConfigStatusDto::Degraded {
            reason: reason.clone(),
        },
        AppliedConfigStatus::Failed { reason } => AppliedConfigStatusDto::Failed {
            reason: reason.clone(),
        },
        AppliedConfigStatus::RestartRequired { reason } => {
            AppliedConfigStatusDto::RestartRequired {
                reason: reason.clone(),
            }
        }
    };
    AppliedConfigDto::new(config.revision(), config.digest(), status)
}

fn data_root_dto(
    root: &agent_core::ObservedDataRoot,
) -> Result<ObservedDataRootDto, ProtocolError> {
    ObservedDataRootDto::new(
        root.name(),
        root.available(),
        root.writable(),
        root.capacity_bytes(),
        root.free_bytes(),
        root.reason().map(str::to_owned),
    )
}

fn instance_dto(instance: &ObservedInstance) -> Result<ObservedInstanceDto, ProtocolError> {
    ObservedInstanceDto::new(
        instance.provider_id(),
        kind_dto(instance.kind()),
        lifecycle_dto(instance.lifecycle()),
        instance.operation_id().map(str::to_owned),
        instance.progress(),
        instance.step().map(str::to_owned),
        instance.updated_at().to_string(),
    )
}

fn kind_dto(kind: agent_core::InstanceKind) -> InstanceKindDto {
    match kind {
        agent_core::InstanceKind::Vm => InstanceKindDto::Vm,
        agent_core::InstanceKind::Container => InstanceKindDto::Container,
        agent_core::InstanceKind::Game => InstanceKindDto::Game,
    }
}

fn lifecycle_dto(lifecycle: agent_core::ObservedLifecycle) -> ObservedLifecycleDto {
    use agent_core::ObservedLifecycle as Core;
    match lifecycle {
        Core::Creating => ObservedLifecycleDto::Creating,
        Core::Installing => ObservedLifecycleDto::Installing,
        Core::Starting => ObservedLifecycleDto::Starting,
        Core::Running => ObservedLifecycleDto::Running,
        Core::Stopping => ObservedLifecycleDto::Stopping,
        Core::Stopped => ObservedLifecycleDto::Stopped,
        Core::Failed => ObservedLifecycleDto::Failed,
        Core::Restoring => ObservedLifecycleDto::Restoring,
        Core::Deleting => ObservedLifecycleDto::Deleting,
        Core::Unknown => ObservedLifecycleDto::Unknown,
    }
}
