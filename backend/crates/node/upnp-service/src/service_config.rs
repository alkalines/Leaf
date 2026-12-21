//! Environment configuration for the `UPnP` service binary.
//!
//! The deployment names the firewall executor socket and whether the responder
//! is enabled. The bind addresses default to loopback so the service never
//! opens a public listener; host-side instance interfaces must be named
//! explicitly. The firewall executor token comes from
//! `LEAF_FIREWALL_EXECUTOR_TOKEN` when set, otherwise from the `token` file
//! beside the firewall socket that the node entrypoint creates.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use firewall_executor::TOKEN_ENV;

/// Environment variable naming the firewall executor socket.
pub const FIREWALL_SOCKET_ENV: &str = "LEAF_FIREWALL_SOCKET";
/// Environment variable enabling or disabling the responder.
pub const ENABLED_ENV: &str = "LEAF_UPNP_ENABLED";
/// Environment variable naming the SSDP bind address.
pub const SSDP_BIND_ENV: &str = "LEAF_UPNP_SSDP_BIND";
/// Environment variable naming the HTTP control bind address.
pub const HTTP_BIND_ENV: &str = "LEAF_UPNP_HTTP_BIND";
/// Environment variable naming the advertised device-description host.
pub const LOCATION_HOST_ENV: &str = "LEAF_UPNP_LOCATION_HOST";
/// Environment variable naming the largest mapping lease in seconds.
pub const MAX_TTL_ENV: &str = "LEAF_UPNP_MAX_TTL_SECONDS";
/// Environment variable listing allowed host-side instance interfaces.
pub const ALLOWED_INTERFACES_ENV: &str = "LEAF_UPNP_ALLOWED_INTERFACES";
/// Default SSDP bind address on loopback.
const DEFAULT_SSDP_BIND: &str = "127.0.0.1:1900";
/// Default HTTP control bind address on loopback.
const DEFAULT_HTTP_BIND: &str = "127.0.0.1:8089";
/// Default advertised device-description host.
const DEFAULT_LOCATION_HOST: &str = "127.0.0.1";
/// Default largest mapping lease in seconds.
const DEFAULT_MAX_TTL_SECONDS: u32 = 3600;
/// File name of the shared node-local token beside an IPC socket.
const TOKEN_FILE_NAME: &str = "token";

/// The validated configuration of the `UPnP` service process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceConfig {
    enabled: bool,
    ssdp_bind: SocketAddr,
    http_bind: SocketAddr,
    location_host: String,
    max_ttl_seconds: u32,
    firewall_socket: PathBuf,
    token: Option<String>,
    allowed_interfaces: Vec<Ipv4Addr>,
}

impl ServiceConfig {
    /// Read the configuration from the process environment.
    ///
    /// # Errors
    ///
    /// Returns an error naming the missing or invalid variable, or the token
    /// file when the responder is enabled and no token environment variable is
    /// set.
    pub fn from_env() -> Result<Self> {
        Self::from_lookup(&|name| std::env::var(name).ok())
    }

