//! Restore sources: public archive URLs and the host resolver that proves a
//! URL does not point at a private address.

use std::net::{IpAddr, Ipv4Addr};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use url::{Host, Url};

/// A validated public archive URL an administrator may restore from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveUrl {
    url: Url,
}

impl ArchiveUrl {
    /// Parse and validate an archive URL.
    ///
    /// Only `http` and `https` URLs without embedded credentials are accepted,
    /// and a literal address must be public. Host names are resolved by the
    /// caller before the URL is handed to a node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the URL is malformed, uses
    /// another scheme, carries credentials, names no host, or names a private
    /// literal address.
    pub fn parse(input: &str) -> Result<Self, DomainError> {
        let text = input.trim();
        if text.is_empty() {
            return Err(DomainError::validation("url", "must not be blank"));
        }
        let url = Url::parse(text)
            .map_err(|_| DomainError::validation("url", "must be an absolute http or https URL"))?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(DomainError::validation("url", "must use http or https"));
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err(DomainError::validation("url", "must not carry credentials"));
        }
        match url.host() {
            Some(Host::Domain(domain)) => {
                if domain.is_empty() {
                    return Err(DomainError::validation("url", "must name a host"));
                }
                if domain.eq_ignore_ascii_case("localhost")
                    || domain.to_ascii_lowercase().ends_with(".localhost")
                {
                    return Err(DomainError::validation(
                        "url",
                        "the URL resolves to a private address",
                    ));
                }
            }
            Some(Host::Ipv4(address)) => {
                if !is_public_address(IpAddr::V4(address)) {
                    return Err(DomainError::validation(
                        "url",
                        "the URL resolves to a private address",
                    ));
                }
            }
            Some(Host::Ipv6(address)) => {
                if !is_public_address(IpAddr::V6(address)) {
                    return Err(DomainError::validation(
                        "url",
                        "the URL resolves to a private address",
                    ));
                }
            }
            None => return Err(DomainError::validation("url", "must name a host")),
        }
        Ok(Self { url })
    }

    /// The normalized URL text handed to the node.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.url.as_str()
    }

    /// The host name that still needs resolution, or `None` for a literal
    /// address that was already checked.
    #[must_use]
    pub fn domain(&self) -> Option<&str> {
        match self.url.host() {
            Some(Host::Domain(domain)) => Some(domain),
            _ => None,
        }
    }

    /// The port the node will connect to.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.url.port_or_known_default().unwrap_or(443)
    }
}

/// Whether `address` is a public unicast address a node may fetch from.
#[must_use]
pub fn is_public_address(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => is_public_ipv4(address),
        IpAddr::V6(address) => {
            if let Some(mapped) = address.to_ipv4_mapped() {
                return is_public_ipv4(mapped);
            }
            let segments = address.segments();
            let unique_local = (segments[0] & 0xfe00) == 0xfc00;
            let link_local = (segments[0] & 0xffc0) == 0xfe80;
            let documentation = segments[0] == 0x2001 && segments[1] == 0x0db8;
            !(address.is_loopback()
                || address.is_unspecified()
                || address.is_multicast()
                || unique_local
                || link_local
                || documentation)
        }
    }
}

fn is_public_ipv4(address: Ipv4Addr) -> bool {
    let octets = address.octets();
    let shared = octets[0] == 100 && (octets[1] & 0xc0) == 64;
    !(address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || address.is_unspecified()
        || address.is_broadcast()
        || address.is_multicast()
        || address.is_documentation()
        || octets[0] == 0
        || octets[0] >= 240
        || shared)
}

/// Resolves host names so the panel can reject URLs pointing at private
/// addresses before handing them to a node.
#[async_trait]
pub trait HostResolver: Send + Sync {
    /// Resolve `host` at `port` into every address it maps to.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the host cannot be resolved.
    async fn resolve(&self, host: &str, port: u16) -> Result<Vec<IpAddr>, DomainError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_and_reserved_addresses_are_not_public() {
        for text in [
            "127.0.0.1",
            "10.0.0.5",
            "172.16.4.2",
            "192.168.1.10",
            "169.254.1.1",
            "100.64.0.1",
            "0.0.0.0",
            "255.255.255.255",
            "224.0.0.1",
            "::1",
            "fc00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
        ] {
            let address: IpAddr = text.parse().expect("a valid address");
            assert!(!is_public_address(address), "{text} must not be public");
        }
        for text in ["8.8.8.8", "93.184.216.34", "2606:4706:52b:1::1"] {
            let address: IpAddr = text.parse().expect("a valid address");
            assert!(is_public_address(address), "{text} must be public");
        }
    }

    #[test]
    fn archive_urls_require_http_or_https_and_public_literals() {
        assert!(ArchiveUrl::parse("https://example.com/a.tar.gz").is_ok());
        assert!(ArchiveUrl::parse("http://93.184.216.34/a.tar.gz").is_ok());
        assert!(ArchiveUrl::parse("ftp://example.com/a.tar.gz").is_err());
        assert!(ArchiveUrl::parse("http://127.0.0.1/a.tar.gz").is_err());
        assert!(ArchiveUrl::parse("http://localhost/a.tar.gz").is_err());
        assert!(ArchiveUrl::parse("https://user:pass@example.com/a.tar.gz").is_err());
    }
}
