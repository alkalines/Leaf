//! Typed Docker workload specifications and their policy validation.
//!
//! Container create and exec bodies are parsed into strict structs that deny
//! unknown fields, validated against the broker policy, and re-serialized so
//! only allowlisted fields reach the Docker daemon.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::BrokerError;
use crate::policy::BrokerPolicy;

const MAX_ENV_ENTRIES: usize = 512;
const MAX_ENV_BYTES: usize = 64 * 1024;
const MAX_ARGUMENTS: usize = 256;
const MAX_ARGUMENT_BYTES: usize = 4096;

fn refused(field: &str, reason: &str) -> BrokerError {
    BrokerError::Refused {
        field: field.to_owned(),
        reason: reason.to_owned(),
    }
}

fn malformed(field: &str, reason: &str) -> BrokerError {
    BrokerError::Malformed {
        field: field.to_owned(),
        reason: reason.to_owned(),
    }
}

/// Parse a required JSON body, refusing unknown fields as policy violations.
fn parse_body<T: DeserializeOwned>(body: Option<Value>) -> Result<T, BrokerError> {
    let Some(value) = body else {
        return Err(malformed("body", "body is required"));
    };
    serde_json::from_value(value).map_err(|error| {
        let message = error.to_string();
        match unknown_field_name(&message) {
            Some(field) => refused(
                &field,
                "field is not part of the allowed workload specification",
            ),
            None => malformed("body", &message),
        }
    })
}

fn unknown_field_name(message: &str) -> Option<String> {
    let marker = "unknown field `";
    let start = message.find(marker)? + marker.len();
    let rest = &message[start..];
    let end = rest.find('`')?;
    Some(rest[..end].to_owned())
}

fn encode<T: Serialize>(value: &T) -> Result<Value, BrokerError> {
    serde_json::to_value(value)
        .map_err(|error| malformed("body", &format!("cannot encode validated request: {error}")))
}

/// A Docker container create body.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct ContainerCreateSpec {
    image: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cmd: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    entrypoint: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    env: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    labels: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    user: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    working_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tty: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    open_stdin: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stdin_once: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attach_stdin: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attach_stdout: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attach_stderr: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    exposed_ports: Option<BTreeMap<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stop_signal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stop_timeout: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    host_config: Option<HostConfigSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    networking_config: Option<NetworkingConfigSpec>,
}

/// A Docker host configuration. Resource fields are flattened as Docker
/// serializes them; unknown fields are refused.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct HostConfigSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    binds: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mounts: Option<Vec<MountSpec>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    devices: Option<Vec<DeviceSpec>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    network_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cap_add: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cap_drop: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    privileged: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pid_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ipc_mode: Option<String>,
    #[serde(default, rename = "UTSMode", skip_serializing_if = "Option::is_none")]
    uts_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    userns_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cgroupns_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    security_opt: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    readonly_rootfs: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tmpfs: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dns: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    log_config: Option<LogConfigSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    port_bindings: Option<BTreeMap<String, Vec<PortBindingSpec>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    restart_policy: Option<RestartPolicySpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    auto_remove: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    init: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shm_size: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    memory: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    memory_swap: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    memory_reservation: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    nano_cpus: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cpu_shares: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cpu_quota: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cpu_period: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cpuset_cpus: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cpuset_mems: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pids_limit: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    blkio_weight: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    oom_kill_disable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ulimits: Option<Vec<UlimitSpec>>,
}

/// A Docker bind or tmpfs mount.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct MountSpec {
    #[serde(rename = "Type")]
    mount_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    read_only: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    consistency: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bind_options: Option<BindOptionsSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    volume_options: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tmpfs_options: Option<TmpfsOptionsSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    image_options: Option<Value>,
}

/// Bind mount propagation options.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct BindOptionsSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    propagation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    non_recursive: Option<bool>,
}

/// Tmpfs mount size and mode options.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct TmpfsOptionsSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size_bytes: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mode: Option<u32>,
}