    /// Read the configuration through `lookup`, which maps a variable name to
    /// its value.
    ///
    /// # Errors
    ///
    /// Returns an error naming the missing or invalid variable, or the token
    /// file when the responder is enabled and no token environment variable is
    /// set.
    pub fn from_lookup(lookup: &dyn Fn(&str) -> Option<String>) -> Result<Self> {
        let enabled = match lookup(ENABLED_ENV).map(|value| value.trim().to_ascii_lowercase()) {
            None => true,
            Some(value) if matches!(value.as_str(), "1" | "true" | "yes" | "on") => true,
            Some(value) if matches!(value.as_str(), "0" | "false" | "no" | "off") => false,
            Some(value) => bail!("{ENABLED_ENV} must be true or false, got {value}"),
        };
        let ssdp_bind = parse_bind(lookup, SSDP_BIND_ENV, DEFAULT_SSDP_BIND)?;
        let http_bind = parse_bind(lookup, HTTP_BIND_ENV, DEFAULT_HTTP_BIND)?;
        let location_host = lookup(LOCATION_HOST_ENV)
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_LOCATION_HOST.to_owned());
        let max_ttl_seconds = match lookup(MAX_TTL_ENV).filter(|value| !value.trim().is_empty()) {
            Some(raw) => raw
                .trim()
                .parse::<u32>()
                .with_context(|| format!("{MAX_TTL_ENV} must be a number of seconds"))?,
            None => DEFAULT_MAX_TTL_SECONDS,
        };
        let mut allowed_interfaces = Vec::new();
        if let Some(raw) = lookup(ALLOWED_INTERFACES_ENV).filter(|value| !value.trim().is_empty()) {
            for part in raw
                .split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty())
            {
                let address = part.parse::<Ipv4Addr>().with_context(|| {
                    format!("{ALLOWED_INTERFACES_ENV} entry {part} is not IPv4")
                })?;
                allowed_interfaces.push(address);
            }
        }
        let raw_socket = lookup(FIREWALL_SOCKET_ENV)
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| anyhow::anyhow!("{FIREWALL_SOCKET_ENV} is not set"))?;
        let firewall_socket = absolute_path(FIREWALL_SOCKET_ENV, &raw_socket)?;
        let token = if enabled {
            Some(resolve_token(lookup, TOKEN_ENV, &firewall_socket)?)
        } else {
            None
        };
        Ok(Self {
            enabled,
            ssdp_bind,
            http_bind,
            location_host,
            max_ttl_seconds,
            firewall_socket,
            token,
            allowed_interfaces,
        })
    }

    /// Whether the responder is enabled.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// The SSDP discovery bind address.
    #[must_use]
    pub fn ssdp_bind(&self) -> SocketAddr {
        self.ssdp_bind
    }

    /// The HTTP control bind address.
    #[must_use]
    pub fn http_bind(&self) -> SocketAddr {
        self.http_bind
    }

    /// The host or address advertised in the device description.
    #[must_use]
    pub fn location_host(&self) -> &str {
        &self.location_host
    }

    /// The largest mapping lease in seconds.
    #[must_use]
    pub fn max_ttl_seconds(&self) -> u32 {
        self.max_ttl_seconds
    }

    /// The firewall executor socket.
    #[must_use]
    pub fn firewall_socket(&self) -> &Path {
        &self.firewall_socket
    }

    /// The firewall executor token when the responder is enabled.
    #[must_use]
    pub fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }

    /// The host-side instance interfaces the service may bind.
    #[must_use]
    pub fn allowed_interfaces(&self) -> &[Ipv4Addr] {
        &self.allowed_interfaces
    }
}

fn parse_bind(
    lookup: &dyn Fn(&str) -> Option<String>,
    name: &str,
    default: &str,
) -> Result<SocketAddr> {
    let raw = lookup(name)
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| default.to_owned());
    raw.trim()
        .parse::<SocketAddr>()
        .with_context(|| format!("{name} must be an IP address and port, got {raw}"))
}

fn absolute_path(name: &str, value: &str) -> Result<PathBuf> {
    let path = PathBuf::from(value);
    if !path.is_absolute() {
        bail!("{name} must be an absolute path, got {value}");
    }
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        bail!("{name} must not contain `..`");
    }
    Ok(path)
}

