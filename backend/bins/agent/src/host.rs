//! Host facts the agent reports: system information, IP addresses, and
//! recent logs plus endpoint information for diagnostics.

use std::collections::{BTreeMap, BTreeSet};
use std::net::{Ipv4Addr, Ipv6Addr, UdpSocket};
use std::sync::Arc;

use agent_core::{NodeDiagnostics, NodeSystemInfo};
use agent_http::NodeSystemSource;
use leaf_config::AgentConfig;
use leaf_telemetry::LogBuffer;

/// Reads host facts from the local system and the agent's log buffer.
pub struct HostSystem {
    node_id: String,
    bind: String,
    provider: String,
    shim_bind: String,
    wings_url: String,
    pki_dir: String,
    logs: Arc<LogBuffer>,
}

impl HostSystem {
    /// Build the source for the running agent.
    #[must_use]
    pub fn new(config: &AgentConfig, logs: Arc<LogBuffer>) -> Self {
        Self {
            node_id: config.node_id.clone(),
            bind: config.bind.clone(),
            provider: config.provider.clone(),
            shim_bind: config.shim_bind.clone(),
            wings_url: config.wings_url.clone(),
            pki_dir: config.pki_dir.clone(),
            logs,
        }
    }
}

impl NodeSystemSource for HostSystem {
    fn system_info(&self) -> NodeSystemInfo {
        NodeSystemInfo {
            hostname: read_hostname().unwrap_or_else(|| self.node_id.clone()),
            os: read_os_name().unwrap_or_else(|| std::env::consts::OS.to_owned()),
            kernel: read_trimmed("/proc/sys/kernel/osrelease").unwrap_or_default(),
            architecture: std::env::consts::ARCH.to_owned(),
            cpu_model: read_cpu_model().unwrap_or_default(),
            cpu_cores: std::thread::available_parallelism()
                .map_or(0, |cores| u32::try_from(cores.get()).unwrap_or(u32::MAX)),
            memory_total_mb: read_meminfo("MemTotal").unwrap_or(0),
            disk_total_gb: read_disk_total_gb(),
        }
    }

    fn addresses(&self) -> Vec<String> {
        let mut addresses = read_proc_addresses();
        if addresses.is_empty() {
            addresses.extend(fallback_addresses());
        }
        addresses.into_iter().collect()
    }

    fn diagnostics(&self) -> NodeDiagnostics {
        let endpoints = BTreeMap::from([
            ("control_bind".to_owned(), self.bind.clone()),
            ("provider".to_owned(), self.provider.clone()),
            ("shim_bind".to_owned(), self.shim_bind.clone()),
            ("wings_url".to_owned(), self.wings_url.clone()),
            ("pki_dir".to_owned(), self.pki_dir.clone()),
            ("node_id".to_owned(), self.node_id.clone()),
        ]);

        NodeDiagnostics {
            log_lines: self.logs.lines(),
            endpoints,
        }
    }
}

fn read_trimmed(path: &str) -> Option<String> {
    let contents = std::fs::read_to_string(path).ok()?;
    let trimmed = contents.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn read_hostname() -> Option<String> {
    read_trimmed("/proc/sys/kernel/hostname").or_else(|| {
        std::env::var("HOSTNAME")
            .ok()
            .filter(|name| !name.is_empty())
    })
}

fn read_os_name() -> Option<String> {
    let contents = std::fs::read_to_string("/etc/os-release").ok()?;
    for line in contents.lines() {
        if let Some(value) = line.strip_prefix("PRETTY_NAME=") {
            let trimmed = value.trim().trim_matches('"').trim_matches('\'');
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }

    None
}

fn read_cpu_model() -> Option<String> {
    let contents = std::fs::read_to_string("/proc/cpuinfo").ok()?;
    for line in contents.lines() {
        for key in ["model name", "Hardware"] {
            if let Some((name, value)) = line.split_once(':')
                && name.trim().eq_ignore_ascii_case(key)
            {
                let trimmed = value.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_owned());
                }
            }
        }
    }

    None
}

fn read_meminfo(field: &str) -> Option<u64> {
    let contents = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = contents.lines().find(|line| line.starts_with(field))?;
    let kilobytes: u64 = line.split_whitespace().nth(1)?.parse().ok()?;

    Some(kilobytes / 1024)
}

fn read_disk_total_gb() -> u64 {
    let Ok(entries) = std::fs::read_dir("/sys/block") else {
        return 0;
    };

    let mut bytes = 0_u64;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("loop") || name.starts_with("ram") || name.starts_with("zram") {
            continue;
        }
        let size_path = entry.path().join("size");
        let Ok(size_text) = std::fs::read_to_string(size_path) else {
            continue;
        };
        let Ok(sectors) = size_text.trim().parse::<u64>() else {
            continue;
        };
        bytes = bytes.saturating_add(sectors.saturating_mul(512));
    }

    bytes / (1024 * 1024 * 1024)
}

fn read_proc_addresses() -> BTreeSet<String> {
    let mut addresses = BTreeSet::new();
    if let Ok(contents) = std::fs::read_to_string("/proc/net/fib_trie") {
        parse_fib_trie(&contents, &mut addresses);
    }

    if let Ok(contents) = std::fs::read_to_string("/proc/net/if_inet6") {
        for line in contents.lines() {
            let Some(raw) = line.split_whitespace().next() else {
                continue;
            };
            if raw.len() != 32 {
                continue;
            }
            let mut value = 0_u128;
            let mut valid = true;
            for index in 0..8 {
                let Some(part) = raw.get(index * 4..index * 4 + 4) else {
                    valid = false;
                    break;
                };
                let Ok(group) = u16::from_str_radix(part, 16) else {
                    valid = false;
                    break;
                };
                value = (value << 16) | u128::from(group);
            }
            if valid {
                let address = Ipv6Addr::from(value);
                if !address.is_loopback() {
                    addresses.insert(address.to_string());
                }
            }
        }
    }

    addresses
}

fn parse_fib_trie(contents: &str, addresses: &mut BTreeSet<String>) {
    let mut candidate: Option<Ipv4Addr> = None;
    for line in contents.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("|-- ") {
            candidate = rest.trim().parse::<Ipv4Addr>().ok();
        } else if trimmed.starts_with("/32 host LOCAL")
            && let Some(address) = candidate.take()
            && !address.is_loopback()
        {
            addresses.insert(address.to_string());
        }
    }
}

fn fallback_addresses() -> BTreeSet<String> {
    let mut addresses = BTreeSet::new();
    if let Ok(socket) = UdpSocket::bind("0.0.0.0:0")
        && socket.connect("192.0.2.1:80").is_ok()
        && let Ok(local) = socket.local_addr()
        && !local.ip().is_loopback()
        && !local.ip().is_unspecified()
    {
        addresses.insert(local.ip().to_string());
    }

    addresses
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fib_trie_reports_non_loopback_host_addresses() {
        let fib = "Main:\n  +-- 10.0.0.0/8 2 0 2\n     |-- 10.0.0.5\n        /32 host LOCAL\n     |-- 127.0.0.1\n        /32 host LOCAL\n";
        let mut addresses = BTreeSet::new();

        parse_fib_trie(fib, &mut addresses);

        assert_eq!(addresses.into_iter().collect::<Vec<_>>(), ["10.0.0.5"]);
    }
}
