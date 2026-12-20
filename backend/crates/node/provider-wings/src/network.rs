//! Per-container Docker bridge provisioning for Pelican game servers.
//!
//! Wings creates the server container on the network named `ip-<allocation>`
//! when `force_outgoing_ip` is set. Creating that bridge first with a fixed
//! subnet makes the container's private address deterministic and keeps public
//! addresses on the node firewall.

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use tokio::process::Command;

/// Ensures and removes the dedicated bridge network for a game container.
#[async_trait]
pub trait ContainerNetworkProvisioner: Send + Sync {
    /// Ensure `name` exists with the fixed IPv4 and IPv6 subnets and gateways.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when Docker refuses or cannot be
    /// reached.
    async fn ensure_network(
        &self,
        name: &str,
        subnet: &str,
        gateway: &str,
        subnet_v6: &str,
        gateway_v6: &str,
    ) -> Result<(), DomainError>;

    /// Remove `name` when it exists.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when Docker refuses or cannot be
    /// reached.
    async fn remove_network(&self, name: &str) -> Result<(), DomainError>;
}

/// The Docker CLI adapter over the host's mounted Docker socket.
#[derive(Debug, Clone, Copy, Default)]
pub struct DockerCliNetworkProvisioner;

/// The arguments to `docker network create` for a container bridge.
#[must_use]
pub fn create_args(
    name: &str,
    subnet: &str,
    gateway: &str,
    subnet_v6: &str,
    gateway_v6: &str,
) -> Vec<String> {
    vec![
        "network".to_owned(),
        "create".to_owned(),
        "--driver".to_owned(),
        "bridge".to_owned(),
        "--subnet".to_owned(),
        subnet.to_owned(),
        "--gateway".to_owned(),
        gateway.to_owned(),
        "--ipv6".to_owned(),
        "--subnet".to_owned(),
        subnet_v6.to_owned(),
        "--gateway".to_owned(),
        gateway_v6.to_owned(),
        name.to_owned(),
    ]
}

#[async_trait]
impl ContainerNetworkProvisioner for DockerCliNetworkProvisioner {
    async fn ensure_network(
        &self,
        name: &str,
        subnet: &str,
        gateway: &str,
        subnet_v6: &str,
        gateway_v6: &str,
    ) -> Result<(), DomainError> {
        let output = Command::new("docker")
            .args(create_args(name, subnet, gateway, subnet_v6, gateway_v6))
            .output()
            .await
            .map_err(|error| DomainError::unavailable(format!("docker network create: {error}")))?;
        if output.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.to_ascii_lowercase().contains("already exists") {
            return Ok(());
        }
        Err(DomainError::unavailable(format!(
            "docker network create: {}",
            stderr.trim()
        )))
    }

    async fn remove_network(&self, name: &str) -> Result<(), DomainError> {
        let output = Command::new("docker")
            .args(["network", "rm", name])
            .output()
            .await
            .map_err(|error| DomainError::unavailable(format!("docker network rm: {error}")))?;
        if output.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        let lowered = stderr.to_ascii_lowercase();
        if lowered.contains("no such network") || lowered.contains("not found") {
            return Ok(());
        }
        Err(DomainError::unavailable(format!(
            "docker network rm: {}",
            stderr.trim()
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_args_pin_the_driver_subnet_and_gateway() {
        let args = create_args(
            "ip-10-0-0-20",
            "10.102.7.0/24",
            "10.102.7.1",
            "fd66:7::/64",
            "fd66:7::1",
        );
        assert_eq!(
            args,
            [
                "network",
                "create",
                "--driver",
                "bridge",
                "--subnet",
                "10.102.7.0/24",
                "--gateway",
                "10.102.7.1",
                "--ipv6",
                "--subnet",
                "fd66:7::/64",
                "--gateway",
                "fd66:7::1",
                "ip-10-0-0-20",
            ]
        );
    }
}