/// A host device mapping.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct DeviceSpec {
    path_on_host: String,
    path_in_container: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cgroup_permissions: Option<String>,
}

/// A port binding to the host.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct PortBindingSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    host_ip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    host_port: Option<String>,
}

/// Container restart policy.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct RestartPolicySpec {
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    maximum_retry_count: Option<u32>,
}

/// A resource limit entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct UlimitSpec {
    name: String,
    soft: i64,
    hard: i64,
}

/// Container log configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct LogConfigSpec {
    #[serde(rename = "Type")]
    log_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    config: Option<BTreeMap<String, String>>,
}

/// Network endpoints attached to a container.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct NetworkingConfigSpec {
    #[serde(default)]
    endpoints_config: BTreeMap<String, EndpointSettingsSpec>,
}

/// Per-network endpoint settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct EndpointSettingsSpec {
    #[serde(
        default,
        rename = "IPAMConfig",
        skip_serializing_if = "Option::is_none"
    )]
    ipam_config: Option<IpamConfigSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    aliases: Option<Vec<String>>,
}

/// Static endpoint addressing.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct IpamConfigSpec {
    #[serde(
        default,
        rename = "IPv4Address",
        skip_serializing_if = "Option::is_none"
    )]
    ipv4_address: Option<String>,
    #[serde(
        default,
        rename = "IPv6Address",
        skip_serializing_if = "Option::is_none"
    )]
    ipv6_address: Option<String>,
    #[serde(
        default,
        rename = "LinkLocalIPs",
        skip_serializing_if = "Option::is_none"
    )]
    link_local_ips: Option<Vec<String>>,
}

/// A Docker exec create body.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct ExecCreateSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cmd: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    env: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    user: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    working_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attach_stdin: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attach_stdout: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attach_stderr: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tty: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    console_size: Option<[u16; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    detach: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    privileged: Option<bool>,
}

/// A Docker exec start body.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct ExecStartSpec {
    detach: bool,
    tty: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    console_size: Option<[u16; 2]>,
}

/// Validate a container create body against the broker policy.
///
/// # Errors
///
/// Returns [`BrokerError::Refused`] for a policy violation or unknown field,
/// and [`BrokerError::Malformed`] for a structurally invalid body.
pub(crate) fn validate_container_create(
    policy: &BrokerPolicy,
    body: Option<Value>,
) -> Result<Value, BrokerError> {
    let spec: ContainerCreateSpec = parse_body(body)?;
    policy.validate_image("Image", &spec.image)?;
    validate_arguments("Cmd", spec.cmd.as_deref())?;
    validate_arguments("Entrypoint", spec.entrypoint.as_deref())?;
    validate_env(spec.env.as_deref())?;
    validate_labels(spec.labels.as_ref())?;
    if let Some(user) = &spec.user {
        validate_user("User", user)?;
    }
    if let Some(directory) = &spec.working_dir {
        validate_container_path("WorkingDir", directory)?;
    }
    if let Some(ports) = &spec.exposed_ports {
        validate_exposed_ports(ports)?;
    }
    if let Some(signal) = &spec.stop_signal {
        validate_signal("StopSignal", signal)?;
    }
    if let Some(timeout) = spec.stop_timeout
        && timeout < 0
    {
        return Err(refused("StopTimeout", "must not be negative"));
    }
    let host_config = spec
        .host_config
        .as_ref()
        .ok_or_else(|| refused("HostConfig", "must specify an allowlisted network"))?;
    validate_host_config(policy, host_config)?;
    if let Some(networking) = &spec.networking_config {
        validate_networking_config(policy, networking)?;
    }
    encode(&spec)
}

