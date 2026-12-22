//! Instance kinds, states, specs, readings and instance-level requests.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// What kind of instance a provider hosts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstanceKind {
    /// An Incus virtual machine.
    Vm,
    /// An Incus container.
    Container,
    /// A game server hosted by Wings.
    Game,
}

impl InstanceKind {
    /// Every kind, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 3] {
        [Self::Vm, Self::Container, Self::Game]
    }

    /// The wire name.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Vm => "vm",
            Self::Container => "container",
            Self::Game => "game",
        }
    }
}

impl fmt::Display for InstanceKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for InstanceKind {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "vm" => Ok(Self::Vm),
            "container" => Ok(Self::Container),
            "game" => Ok(Self::Game),
            other => Err(DomainError::validation(
                "kind",
                format!("unknown instance kind `{other}`"),
            )),
        }
    }
}

/// The state of an instance on its node, including the transitional states a
/// status snapshot must report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstanceState {
    /// The provider is still creating it.
    Provisioning,
    /// It is starting.
    Starting,
    /// It exists and is powered on.
    Running,
    /// It is stopping.
    Stopping,
    /// It exists and is powered off.
    Stopped,
    /// The last operation failed.
    Error,
    /// It is being removed.
    Deleting,
}

impl InstanceState {
    /// Every state, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 7] {
        [
            Self::Provisioning,
            Self::Starting,
            Self::Running,
            Self::Stopping,
            Self::Stopped,
            Self::Error,
            Self::Deleting,
        ]
    }

    /// The wire name.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Provisioning => "provisioning",
            Self::Starting => "starting",
            Self::Running => "running",
            Self::Stopping => "stopping",
            Self::Stopped => "stopped",
            Self::Error => "error",
            Self::Deleting => "deleting",
        }
    }
}

impl fmt::Display for InstanceState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// A power operation a caller may request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerAction {
    /// Start the instance.
    Start,
    /// Stop the instance gracefully.
    Stop,
    /// Restart the instance.
    Restart,
    /// Stop the instance without a graceful shutdown.
    ForceStop,
}

/// The resources and provider extras an instance is created with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceSpec {
    /// The instance kind.
    pub kind: InstanceKind,
    /// Virtual CPU cores.
    pub cores: u32,
    /// Memory in megabytes.
    pub memory_mb: u64,
    /// Disk in gigabytes.
    pub disk_gb: u64,
    /// The image the instance starts from.
    pub image: String,
    /// Provider-specific settings.
    #[serde(default)]
    pub extras: BTreeMap<String, String>,
    /// The OS template the instance is created from, when selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template_id: Option<String>,
    /// The ISO the instance is created from, when selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iso_id: Option<String>,
    /// The Incus pool that holds the instance root disk, when chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool: Option<String>,
}

/// One reading of an instance's resource usage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstanceStats {
    /// The instance the reading belongs to.
    pub provider_id: String,
    /// CPU load, as a percentage of one core.
    pub cpu_percent: f64,
    /// Memory in use, in megabytes.
    pub memory_used_mb: u64,
    /// The instance's memory limit, in megabytes.
    pub memory_limit_mb: u64,
    /// Disk in use, in bytes.
    pub disk_used_bytes: u64,
    /// Bytes received by the instance.
    pub rx_bytes: u64,
    /// Bytes transmitted by the instance.
    pub tx_bytes: u64,
    /// The guest IP address, when the provider reports one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guest_ip: Option<String>,
}

/// Request to provision an instance; the action answers an operation handle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateInstanceRequest {
    /// The panel's server id.
    pub server_id: String,
    /// What to create.
    pub spec: InstanceSpec,
}

/// Request to delete an instance by provider id and optional kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeleteInstanceRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The instance kind; absent keeps the provider-probe behavior.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<InstanceKind>,
}

/// Request to start, stop or restart an instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerInstanceRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The power action.
    pub action: PowerAction,
}

