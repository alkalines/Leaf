//! Host facts an agent reports about the machine it runs on.

use std::collections::BTreeMap;

/// System information about the host.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NodeSystemInfo {
    /// The host's name.
    pub hostname: String,
    /// The operating system distribution or name.
    pub os: String,
    /// The kernel version.
    pub kernel: String,
    /// The CPU architecture.
    pub architecture: String,
    /// The CPU model, when the host reports one.
    pub cpu_model: String,
    /// Logical CPU cores.
    pub cpu_cores: u32,
    /// Total memory in megabytes.
    pub memory_total_mb: u64,
    /// Total disk space in gigabytes.
    pub disk_total_gb: u64,
}

/// Recent agent log lines and endpoint information for diagnostics.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NodeDiagnostics {
    /// Recent log lines, oldest first.
    pub log_lines: Vec<String>,
    /// Endpoint information, keyed by name.
    pub endpoints: BTreeMap<String, String>,
}

impl NodeDiagnostics {
    /// A copy with secrets removed from every line and endpoint value.
    #[must_use]
    pub fn redacted(&self) -> Self {
        Self {
            log_lines: self
                .log_lines
                .iter()
                .map(|line| leaf_kernel::redact::redact_text(line))
                .collect(),
            endpoints: self
                .endpoints
                .iter()
                .map(|(key, value)| (key.clone(), leaf_kernel::redact::redact_entry(key, value)))
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacted_diagnostics_remove_secrets_from_lines_and_endpoints() {
        let diagnostics = NodeDiagnostics {
            log_lines: vec!["token=top-secret".to_owned()],
            endpoints: BTreeMap::from([
                ("grpc_bind".to_owned(), "0.0.0.0:7171".to_owned()),
                ("signed_url_secret".to_owned(), "another-secret".to_owned()),
            ]),
        };

        let redacted = diagnostics.redacted();

        assert!(!redacted.log_lines[0].contains("top-secret"));
        assert_eq!(redacted.endpoints["signed_url_secret"], "[redacted]");
        assert_eq!(redacted.endpoints["grpc_bind"], "0.0.0.0:7171");
    }
}