/// Validate a container exec create body.
///
/// # Errors
///
/// Returns [`BrokerError::Refused`] for a policy violation or unknown field,
/// and [`BrokerError::Malformed`] for a structurally invalid body.
pub(crate) fn validate_exec_create(body: Option<Value>) -> Result<Value, BrokerError> {
    let spec: ExecCreateSpec = parse_body(body)?;
    if spec.privileged == Some(true) {
        return Err(refused("Privileged", "privileged exec is not allowed"));
    }
    let command = spec
        .cmd
        .as_deref()
        .filter(|command| !command.is_empty())
        .ok_or_else(|| malformed("Cmd", "must not be empty"))?;
    validate_arguments("Cmd", Some(command))?;
    validate_env(spec.env.as_deref())?;
    if let Some(user) = &spec.user {
        validate_user("User", user)?;
    }
    if let Some(directory) = &spec.working_dir {
        validate_container_path("WorkingDir", directory)?;
    }
    encode(&spec)
}

/// Validate a container exec start body.
///
/// # Errors
///
/// Returns [`BrokerError::Refused`] for an unknown field and
/// [`BrokerError::Malformed`] for a structurally invalid body.
pub(crate) fn validate_exec_start(body: Option<Value>) -> Result<Value, BrokerError> {
    let spec: ExecStartSpec = parse_body(body)?;
    encode(&spec)
}

fn validate_host_config(policy: &BrokerPolicy, host: &HostConfigSpec) -> Result<(), BrokerError> {
    if host.privileged == Some(true) {
        return Err(refused(
            "Privileged",
            "privileged containers are not allowed",
        ));
    }
    validate_namespace_mode("PidMode", host.pid_mode.as_deref())?;
    validate_namespace_mode("IpcMode", host.ipc_mode.as_deref())?;
    validate_namespace_mode("UTSMode", host.uts_mode.as_deref())?;
    validate_namespace_mode("UsernsMode", host.userns_mode.as_deref())?;
    validate_namespace_mode("CgroupnsMode", host.cgroupns_mode.as_deref())?;
    validate_security_options(host.security_opt.as_deref())?;
    let network = host
        .network_mode
        .as_deref()
        .ok_or_else(|| refused("NetworkMode", "must name an allowlisted network"))?;
    policy.validate_network("NetworkMode", network)?;
    validate_capabilities(policy, host)?;
    validate_mounts(policy, host)?;
    validate_devices(policy, host)?;
    validate_ports(host.port_bindings.as_ref())?;
    validate_limits(host)
}

fn validate_namespace_mode(field: &str, mode: Option<&str>) -> Result<(), BrokerError> {
    let Some(mode) = mode else {
        return Ok(());
    };
    if mode.is_empty() || mode == "private" {
        return Ok(());
    }
    if mode == "host" {
        return Err(refused(field, "host namespaces are not allowed"));
    }
    Err(refused(
        field,
        "sharing namespaces with another container is not allowed",
    ))
}

fn validate_security_options(options: Option<&[String]>) -> Result<(), BrokerError> {
    let Some(options) = options else {
        return Ok(());
    };
    for option in options {
        if !matches!(
            option.as_str(),
            "no-new-privileges" | "no-new-privileges:true"
        ) {
            return Err(refused("SecurityOpt", "security option is not allowed"));
        }
    }
    Ok(())
}

fn validate_capabilities(policy: &BrokerPolicy, host: &HostConfigSpec) -> Result<(), BrokerError> {
    if let Some(capabilities) = &host.cap_add {
        for capability in capabilities {
            policy.validate_capability("CapAdd", capability)?;
        }
    }
    if let Some(capabilities) = &host.cap_drop {
        for capability in capabilities {
            policy.validate_capability("CapDrop", capability)?;
        }
    }
    Ok(())
}