/// Request for one instance's state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GetInstanceStateRequest {
    /// The provider's instance id.
    pub provider_id: String,
}

/// One instance's current state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceStateResponse {
    /// The provider's instance id.
    pub provider_id: String,
    /// The current state.
    pub state: InstanceState,
    /// Why the instance is in the error state, when it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_reason: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_kind_and_state_round_trips_through_its_wire_name() {
        for kind in InstanceKind::all() {
            let encoded = serde_json::to_value(kind).expect("encoded");
            assert_eq!(encoded, json!(kind.as_str()));
            let decoded: InstanceKind = serde_json::from_value(encoded).expect("decoded");
            assert_eq!(decoded, kind);
        }
        for state in InstanceState::all() {
            let encoded = serde_json::to_value(state).expect("encoded");
            assert_eq!(encoded, json!(state.as_str()));
            let decoded: InstanceState = serde_json::from_value(encoded).expect("decoded");
            assert_eq!(decoded, state);
        }
    }

    #[test]
    fn starting_and_stopping_are_distinct_wire_states() {
        assert_eq!(
            serde_json::to_value(InstanceState::Starting).expect("encoded"),
            json!("starting")
        );
        assert_eq!(
            serde_json::to_value(InstanceState::Stopping).expect("encoded"),
            json!("stopping")
        );
    }

    #[test]
    fn a_spec_round_trips_with_its_optional_selections_and_pool() {
        let spec = InstanceSpec {
            kind: InstanceKind::Vm,
            cores: 2,
            memory_mb: 4096,
            disk_gb: 20,
            image: "images:alpine/3.22".to_owned(),
            extras: BTreeMap::from([("id".to_owned(), "vm-1".to_owned())]),
            template_id: Some("alpine".to_owned()),
            iso_id: None,
            pool: Some("fast".to_owned()),
        };
        let encoded = serde_json::to_value(&spec).expect("encoded");
        assert_eq!(encoded["kind"], "vm");
        assert_eq!(encoded["pool"], "fast");
        assert!(encoded.get("iso_id").is_none());
        let decoded: InstanceSpec = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, spec);
    }

    #[test]
    fn delete_request_accepts_an_absent_kind() {
        let request: DeleteInstanceRequest =
            serde_json::from_value(json!({ "provider_id": "leaf-1" })).expect("decoded");
        assert_eq!(request.kind, None);
        let request: DeleteInstanceRequest =
            serde_json::from_value(json!({ "provider_id": "leaf-1", "kind": "game" }))
                .expect("decoded");
        assert_eq!(request.kind, Some(InstanceKind::Game));
    }

    #[test]
    fn instance_state_response_carries_an_optional_error_reason() {
        let response = InstanceStateResponse {
            provider_id: "leaf-1".to_owned(),
            state: InstanceState::Error,
            error_reason: Some("the guest agent did not answer".to_owned()),
        };
        let encoded = serde_json::to_value(&response).expect("encoded");
        assert_eq!(encoded["state"], "error");
        assert_eq!(encoded["error_reason"], "the guest agent did not answer");
        let decoded: InstanceStateResponse = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, response);

        let healthy = InstanceStateResponse {
            provider_id: "leaf-2".to_owned(),
            state: InstanceState::Running,
            error_reason: None,
        };
        let encoded = serde_json::to_value(&healthy).expect("encoded");
        assert!(encoded.get("error_reason").is_none());
    }

    #[test]
    fn power_actions_round_trip() {
        for (action, name) in [
            (PowerAction::Start, "start"),
            (PowerAction::Stop, "stop"),
            (PowerAction::Restart, "restart"),
            (PowerAction::ForceStop, "force_stop"),
        ] {
            assert_eq!(serde_json::to_value(action).expect("encoded"), json!(name));
            let decoded: PowerAction = serde_json::from_value(json!(name)).expect("decoded");
            assert_eq!(decoded, action);
        }
    }
}
