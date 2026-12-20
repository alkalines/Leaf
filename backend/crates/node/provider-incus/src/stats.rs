//! Parsing Incus instance and state responses into one stats reading.

use std::time::Instant;

use agent_core::stats::InstanceStats;
use serde_json::Value;

/// The configured memory limit, or the state total when no limit is recorded.
fn memory_limit_mb(instance: &Value, state: &Value) -> u64 {
    let configured = instance
        .pointer("/metadata/config/limits.memory")
        .and_then(Value::as_str)
        .and_then(parse_memory_mb);
    if let Some(limit) = configured {
        return limit;
    }

    state
        .pointer("/metadata/memory/total")
        .and_then(Value::as_u64)
        .map_or(0, |bytes| bytes / (1024 * 1024))
}

/// Parse an Incus memory size such as `1024MiB` or `2GiB` into megabytes.
fn parse_memory_mb(text: &str) -> Option<u64> {
    let text = text.trim();
    if let Some(value) = text.strip_suffix("MiB") {
        return value.trim().parse().ok();
    }
    if let Some(value) = text.strip_suffix("GiB") {
        return value.trim().parse::<u64>().ok().map(|gib| gib * 1024);
    }
    if let Some(value) = text.strip_suffix("MB") {
        return value.trim().parse().ok();
    }
    text.parse().ok()
}

/// The CPU usage counter in nanoseconds, when Incus reports one.
pub(crate) fn cpu_usage(state: &Value) -> Option<u64> {
    state
        .pointer("/metadata/cpu/usage")
        .and_then(Value::as_i64)
        .filter(|usage| *usage >= 0)
        .and_then(|usage| u64::try_from(usage).ok())
}

/// The CPU percentage between two cumulative usage readings.
#[expect(
    clippy::cast_precision_loss,
    reason = "CPU counters and durations exceed 2^53, but a percentage reading does not need exact integer precision"
)]
pub(crate) fn cpu_percent(previous: (u64, Instant), current: u64, now: Instant) -> f64 {
    let elapsed = now.duration_since(previous.1).as_nanos();
    if elapsed == 0 || current <= previous.0 {
        return 0.0;
    }
    let delta = current - previous.0;
    (delta as f64 / elapsed as f64) * 100.0
}

/// The first global IPv4 address on a non-loopback interface.
pub(crate) fn guest_ip(state: &Value) -> Option<String> {
    let network = state.pointer("/metadata/network")?.as_object()?;
    for (name, interface) in network {
        if name == "lo" {
            continue;
        }
        let Some(addresses) = interface.get("addresses").and_then(Value::as_array) else {
            continue;
        };
        for address in addresses {
            let family = address.get("family").and_then(Value::as_str);
            let scope = address.get("scope").and_then(Value::as_str);
            let value = address.get("address").and_then(Value::as_str);
            if family == Some("inet")
                && scope == Some("global")
                && value.is_some_and(|value| value != "127.0.0.1")
            {
                return value.map(str::to_owned);
            }
        }
    }
    None
}

/// The bytes read from the state's memory counter.
fn memory_used_mb(state: &Value) -> u64 {
    state
        .pointer("/metadata/memory/usage")
        .and_then(Value::as_u64)
        .map_or(0, |bytes| bytes / (1024 * 1024))
}

/// The bytes used across the state's disks, in gigabytes.
fn disk_used_gb(state: &Value) -> u64 {
    let Some(disks) = state.pointer("/metadata/disk").and_then(Value::as_object) else {
        return 0;
    };
    let bytes: u64 = disks
        .values()
        .filter_map(|disk| disk.get("usage").and_then(Value::as_u64))
        .sum();
    bytes / (1024 * 1024 * 1024)
}

/// The network counters across every interface.
fn network_bytes(state: &Value) -> (u64, u64) {
    let Some(interfaces) = state
        .pointer("/metadata/network")
        .and_then(Value::as_object)
    else {
        return (0, 0);
    };
    let mut rx = 0;
    let mut tx = 0;
    for interface in interfaces.values() {
        if let Some(counters) = interface.get("counters") {
            rx += counters
                .get("bytes_received")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            tx += counters
                .get("bytes_sent")
                .and_then(Value::as_u64)
                .unwrap_or(0);
        }
    }
    (rx, tx)
}

/// Build one reading from the instance and state envelopes.
pub(crate) fn build_stats(
    provider_id: &str,
    instance: &Value,
    state: &Value,
    cpu_percent: f64,
) -> InstanceStats {
    let (rx_bytes, tx_bytes) = network_bytes(state);
    InstanceStats {
        provider_id: provider_id.to_owned(),
        cpu_percent,
        memory_used_mb: memory_used_mb(state),
        memory_limit_mb: memory_limit_mb(instance, state).max(1),
        disk_used_gb: disk_used_gb(state),
        rx_bytes,
        tx_bytes,
        guest_ip: guest_ip(state),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_memory_limits() {
        assert_eq!(parse_memory_mb("1024MiB"), Some(1024));
        assert_eq!(parse_memory_mb("2GiB"), Some(2048));
        assert_eq!(parse_memory_mb("512MB"), Some(512));
    }

    #[test]
    fn reads_usage_and_guest_ip_from_state() {
        let instance = json!({
            "metadata": { "config": { "limits.memory": "1024MiB" } },
        });
        let state = json!({
            "metadata": {
                "cpu": { "usage": 2_000_000_000u64 },
                "memory": { "usage": 268_435_456u64, "total": 1_073_741_824u64 },
                "disk": { "root": { "usage": 2_147_483_648u64 } },
                "network": {
                    "lo": { "addresses": [{ "family": "inet", "address": "127.0.0.1", "scope": "local" }] },
                    "eth0": {
                        "addresses": [{ "family": "inet", "address": "10.210.0.149", "scope": "global" }],
                        "counters": { "bytes_received": 810, "bytes_sent": 1752 }
                    }
                }
            }
        });

        let reading = build_stats("vm-1", &instance, &state, 12.5);

        assert_eq!(reading.memory_used_mb, 256);
        assert_eq!(reading.memory_limit_mb, 1024);
        assert_eq!(reading.disk_used_gb, 2);
        assert_eq!(reading.rx_bytes, 810);
        assert_eq!(reading.tx_bytes, 1752);
        assert_eq!(reading.guest_ip.as_deref(), Some("10.210.0.149"));
        assert!((reading.cpu_percent - 12.5).abs() < f64::EPSILON);
    }

    #[test]
    fn negative_cpu_usage_is_unavailable() {
        let state = json!({ "metadata": { "cpu": { "usage": -1 } } });
        assert_eq!(cpu_usage(&state), None);
    }
}