fn validate_mounts(policy: &BrokerPolicy, host: &HostConfigSpec) -> Result<(), BrokerError> {
    if let Some(binds) = &host.binds {
        for bind in binds {
            validate_bind(policy, bind)?;
        }
    }
    if let Some(mounts) = &host.mounts {
        for mount in mounts {
            validate_mount(policy, mount)?;
        }
    }
    if let Some(tmpfs) = &host.tmpfs {
        for (target, options) in tmpfs {
            policy.validate_target("Tmpfs", target)?;
            validate_tmpfs_options("Tmpfs", options)?;
        }
    }
    Ok(())
}

fn validate_bind(policy: &BrokerPolicy, bind: &str) -> Result<(), BrokerError> {
    let parts: Vec<&str> = bind.split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return Err(refused("Binds", "bind must be source:target[:mode]"));
    }
    let Some(source) = parts.first() else {
        return Err(refused("Binds", "bind must be source:target[:mode]"));
    };
    let Some(target) = parts.get(1) else {
        return Err(refused("Binds", "bind must be source:target[:mode]"));
    };
    policy.resolve_source("Binds", source)?;
    policy.validate_target("Binds", target)?;
    if let Some(mode) = parts.get(2) {
        validate_bind_mode(mode)?;
    }
    Ok(())
}

fn validate_bind_mode(mode: &str) -> Result<(), BrokerError> {
    if mode.is_empty() {
        return Ok(());
    }
    let mut read_only = false;
    let mut read_write = false;
    for token in mode.split(',') {
        match token {
            "ro" => read_only = true,
            "rw" => read_write = true,
            "z" | "Z" | "nocopy" | "delegated" => {}
            _ => return Err(refused("Binds", "bind mode is not allowed")),
        }
    }
    if read_only && read_write {
        return Err(refused("Binds", "bind mode cannot be both ro and rw"));
    }
    Ok(())
}

fn validate_mount(policy: &BrokerPolicy, mount: &MountSpec) -> Result<(), BrokerError> {
    match mount.mount_type.as_str() {
        "bind" => {
            if mount.volume_options.is_some() || mount.image_options.is_some() {
                return Err(refused(
                    "Mounts",
                    "volume and image options are not allowed",
                ));
            }
            if mount.tmpfs_options.is_some() {
                return Err(refused(
                    "Mounts",
                    "tmpfs options are only valid for tmpfs mounts",
                ));
            }
            let source = mount
                .source
                .as_deref()
                .ok_or_else(|| refused("Mounts", "bind mount requires a source"))?;
            policy.resolve_source("Mounts", source)?;
            policy.validate_target("Mounts", &mount.target)?;
            validate_bind_options(mount.bind_options.as_ref())?;
        }
        "tmpfs" => {
            if mount.source.is_some()
                || mount.bind_options.is_some()
                || mount.volume_options.is_some()
                || mount.image_options.is_some()
            {
                return Err(refused("Mounts", "tmpfs mount carries disallowed options"));
            }
            policy.validate_target("Mounts", &mount.target)?;
            if let Some(options) = &mount.tmpfs_options
                && options.size_bytes.is_some_and(|size| size < 0)
            {
                return Err(refused("Mounts", "tmpfs size must not be negative"));
            }
        }
        _ => return Err(refused("Mounts", "mount type is not allowed")),
    }
    if let Some(consistency) = &mount.consistency
        && !matches!(
            consistency.as_str(),
            "default" | "consistent" | "cached" | "delegated"
        )
    {
        return Err(refused("Mounts", "mount consistency is not allowed"));
    }
    Ok(())
}

fn validate_bind_options(options: Option<&BindOptionsSpec>) -> Result<(), BrokerError> {
    let Some(options) = options else {
        return Ok(());
    };
    if let Some(propagation) = &options.propagation
        && !matches!(propagation.as_str(), "rprivate" | "private")
    {
        return Err(refused("Mounts", "bind propagation is not allowed"));
    }
    Ok(())
}

fn validate_tmpfs_options(field: &str, options: &str) -> Result<(), BrokerError> {
    if options.len() > 256
        || !options
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "=,_-".contains(character))
    {
        return Err(refused(field, "tmpfs options contain invalid characters"));
    }
    Ok(())
}

