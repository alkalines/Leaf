//! Lifecycle payloads: rebuild, clone, resize, migrate, configuration, rescue,
//! hostname, password, suspension, install and passthrough.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Request to rebuild an instance from a template; answers an operation handle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RebuildRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The template or image to reinstall from.
    pub template: String,
    /// The new root password.
    #[serde(default)]
    pub root_password: String,
    /// An optional hostname to set during the reinstall.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hostname: Option<String>,
}

/// Request to clone an instance; answers an operation handle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneRequest {
    /// The source instance.
    pub provider_id: String,
    /// The name of the new instance.
    pub name: String,
    /// Whether to take an internal snapshot for a live clone.
    #[serde(default)]
    pub snapshot: bool,
    /// Whether to copy the disks.
    #[serde(default)]
    pub include_disks: bool,
    /// An optional destination node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_node: Option<String>,
}

/// Request to enable rescue mode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RescueRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The rescue password.
    #[serde(default)]
    pub password: String,
}

/// Request to disable rescue mode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisableRescueRequest {
    /// The provider's instance id.
    pub provider_id: String,
}

/// Request to resize an instance; answers an operation handle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResizeRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// New CPU cores.
    pub cores: u32,
    /// New memory in megabytes.
    pub memory_mb: u64,
    /// New disk in gigabytes.
    pub disk_gb: u64,
    /// Whether the provider must apply the change while running.
    #[serde(default)]
    pub live: bool,
}

/// Request to migrate an instance to another node; answers an operation handle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrateRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The destination node.
    pub target_node: String,
    /// Whether the instance stays running across the move.
    #[serde(default)]
    pub live: bool,
    /// Whether only the disks move.
    #[serde(default)]
    pub disk_only: bool,
    /// An optional destination storage pool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool: Option<String>,
    /// An optional target disk format.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
}

/// Request to move an instance's disk to another pool on the same node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrateDiskRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The source pool.
    pub from_pool: String,
    /// The destination pool.
    pub to_pool: String,
    /// An optional target disk format.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
}

/// Request to cancel an active transfer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancelTransferRequest {
    /// The provider's instance id.
    pub provider_id: String,
}

/// Request to set an instance's hostname.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetHostnameRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The new hostname.
    pub hostname: String,
}

/// Request to set an instance's root password.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetRootPasswordRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The new root password.
    pub password: String,
}

/// One allocation as the panel sends it in an instance configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceAllocation {
    /// The allocation id.
    pub id: String,
    /// The bound IP address.
    pub ip: String,
    /// The bound port.
    pub port: u16,
    /// Whether this is the primary allocation.
    #[serde(default)]
    pub primary: bool,
}

/// One mount as the panel sends it in an instance configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceMount {
    /// The path on the node.
    pub source: String,
    /// The path inside the instance.
    pub target: String,
    /// Whether the instance mounts it read-only.
    #[serde(default)]
    pub read_only: bool,
}

/// The full configuration of an instance on its node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceConfiguration {
    /// Virtual CPU cores.
    pub cores: u32,
    /// Memory, in megabytes.
    pub memory_mb: u64,
    /// Disk, in gigabytes.
    pub disk_gb: u64,
    /// The image the instance runs.
    pub image: String,
    /// Environment variables.
    #[serde(default)]
    pub environment: BTreeMap<String, String>,
    /// The startup command.
    #[serde(default)]
    pub startup: String,
    /// The allocations bound to the instance.
    #[serde(default)]
    pub allocations: Vec<InstanceAllocation>,
    /// The mounts that apply to the instance.
    #[serde(default)]
    pub mounts: Vec<InstanceMount>,
    /// The egg's process configuration as a JSON document.
    #[serde(default)]
    pub process_configuration: String,
    /// Provider-specific settings.
    #[serde(default)]
    pub extras: BTreeMap<String, String>,
}

/// Request to replace an instance's full configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateInstanceConfigRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The replacement configuration.
    #[serde(flatten)]
    pub config: InstanceConfiguration,
}

/// Request to run an instance's install script; answers an operation handle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunInstallScriptRequest {
    /// The provider's instance id.
    pub provider_id: String,
}

/// Request to push a suspension state change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetInstanceSuspendedRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// Whether the instance is suspended.
    pub suspended: bool,
}

/// Request to read an instance's install logs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GetInstallLogsRequest {
    /// The provider's instance id.
    pub provider_id: String,
}

/// The latest install output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GetInstallLogsResponse {
    /// The log text.
    pub logs: String,
}

/// Request to run one non-interactive command in an instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecInstanceRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The command and its arguments.
    pub command: Vec<String>,
}

/// The captured output of an exec run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecInstanceResponse {
    /// The exit code.
    pub exit_code: i32,
    /// Standard output.
    pub stdout: String,
    /// Standard error.
    pub stderr: String,
}

