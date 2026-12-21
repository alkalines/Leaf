//! The firewall executor service: serialized desired-state applies with
//! fail-closed enforcement status.

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex as StdMutex, PoisonError};

use agent_core::firewall::{
    DynamicMapping, DynamicMappingRequest, InstanceFirewallProvider, InstanceFirewallState,
    InstanceFirewallTarget,
};
use agent_core::network::FirewallRuleSpec;
use leaf_kernel::clock::{Clock, SystemClock};
use leaf_kernel::error::DomainError;
use nft_firewall::NftFirewallManager;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::Mutex;

use crate::protocol::{
    AddMappingRequest, ApplyInstanceRequest, DesiredRule, ExecutorRequest, ExecutorResponse,
    FirewallDesiredState, RemoveMappingRequest, reject_control_characters,
    reject_script_characters, validate_provider_id, validate_rules,
};

/// The network namespace the executor runs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkMode {
    /// The host network namespace, where the nftables table lives.
    Host,
}

/// A Linux capability the executor holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    /// `CAP_NET_ADMIN`, used only for nftables.
    NetAdmin,
}

/// What the deployment must grant the firewall executor.
///
/// The executor holds the host network namespace and `CAP_NET_ADMIN` only. It
/// opens a private Unix socket, never a TCP listener, and never receives the
/// Docker or Incus daemon sockets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExecutorRequirements {
    /// The network namespace the executor runs in.
    pub network: NetworkMode,
    /// The complete capability set granted to the executor.
    pub capabilities: &'static [Capability],
}

/// The requirements the firewall executor declares to its deployment.
pub const REQUIREMENTS: ExecutorRequirements = ExecutorRequirements {
    network: NetworkMode::Host,
    capabilities: &[Capability::NetAdmin],
};

/// Whether the executor is enforcing the last-known-good firewall table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum EnforcementStatus {
    /// The last-known-good table is in force and new applies are allowed.
    Enforced,
    /// nftables failed. Existing filtering is preserved and new exposure is
    /// refused until enforcement is restored.
    Unavailable {
        /// Why enforcement is unavailable.
        reason: String,
    },
}

/// A snapshot of the executor's status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutorStatus {
    /// Current enforcement status.
    pub enforcement: EnforcementStatus,
    /// The egress interface used for source NAT.
    pub uplink: String,
    /// The number of instances in the last-known-good state.
    pub instances: usize,
}

/// A structured firewall executor failure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Error)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum ExecutorError {
    /// The request failed validation; `field` names the invalid input.
    #[error("invalid {field}: {reason}")]
    Validation {
        /// The invalid field.
        field: String,
        /// Why the field is invalid.
        reason: String,
    },
    /// The executor cannot enforce new exposure while nftables is unavailable.
    #[error("firewall enforcement unavailable: {reason}")]
    EnforcementUnavailable {
        /// Why enforcement is unavailable.
        reason: String,
    },
    /// The requested instance firewall state does not exist.
    #[error("{resource} not found")]
    NotFound {
        /// The missing resource.
        resource: String,
    },
    /// The operation contradicts the current state.
    #[error("{message}")]
    Conflict {
        /// What conflicted.
        message: String,
    },
    /// The operation was rejected for another domain reason.
    #[error("{message}")]
    Rejected {
        /// Why the operation was rejected.
        message: String,
    },
    /// The caller did not present the node-local executor token.
    #[error("authentication failed")]
    Unauthorized,
    /// A frame exceeded the executor's frame bound.
    #[error("frame of {size} bytes exceeds the {limit}-byte limit")]
    FrameTooLarge {
        /// The frame size in bytes.
        size: usize,
        /// The maximum allowed size in bytes.
        limit: usize,
    },
    /// The IPC stream carried malformed data.
    #[error("protocol error: {message}")]
    Protocol {
        /// What went wrong on the stream.
        message: String,
    },
    /// The IPC transport failed.
    #[error("io error: {message}")]
    Io {
        /// The underlying transport error.
        message: String,
    },
}

impl ExecutorError {
    pub(crate) fn from_domain(error: DomainError) -> Self {
        match error {
            DomainError::Validation { field, reason } => Self::Validation {
                field: field.to_owned(),
                reason,
            },
            DomainError::NotFound { resource } => Self::NotFound {
                resource: resource.to_owned(),
            },
            DomainError::Conflict(message) => Self::Conflict { message },
            DomainError::Unavailable(reason) => Self::EnforcementUnavailable { reason },
            other => Self::Rejected {
                message: other.to_string(),
            },
        }
    }
}