fn validate_devices(policy: &BrokerPolicy, host: &HostConfigSpec) -> Result<(), BrokerError> {
    let Some(devices) = &host.devices else {
        return Ok(());
    };
    for device in devices {
        policy.validate_device("Devices", &device.path_on_host)?;
        validate_device_container_path("Devices", &device.path_in_container)?;
        if let Some(permissions) = &device.cgroup_permissions
            && (permissions.is_empty()
                || !permissions
                    .chars()
                    .all(|character| matches!(character, 'r' | 'w' | 'm')))
        {
            return Err(refused(
                "Devices",
                "device permissions must combine r, w, and m",
            ));
        }
    }
    Ok(())
}

fn validate_device_container_path(field: &str, raw: &str) -> Result<(), BrokerError> {
    if raw.is_empty()
        || !raw.starts_with('/')
        || raw == "/"
        || raw
            .split('/')
            .any(|segment| segment == ".." || segment == ".")
        || raw.chars().any(char::is_control)
    {
        return Err(refused(field, "container device path is invalid"));
    }
    Ok(())
}

fn validate_ports(
    port_bindings: Option<&BTreeMap<String, Vec<PortBindingSpec>>>,
) -> Result<(), BrokerError> {
    let Some(bindings) = port_bindings else {
        return Ok(());
    };
    for (port, mappings) in bindings {
        validate_port_spec("PortBindings", port)?;
        for mapping in mappings {
            if let Some(host_ip) = &mapping.host_ip
                && !host_ip.is_empty()
                && host_ip.parse::<IpAddr>().is_err()
            {
                return Err(refused("PortBindings", "host IP must be an IP address"));
            }
            if let Some(host_port) = &mapping.host_port
                && !host_port.is_empty()
                && host_port.parse::<u16>().is_err()
            {
                return Err(refused("PortBindings", "host port must be a number"));
            }
        }
    }
    Ok(())
}

fn validate_exposed_ports(ports: &BTreeMap<String, Value>) -> Result<(), BrokerError> {
    for (port, value) in ports {
        validate_port_spec("ExposedPorts", port)?;
        if !value.as_object().is_some_and(serde_json::Map::is_empty) {
            return Err(refused("ExposedPorts", "exposed port value must be empty"));
        }
    }
    Ok(())
}

fn validate_port_spec(field: &str, spec: &str) -> Result<(), BrokerError> {
    let Some((port, protocol)) = spec.split_once('/') else {
        return Err(refused(field, "port must be number/protocol"));
    };
    let parsed = port
        .parse::<u16>()
        .map_err(|_| refused(field, "port must be a number"))?;
    if parsed == 0 {
        return Err(refused(field, "port must be greater than zero"));
    }
    if !matches!(protocol, "tcp" | "udp" | "sctp") {
        return Err(refused(field, "port protocol is not allowed"));
    }
    Ok(())
}

fn validate_limits(host: &HostConfigSpec) -> Result<(), BrokerError> {
    let non_negative = [
        ("Memory", host.memory),
        ("MemorySwap", host.memory_swap),
        ("MemoryReservation", host.memory_reservation),
        ("NanoCpus", host.nano_cpus),
        ("CpuShares", host.cpu_shares),
        ("CpuQuota", host.cpu_quota),
        ("CpuPeriod", host.cpu_period),
        ("BlkioWeight", host.blkio_weight),
        ("ShmSize", host.shm_size),
    ];
    for (field, value) in non_negative {
        if value.is_some_and(|value| value < 0) {
            return Err(refused(field, "must not be negative"));
        }
    }
    if host.pids_limit.is_some_and(|limit| limit < -1) {
        return Err(refused("PidsLimit", "must be -1 or non-negative"));
    }
    if let Some(cpus) = &host.cpuset_cpus {
        validate_cpu_set("CpusetCpus", cpus)?;
    }
    if let Some(mems) = &host.cpuset_mems {
        validate_cpu_set("CpusetMems", mems)?;
    }
    if let Some(policy) = &host.restart_policy {
        validate_restart_policy(policy)?;
    }
    if let Some(ulimits) = &host.ulimits {
        if ulimits.len() > 32 {
            return Err(refused("Ulimits", "too many limits"));
        }
        for ulimit in ulimits {
            validate_ulimit(ulimit)?;
        }
    }
    if let Some(log) = &host.log_config {
        validate_log_config(log)?;
    }
    if let Some(dns) = &host.dns {
        if dns.len() > 8 {
            return Err(refused("Dns", "too many DNS servers"));
        }
        for server in dns {
            server
                .parse::<IpAddr>()
                .map_err(|_| refused("Dns", "DNS server must be an IP address"))?;
        }
    }
    Ok(())
}