/// One passthrough device the node reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassthroughDeviceInfo {
    /// The device id.
    pub id: String,
    /// The display name.
    pub name: String,
    /// The device kind.
    pub kind: String,
    /// The vendor id, when known.
    pub vendor: String,
    /// The product id, when known.
    pub product: String,
    /// The instance it is assigned to, when assigned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assigned_to: Option<String>,
}

/// Request to attach a passthrough device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachPassthroughDeviceRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The device id.
    pub device_id: String,
    /// The device kind.
    pub kind: String,
}

/// Request to detach a passthrough device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetachPassthroughDeviceRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The device id.
    pub device_id: String,
}

/// Request to open a VNC session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenVncRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The requested keymap.
    #[serde(default)]
    pub keymap: String,
}

/// One opened VNC session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VncSessionResponse {
    /// The provider's instance id.
    pub provider_id: String,
    /// The websocket host.
    pub host: String,
    /// The websocket port.
    pub port: u16,
    /// The one-time VNC password.
    pub password: String,
    /// The keymap.
    pub keymap: String,
    /// The websocket path, when the server needs one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub websocket_path: Option<String>,
}

/// Request to set a VNC password.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetVncPasswordRequest {
    /// The provider's instance id.
    pub provider_id: String,
    /// The new password.
    pub password: String,
}

/// The VNC keymaps the node supports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListVncKeymapsResponse {
    /// The keymap names.
    pub keymaps: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn lifecycle_requests_round_trip_with_optional_fields() {
        let rebuild = RebuildRequest {
            provider_id: "leaf-1".to_owned(),
            template: "alpine".to_owned(),
            root_password: "secret".to_owned(),
            hostname: None,
        };
        let encoded = serde_json::to_value(&rebuild).expect("encoded");
        assert!(encoded.get("hostname").is_none());
        let decoded: RebuildRequest = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, rebuild);

        let migrate = MigrateRequest {
            provider_id: "leaf-1".to_owned(),
            target_node: "node-2".to_owned(),
            live: true,
            disk_only: false,
            pool: Some("fast".to_owned()),
            format: None,
        };
        let decoded: MigrateRequest =
            serde_json::from_value(serde_json::to_value(&migrate).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, migrate);
    }

    #[test]
    fn an_instance_configuration_round_trips() {
        let config = InstanceConfiguration {
            cores: 2,
            memory_mb: 4096,
            disk_gb: 20,
            image: "paper".to_owned(),
            environment: BTreeMap::from([("SERVER_PORT".to_owned(), "25565".to_owned())]),
            startup: "java -jar server.jar".to_owned(),
            allocations: vec![InstanceAllocation {
                id: "alloc-1".to_owned(),
                ip: "203.0.113.10".to_owned(),
                port: 25565,
                primary: true,
            }],
            mounts: vec![InstanceMount {
                source: "/data/mods".to_owned(),
                target: "/mods".to_owned(),
                read_only: true,
            }],
            process_configuration: "{}".to_owned(),
            extras: BTreeMap::from([("port".to_owned(), "25565".to_owned())]),
        };
        let request = UpdateInstanceConfigRequest {
            provider_id: "game-1".to_owned(),
            config,
        };
        let encoded = serde_json::to_value(&request).expect("encoded");
        assert_eq!(encoded["provider_id"], "game-1");
        assert_eq!(encoded["cores"], 2);
        let decoded: UpdateInstanceConfigRequest =
            serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, request);
    }

    #[test]
    fn vnc_session_and_exec_round_trip() {
        let session = VncSessionResponse {
            provider_id: "vm-1".to_owned(),
            host: "127.0.0.1".to_owned(),
            port: 5901,
            password: "abcd1234".to_owned(),
            keymap: "en-us".to_owned(),
            websocket_path: Some("/".to_owned()),
        };
        let decoded: VncSessionResponse =
            serde_json::from_value(serde_json::to_value(&session).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, session);

        let output = ExecInstanceResponse {
            exit_code: 0,
            stdout: "ok".to_owned(),
            stderr: String::new(),
        };
        let decoded: ExecInstanceResponse =
            serde_json::from_value(serde_json::to_value(&output).expect("encoded"))
                .expect("decoded");
        assert_eq!(decoded, output);
    }

    #[test]
    fn passthrough_device_omits_an_absent_assignment() {
        let device = PassthroughDeviceInfo {
            id: "0000:01:00.0".to_owned(),
            name: "GPU".to_owned(),
            kind: "gpu".to_owned(),
            vendor: "10de".to_owned(),
            product: "1b80".to_owned(),
            assigned_to: None,
        };
        let encoded = serde_json::to_value(&device).expect("encoded");
        assert!(encoded.get("assigned_to").is_none());
        let decoded: PassthroughDeviceInfo = serde_json::from_value(encoded).expect("decoded");
        assert_eq!(decoded, device);
    }

    #[test]
    fn suspension_request_round_trips() {
        let request = SetInstanceSuspendedRequest {
            provider_id: "leaf-1".to_owned(),
            suspended: true,
        };
        assert_eq!(
            serde_json::to_value(&request).expect("encoded"),
            json!({ "provider_id": "leaf-1", "suspended": true })
        );
    }
}
