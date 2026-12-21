//! Validated configuration for the `UPnP` service.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use agent_core::firewall::MAX_DYNAMIC_TTL_SECONDS;
use firewall_executor::ExecutorToken;

use crate::error::{UpnpServiceError, validation};

/// The node port the agent serves; the `UPnP` service must never bind it.
pub const NODE_PORT: u16 = 7171;

/// Panel-facing ports the `UPnP` service must never bind.
pub const PANEL_PORTS: &[u16] = &[8080, 8443];

/// The largest mapping lease the service accepts.
pub const MAX_TTL_SECONDS: u32 = MAX_DYNAMIC_TTL_SECONDS;

/// The validated configuration of the `UPnP` service.
///
/// The service binds loopback for tests or a concrete host-side instance
/// interface named in `allowed_interfaces`; wildcard binds, the node port, and
/// panel-facing ports are refused. Mapping operations go through the firewall
/// executor's Unix socket with a node-local token.
#[derive(Debug, Clone)]
pub struct UpnpServiceConfig {
    ssdp_bind: SocketAddr,
    http_bind: SocketAddr,
    location_host: String,
    max_ttl_seconds: u32,
    executor_socket: PathBuf,
    executor_token: Arc<ExecutorToken>,
    allowed_interfaces: Vec<Ipv4Addr>,
}

impl UpnpServiceConfig {
    /// Build a validated configuration.
    ///
    /// # Errors
    ///
    /// Returns [`UpnpServiceError::Validation`] naming the first invalid
    /// field: a bind address that is a wildcard, uses a reserved port, uses
    /// an ephemeral port off loopback, or is not an allowed host-side
    /// interface; a blank or malformed location host; a non-positive or
    /// out-of-range TTL; or a relative executor socket path.
    pub fn new(
        ssdp_bind: SocketAddr,
        http_bind: SocketAddr,
        location_host: impl Into<String>,
        max_ttl_seconds: u32,
        executor_socket: PathBuf,
        executor_token: ExecutorToken,
        allowed_interfaces: Vec<Ipv4Addr>,
    ) -> Result<Self, UpnpServiceError> {
        let allowed_interfaces = validate_interfaces(allowed_interfaces)?;
        validate_bind("ssdp_bind", ssdp_bind, &allowed_interfaces)?;
        validate_bind("http_bind", http_bind, &allowed_interfaces)?;
        let location_host = validate_location_host(&location_host.into())?;
        if max_ttl_seconds == 0 {
            return Err(validation("max_ttl_seconds", "must be positive"));
        }
        if max_ttl_seconds > MAX_TTL_SECONDS {
            return Err(validation(
                "max_ttl_seconds",
                format!("must not exceed {MAX_TTL_SECONDS} seconds"),
            ));
        }
        validate_socket_path(&executor_socket)?;
        Ok(Self {
            ssdp_bind,
            http_bind,
            location_host,
            max_ttl_seconds,
            executor_socket,
            executor_token: Arc::new(executor_token),
            allowed_interfaces,
        })
    }

    /// The SSDP discovery bind address.
    #[must_use]
    pub fn ssdp_bind(&self) -> SocketAddr {
        self.ssdp_bind
    }

    /// The `UPnP` HTTP control bind address.
    #[must_use]
    pub fn http_bind(&self) -> SocketAddr {
        self.http_bind
    }

    /// The host or address advertised in the device description.
    #[must_use]
    pub fn location_host(&self) -> &str {
        &self.location_host
    }

    /// The largest dynamic mapping lease the responder grants, in seconds.
    #[must_use]
    pub fn max_ttl_seconds(&self) -> u32 {
        self.max_ttl_seconds
    }

    /// The firewall executor's Unix socket path.
    #[must_use]
    pub fn executor_socket(&self) -> &Path {
        &self.executor_socket
    }

    /// The node-local token that authenticates to the firewall executor.
    #[must_use]
    pub fn executor_token(&self) -> Arc<ExecutorToken> {
        Arc::clone(&self.executor_token)
    }

    /// The host-side instance interfaces the service may bind.
    #[must_use]
    pub fn allowed_interfaces(&self) -> &[Ipv4Addr] {
        &self.allowed_interfaces
    }
}

fn validate_bind(
    field: &'static str,
    address: SocketAddr,
    allowed_interfaces: &[Ipv4Addr],
) -> Result<(), UpnpServiceError> {
    let port = address.port();
    if port == NODE_PORT || PANEL_PORTS.contains(&port) {
        return Err(validation(
            field,
            format!("{address} uses port {port}, which is reserved for the node or panel"),
        ));
    }
    let ip = address.ip();
    if ip.is_unspecified() {
        return Err(validation(
            field,
            format!(
                "{address} is a wildcard bind; name a host-side instance interface or loopback"
            ),
        ));
    }
    if ip.is_loopback() {
        return Ok(());
    }
    if port == 0 {
        return Err(validation(
            field,
            format!("{address} uses an ephemeral port on a non-loopback address"),
        ));
    }
    match ip {
        IpAddr::V4(address) if allowed_interfaces.contains(&address) => Ok(()),
        _ => Err(validation(
            field,
            format!("{address} is not an allowed host-side instance interface"),
        )),
    }
}

fn validate_interfaces(interfaces: Vec<Ipv4Addr>) -> Result<Vec<Ipv4Addr>, UpnpServiceError> {
    let mut normalized: Vec<Ipv4Addr> = Vec::with_capacity(interfaces.len());
    for address in interfaces {
        if address.is_unspecified() || address.is_broadcast() || address.is_multicast() {
            return Err(validation(
                "allowed_interfaces",
                format!("{address} is not a unicast host-side interface address"),
            ));
        }
        if !normalized.contains(&address) {
            normalized.push(address);
        }
    }
    Ok(normalized)
}

fn validate_location_host(host: &str) -> Result<String, UpnpServiceError> {
    let trimmed = host.trim();
    if trimmed.is_empty() {
        return Err(validation("location_host", "must not be blank"));
    }
    if trimmed.chars().any(|character| {
        character.is_whitespace() || character.is_control() || "/?#@".contains(character)
    }) {
        return Err(validation(
            "location_host",
            "must be a hostname or IP address",
        ));
    }
    Ok(trimmed.to_owned())
}

fn validate_socket_path(path: &Path) -> Result<(), UpnpServiceError> {
    if !path.is_absolute() {
        return Err(validation(
            "executor_socket",
            format!("{} must be an absolute path", path.display()),
        ));
    }
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(validation(
            "executor_socket",
            format!("{} must not contain `..`", path.display()),
        ));
    }
    Ok(())
}