/// The firewall executor: serialized validated applies over the nft manager.
///
/// Every mutation takes one serialization lock. A failed apply restores the
/// previous table and moves the executor to [`EnforcementStatus::Unavailable`];
/// from then on mutations are refused without touching nftables, while reads
/// keep returning the last-known-good state.
pub struct FirewallExecutor {
    manager: Arc<NftFirewallManager>,
    clock: Arc<dyn Clock>,
    apply_lock: Mutex<()>,
    status: StdMutex<EnforcementStatus>,
}

impl FirewallExecutor {
    /// Build an executor over an nft manager and clock.
    #[must_use]
    pub fn new(manager: Arc<NftFirewallManager>, clock: Arc<dyn Clock>) -> Self {
        Self {
            manager,
            clock,
            apply_lock: Mutex::new(()),
            status: StdMutex::new(EnforcementStatus::Enforced),
        }
    }

    /// Build an executor over an nft manager with the host clock.
    #[must_use]
    pub fn system(manager: Arc<NftFirewallManager>) -> Self {
        Self::new(manager, Arc::new(SystemClock))
    }

    /// The current enforcement status.
    #[must_use]
    pub fn enforcement_status(&self) -> EnforcementStatus {
        self.lock_status().clone()
    }

    /// The current status, including uplink and last-known-good instance count.
    pub async fn status(&self) -> ExecutorStatus {
        let _guard = self.apply_lock.lock().await;
        self.status_snapshot().await
    }

    async fn status_snapshot(&self) -> ExecutorStatus {
        ExecutorStatus {
            enforcement: self.enforcement_status(),
            uplink: self.manager.uplink().await,
            instances: self.manager.state_snapshot().await.instances.len(),
        }
    }

    /// Validate and apply a complete desired firewall state.
    ///
    /// # Errors
    ///
    /// Returns [`ExecutorError::Validation`] naming the invalid field, or
    /// [`ExecutorError::EnforcementUnavailable`] when nftables is unavailable;
    /// the previous table and state stay in place on failure.
    pub async fn apply_desired(
        &self,
        desired: FirewallDesiredState,
    ) -> Result<ExecutorStatus, ExecutorError> {
        let _guard = self.apply_lock.lock().await;
        self.refuse_when_unavailable()?;
        let state = desired.build_state(self.now_ms())?;
        match self
            .manager
            .apply_desired_state(&desired.uplink, state)
            .await
        {
            Ok(()) => {
                self.set_enforced();
                Ok(self.status_snapshot().await)
            }
            Err(error) => Err(self.record_error(error)),
        }
    }

    /// Enable filtering for one instance and replace its rules.
    ///
    /// # Errors
    ///
    /// Returns [`ExecutorError::Validation`] for invalid rules or a conflicting
    /// subnet, and [`ExecutorError::EnforcementUnavailable`] when nftables is
    /// unavailable.
    pub async fn apply_instance(
        &self,
        target: &InstanceFirewallTarget,
        rules: &[FirewallRuleSpec],
    ) -> Result<ExecutorStatus, ExecutorError> {
        let _guard = self.apply_lock.lock().await;
        self.refuse_when_unavailable()?;
        validate_provider_id(&target.provider_id)?;
        validate_rules(rules)?;
        match self.manager.apply_rules(target, rules).await {
            Ok(()) => {
                self.set_enforced();
                Ok(self.status_snapshot().await)
            }
            Err(error) => Err(self.record_error(error)),
        }
    }

    /// Remove one instance's firewall entry.
    ///
    /// # Errors
    ///
    /// Returns [`ExecutorError::Validation`] for a blank id and
    /// [`ExecutorError::EnforcementUnavailable`] when nftables is unavailable.
    pub async fn remove_instance(&self, provider_id: &str) -> Result<(), ExecutorError> {
        let _guard = self.apply_lock.lock().await;
        self.refuse_when_unavailable()?;
        validate_provider_id(provider_id)?;
        match self.manager.remove_instance(provider_id).await {
            Ok(()) => Ok(()),
            Err(error) => Err(self.record_error(error)),
        }
    }