fn resolve_token(
    lookup: &dyn Fn(&str) -> Option<String>,
    env: &str,
    socket: &Path,
) -> Result<String> {
    if let Some(value) = lookup(env)
        && !value.trim().is_empty()
    {
        return Ok(value);
    }
    let path = socket
        .parent()
        .unwrap_or_else(|| Path::new("/"))
        .join(TOKEN_FILE_NAME);
    let contents = std::fs::read_to_string(&path).with_context(|| {
        format!(
            "{env} is not set and token file {} cannot be read",
            path.display()
        )
    })?;
    let token = contents.trim();
    if token.is_empty() {
        bail!("token file {} is empty", path.display());
    }
    Ok(token.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
        }
    }

    #[test]
    fn defaults_to_a_loopback_responder_with_the_compose_firewall_socket() {
        let config = ServiceConfig::from_lookup(&lookup(&[
            (FIREWALL_SOCKET_ENV, "/run/leaf/firewall/executor.sock"),
            (TOKEN_ENV, "node-local-secret"),
        ]))
        .expect("valid configuration");

        assert!(config.enabled());
        assert_eq!(
            config.ssdp_bind(),
            "127.0.0.1:1900".parse().expect("address")
        );
        assert_eq!(
            config.http_bind(),
            "127.0.0.1:8089".parse().expect("address")
        );
        assert_eq!(config.location_host(), "127.0.0.1");
        assert_eq!(config.max_ttl_seconds(), 3600);
        assert_eq!(config.token(), Some("node-local-secret"));
        let no_interfaces: &[Ipv4Addr] = &[];
        assert_eq!(config.allowed_interfaces(), no_interfaces);
    }

    #[test]
    fn reads_explicit_binds_interfaces_and_ttl() {
        let config = ServiceConfig::from_lookup(&lookup(&[
            (FIREWALL_SOCKET_ENV, "/run/leaf/firewall/executor.sock"),
            (SSDP_BIND_ENV, "10.210.0.1:1900"),
            (HTTP_BIND_ENV, "10.210.0.1:8089"),
            (LOCATION_HOST_ENV, "node.example.com"),
            (MAX_TTL_ENV, "120"),
            (ALLOWED_INTERFACES_ENV, "10.210.0.1, 10.210.0.2"),
            (TOKEN_ENV, "node-local-secret"),
        ]))
        .expect("valid configuration");

        assert_eq!(
            config.ssdp_bind(),
            "10.210.0.1:1900".parse().expect("address")
        );
        assert_eq!(
            config.http_bind(),
            "10.210.0.1:8089".parse().expect("address")
        );
        assert_eq!(config.location_host(), "node.example.com");
        assert_eq!(config.max_ttl_seconds(), 120);
        assert_eq!(
            config.allowed_interfaces(),
            [Ipv4Addr::new(10, 210, 0, 1), Ipv4Addr::new(10, 210, 0, 2)]
        );
    }

    #[test]
    fn disabled_service_needs_no_token() {
        let dir = tempfile::tempdir().expect("tempdir");
        let socket = dir.path().join("executor.sock");
        let config = ServiceConfig::from_lookup(&lookup(&[
            (ENABLED_ENV, "false"),
            (FIREWALL_SOCKET_ENV, socket.to_str().expect("utf-8 path")),
        ]))
        .expect("disabled configuration");

        assert!(!config.enabled());
        assert_eq!(config.token(), None);
    }

    #[test]
    fn invalid_enabled_value_is_refused() {
        let error = ServiceConfig::from_lookup(&lookup(&[
            (ENABLED_ENV, "sometimes"),
            (FIREWALL_SOCKET_ENV, "/run/leaf/firewall/executor.sock"),
            (TOKEN_ENV, "secret"),
        ]))
        .expect_err("invalid switch");
        assert!(error.to_string().contains(ENABLED_ENV), "{error}");
    }

    #[test]
    fn missing_firewall_socket_and_token_are_refused() {
        let error = ServiceConfig::from_lookup(&lookup(&[(TOKEN_ENV, "secret")]))
            .expect_err("socket is required");
        assert!(error.to_string().contains(FIREWALL_SOCKET_ENV), "{error}");

        let dir = tempfile::tempdir().expect("tempdir");
        let socket = dir.path().join("executor.sock");
        let error = ServiceConfig::from_lookup(&lookup(&[(
            FIREWALL_SOCKET_ENV,
            socket.to_str().expect("utf-8 path"),
        )]))
        .expect_err("token is required");
        let message = error.to_string();
        assert!(message.contains(TOKEN_ENV), "{message}");
        assert!(message.contains("token"), "{message}");
    }

    #[test]
    fn token_file_beside_the_firewall_socket_is_used() {
        let dir = tempfile::tempdir().expect("tempdir");
        let socket = dir.path().join("executor.sock");
        std::fs::write(dir.path().join(TOKEN_FILE_NAME), "shared-secret\n").expect("token file");
        let config = ServiceConfig::from_lookup(&lookup(&[(
            FIREWALL_SOCKET_ENV,
            socket.to_str().expect("utf-8 path"),
        )]))
        .expect("token file configuration");

        assert_eq!(config.token(), Some("shared-secret"));
    }
}
