//! Resolves archive host names with the operating system resolver.

use std::net::IpAddr;

use async_trait::async_trait;
use domain_backups::HostResolver;
use leaf_kernel::error::DomainError;

/// A [`HostResolver`] backed by the host's name resolution.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemHostResolver;

#[async_trait]
impl HostResolver for SystemHostResolver {
    async fn resolve(&self, host: &str, port: u16) -> Result<Vec<IpAddr>, DomainError> {
        let addresses = tokio::net::lookup_host((host, port))
            .await
            .map_err(|_| DomainError::validation("url", "the URL host could not be resolved"))?
            .map(|address| address.ip())
            .collect::<Vec<_>>();
        if addresses.is_empty() {
            return Err(DomainError::validation(
                "url",
                "the URL host could not be resolved",
            ));
        }
        Ok(addresses)
    }
}