    /// Read one instance's last-known-good firewall state.
    ///
    /// # Errors
    ///
    /// Returns [`ExecutorError::NotFound`] for an unknown instance.
    pub async fn get_state(
        &self,
        provider_id: &str,
    ) -> Result<InstanceFirewallState, ExecutorError> {
        let _guard = self.apply_lock.lock().await;
        validate_provider_id(provider_id)?;
        match self.manager.state(provider_id).await {
            Ok(state) => Ok(state),
            Err(error) => Err(self.record_error(error)),
        }
    }

    /// Add or replace a dynamic port mapping.
    ///
    /// # Errors
    ///
    /// Returns [`ExecutorError::Validation`] for an invalid mapping and
    /// [`ExecutorError::EnforcementUnavailable`] when nftables is unavailable.
    pub async fn add_mapping(
        &self,
        provider_id: &str,
        request: &DynamicMappingRequest,
    ) -> Result<DynamicMapping, ExecutorError> {
        let _guard = self.apply_lock.lock().await;
        self.refuse_when_unavailable()?;
        validate_provider_id(provider_id)?;
        reject_script_characters("protocol", &request.protocol)?;
        reject_control_characters("description", &request.description)?;
        match self.manager.add_mapping(provider_id, request).await {
            Ok(mapping) => Ok(mapping),
            Err(error) => Err(self.record_error(error)),
        }
    }

    /// Remove a dynamic port mapping.
    ///
    /// # Errors
    ///
    /// Returns [`ExecutorError::NotFound`] when the mapping is absent and
    /// [`ExecutorError::EnforcementUnavailable`] when nftables is unavailable.
    pub async fn remove_mapping(
        &self,
        provider_id: &str,
        protocol: &str,
        public_port: u16,
    ) -> Result<(), ExecutorError> {
        let _guard = self.apply_lock.lock().await;
        self.refuse_when_unavailable()?;
        validate_provider_id(provider_id)?;
        reject_script_characters("protocol", protocol)?;
        if protocol.trim().is_empty() {
            return Err(ExecutorError::Validation {
                field: "protocol".to_owned(),
                reason: "must not be blank".to_owned(),
            });
        }
        match self
            .manager
            .remove_mapping(provider_id, protocol, public_port)
            .await
        {
            Ok(()) => Ok(()),
            Err(error) => Err(self.record_error(error)),
        }
    }

    /// Find the instance that owns `private_ip` on a host-side interface.
    ///
    /// # Errors
    ///
    /// Returns [`ExecutorError::EnforcementUnavailable`] when nftables is
    /// unavailable and an expired mapping cannot be pruned.
    pub async fn find_instance(
        &self,
        private_ip: Ipv4Addr,
    ) -> Result<Option<InstanceFirewallState>, ExecutorError> {
        let _guard = self.apply_lock.lock().await;
        self.manager
            .find_instance(private_ip)
            .await
            .map_err(|error| self.record_error(error))
    }

    /// Re-apply the last-known-good state to restore enforcement.
    ///
    /// # Errors
    ///
    /// Returns [`ExecutorError::EnforcementUnavailable`] when nftables still
    /// cannot be used; the previous table is restored on failure.
    pub async fn reapply(&self) -> Result<ExecutorStatus, ExecutorError> {
        let _guard = self.apply_lock.lock().await;
        match self.manager.reapply().await {
            Ok(()) => {
                self.set_enforced();
                Ok(self.status_snapshot().await)
            }
            Err(error) => Err(self.record_error(error)),
        }
    }