fn validate_cpu_set(field: &str, value: &str) -> Result<(), BrokerError> {
    let valid = !value.is_empty()
        && value.len() <= 128
        && value
            .chars()
            .all(|character| character.is_ascii_digit() || matches!(character, ',' | '-'));
    if valid {
        Ok(())
    } else {
        Err(refused(field, "CPU set is invalid"))
    }
}

fn validate_restart_policy(policy: &RestartPolicySpec) -> Result<(), BrokerError> {
    if !matches!(
        policy.name.as_str(),
        "no" | "always" | "on-failure" | "unless-stopped"
    ) {
        return Err(refused(
            "RestartPolicy",
            "restart policy name is not allowed",
        ));
    }
    if policy.maximum_retry_count.is_some_and(|count| count > 1000) {
        return Err(refused("RestartPolicy", "retry count is too large"));
    }
    Ok(())
}

fn validate_ulimit(ulimit: &UlimitSpec) -> Result<(), BrokerError> {
    let name_valid = !ulimit.name.is_empty()
        && ulimit.name.len() <= 64
        && ulimit
            .name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_-".contains(character));
    if !name_valid {
        return Err(refused("Ulimits", "limit name is invalid"));
    }
    if ulimit.soft < -1 || ulimit.hard < -1 {
        return Err(refused("Ulimits", "limit values are invalid"));
    }
    if ulimit.soft >= 0 && ulimit.hard >= 0 && ulimit.soft > ulimit.hard {
        return Err(refused("Ulimits", "soft limit exceeds the hard limit"));
    }
    Ok(())
}

fn validate_log_config(log: &LogConfigSpec) -> Result<(), BrokerError> {
    if !matches!(log.log_type.as_str(), "json-file" | "local" | "none") {
        return Err(refused("LogConfig", "log driver is not allowed"));
    }
    let Some(config) = &log.config else {
        return Ok(());
    };
    if config.len() > 32 {
        return Err(refused("LogConfig", "too many log options"));
    }
    for (key, value) in config {
        let key_valid = !key.is_empty()
            && key.len() <= 64
            && key
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "._-".contains(character));
        if !key_valid {
            return Err(refused("LogConfig", "log option name is invalid"));
        }
        if value.len() > 256 || value.chars().any(char::is_control) {
            return Err(refused("LogConfig", "log option value is invalid"));
        }
    }
    Ok(())
}

fn validate_networking_config(
    policy: &BrokerPolicy,
    config: &NetworkingConfigSpec,
) -> Result<(), BrokerError> {
    for (network, endpoint) in &config.endpoints_config {
        policy.validate_network("NetworkingConfig", network)?;
        if let Some(aliases) = &endpoint.aliases {
            if aliases.len() > 16 {
                return Err(refused("NetworkingConfig", "too many network aliases"));
            }
            for alias in aliases {
                validate_identifier("NetworkingConfig", alias)?;
            }
        }
        if let Some(ipam) = &endpoint.ipam_config {
            validate_ipam(ipam)?;
        }
    }
    Ok(())
}