    /// Execute one protocol request, encoding errors as a response.
    pub async fn execute(&self, request: ExecutorRequest) -> ExecutorResponse {
        match request {
            ExecutorRequest::ApplyDesired(desired) => {
                response_from_result(self.apply_desired(desired).await)
            }
            ExecutorRequest::ApplyInstance(request) => {
                response_from_result(self.apply_instance_request(&request).await)
            }
            ExecutorRequest::RemoveInstance(target) => {
                match self.remove_instance_by_spec(&target).await {
                    Ok(()) => ExecutorResponse::Done,
                    Err(error) => ExecutorResponse::Error { error },
                }
            }
            ExecutorRequest::GetState(target) => match self.get_state_by_spec(&target).await {
                Ok(state) => ExecutorResponse::State { state },
                Err(error) => ExecutorResponse::Error { error },
            },
            ExecutorRequest::AddMapping(request) => {
                match self.add_mapping_request(&request).await {
                    Ok(mapping) => ExecutorResponse::Mapping { mapping },
                    Err(error) => ExecutorResponse::Error { error },
                }
            }
            ExecutorRequest::RemoveMapping(request) => {
                match self.remove_mapping_request(&request).await {
                    Ok(()) => ExecutorResponse::Done,
                    Err(error) => ExecutorResponse::Error { error },
                }
            }
            ExecutorRequest::FindInstance(request) => {
                match self.find_instance(request.private_ip).await {
                    Ok(instance) => ExecutorResponse::Instance { instance },
                    Err(error) => ExecutorResponse::Error { error },
                }
            }
            ExecutorRequest::Status => ExecutorResponse::Status {
                status: self.status().await,
            },
            ExecutorRequest::RawScript(_) => ExecutorResponse::Error {
                error: ExecutorError::Validation {
                    field: "script".to_owned(),
                    reason:
                        "raw nft scripts are not accepted; send a typed desired-state operation"
                            .to_owned(),
                },
            },
        }
    }

    async fn apply_instance_request(
        &self,
        request: &ApplyInstanceRequest,
    ) -> Result<ExecutorStatus, ExecutorError> {
        let target = request.target.to_target()?;
        let rules: Vec<FirewallRuleSpec> = request.rules.iter().map(DesiredRule::to_spec).collect();
        self.apply_instance(&target, &rules).await
    }

    async fn remove_instance_by_spec(
        &self,
        target: &crate::protocol::InstanceTargetSpec,
    ) -> Result<(), ExecutorError> {
        let provider_id = target.to_target()?.provider_id;
        self.remove_instance(&provider_id).await
    }

    async fn get_state_by_spec(
        &self,
        target: &crate::protocol::InstanceTargetSpec,
    ) -> Result<InstanceFirewallState, ExecutorError> {
        let provider_id = target.to_target()?.provider_id;
        self.get_state(&provider_id).await
    }

    async fn add_mapping_request(
        &self,
        request: &AddMappingRequest,
    ) -> Result<DynamicMapping, ExecutorError> {
        let mapping = request.mapping.to_request();
        self.add_mapping(&request.provider_id, &mapping).await
    }

    async fn remove_mapping_request(
        &self,
        request: &RemoveMappingRequest,
    ) -> Result<(), ExecutorError> {
        self.remove_mapping(&request.provider_id, &request.protocol, request.public_port)
            .await
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.clock.now().as_millisecond()).unwrap_or(0)
    }

    fn lock_status(&self) -> std::sync::MutexGuard<'_, EnforcementStatus> {
        self.status.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set_enforced(&self) {
        *self.lock_status() = EnforcementStatus::Enforced;
    }

    fn mark_unavailable(&self, reason: &str) {
        *self.lock_status() = EnforcementStatus::Unavailable {
            reason: reason.to_owned(),
        };
    }

    fn refuse_when_unavailable(&self) -> Result<(), ExecutorError> {
        match &*self.lock_status() {
            EnforcementStatus::Enforced => Ok(()),
            EnforcementStatus::Unavailable { reason } => {
                Err(ExecutorError::EnforcementUnavailable {
                    reason: reason.clone(),
                })
            }
        }
    }

    fn record_error(&self, error: DomainError) -> ExecutorError {
        if let DomainError::Unavailable(reason) = &error {
            self.mark_unavailable(reason);
        }
        ExecutorError::from_domain(error)
    }
}

fn response_from_result(result: Result<ExecutorStatus, ExecutorError>) -> ExecutorResponse {
    match result {
        Ok(status) => ExecutorResponse::Applied { status },
        Err(error) => ExecutorResponse::Error { error },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requirements_are_host_network_and_net_admin_only() {
        assert_eq!(REQUIREMENTS.network, NetworkMode::Host);
        assert_eq!(REQUIREMENTS.capabilities, &[Capability::NetAdmin]);
    }

    #[test]
    fn firewall_state_type_is_usable_from_the_service() {
        let state = nft_firewall::FirewallState::new();
        assert!(state.instances.is_empty());
    }
}