fn validate_ipam(ipam: &IpamConfigSpec) -> Result<(), BrokerError> {
    if let Some(address) = &ipam.ipv4_address
        && !address.is_empty()
        && address.parse::<Ipv4Addr>().is_err()
    {
        return Err(refused("NetworkingConfig", "IPv4 address is invalid"));
    }
    if let Some(address) = &ipam.ipv6_address
        && !address.is_empty()
        && address.parse::<Ipv6Addr>().is_err()
    {
        return Err(refused("NetworkingConfig", "IPv6 address is invalid"));
    }
    if let Some(addresses) = &ipam.link_local_ips {
        for address in addresses {
            address
                .parse::<IpAddr>()
                .map_err(|_| refused("NetworkingConfig", "link-local address is invalid"))?;
        }
    }
    Ok(())
}

fn validate_arguments(field: &str, arguments: Option<&[String]>) -> Result<(), BrokerError> {
    let Some(arguments) = arguments else {
        return Ok(());
    };
    if arguments.len() > MAX_ARGUMENTS {
        return Err(refused(field, "too many arguments"));
    }
    for argument in arguments {
        if argument.len() > MAX_ARGUMENT_BYTES
            || argument
                .chars()
                .any(|character| character == '\0' || character.is_control())
        {
            return Err(refused(field, "argument contains control characters"));
        }
    }
    Ok(())
}

fn validate_env(env: Option<&[String]>) -> Result<(), BrokerError> {
    let Some(entries) = env else {
        return Ok(());
    };
    if entries.len() > MAX_ENV_ENTRIES {
        return Err(refused("Env", "too many environment entries"));
    }
    let mut total = 0usize;
    for entry in entries {
        if !entry.contains('=')
            || entry
                .chars()
                .any(|character| character == '\0' || character.is_control())
        {
            return Err(refused("Env", "environment entry must be KEY=VALUE"));
        }
        total += entry.len();
    }
    if total > MAX_ENV_BYTES {
        return Err(refused("Env", "environment is too large"));
    }
    Ok(())
}

fn validate_labels(labels: Option<&BTreeMap<String, String>>) -> Result<(), BrokerError> {
    let Some(labels) = labels else {
        return Ok(());
    };
    if labels.len() > 64 {
        return Err(refused("Labels", "too many labels"));
    }
    for (key, value) in labels {
        if key.is_empty()
            || key.len() > 256
            || value.len() > MAX_ARGUMENT_BYTES
            || key.chars().any(char::is_control)
            || value.chars().any(char::is_control)
        {
            return Err(refused("Labels", "label is invalid"));
        }
    }
    Ok(())
}

fn validate_user(field: &str, user: &str) -> Result<(), BrokerError> {
    let valid = !user.is_empty()
        && user.len() <= 64
        && user
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "._:-".contains(character));
    if valid {
        Ok(())
    } else {
        Err(refused(field, "user is invalid"))
    }
}

fn validate_container_path(field: &str, path: &str) -> Result<(), BrokerError> {
    if path.is_empty()
        || !path.starts_with('/')
        || path.len() > 512
        || path
            .split('/')
            .any(|segment| segment == ".." || segment == ".")
        || path.chars().any(char::is_control)
    {
        return Err(refused(field, "container path is invalid"));
    }
    Ok(())
}

fn validate_signal(field: &str, signal: &str) -> Result<(), BrokerError> {
    let valid = !signal.is_empty()
        && signal.len() <= 32
        && signal
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "+-_".contains(character));
    if valid {
        Ok(())
    } else {
        Err(refused(field, "signal is invalid"))
    }
}

fn validate_identifier(field: &str, value: &str) -> Result<(), BrokerError> {
    let valid = !value.is_empty()
        && value.len() <= 128
        && value
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_alphanumeric())
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_.-".contains(character));
    if valid {
        Ok(())
    } else {
        Err(refused(field, "identifier contains invalid characters"))
    }
}
