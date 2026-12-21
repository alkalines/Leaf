//! Selected host facts: a validating value object, its read-only source port,
//! and the `sysinfo` reader the deployment wires behind it.

use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use sysinfo::{Networks, System};

use crate::error::{HostFactsError, validation};

/// A three-sample load average.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "LoadAverageWire", into = "LoadAverageWire")]
pub struct LoadAverage {
    one: f64,
    five: f64,
    fifteen: f64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LoadAverageWire {
    one: f64,
    five: f64,
    fifteen: f64,
}

impl LoadAverage {
    /// Build a load average from its three non-negative samples.
    ///
    /// # Errors
    ///
    /// Returns [`HostFactsError::Validation`] naming the sample when a value
    /// is negative or not finite.
    pub fn new(one: f64, five: f64, fifteen: f64) -> Result<Self, HostFactsError> {
        for (field, value) in [("one", one), ("five", five), ("fifteen", fifteen)] {
            if !value.is_finite() || value < 0.0 {
                return Err(validation(
                    field,
                    format!("load average {value} must be a non-negative number"),
                ));
            }
        }
        Ok(Self { one, five, fifteen })
    }

    /// The one-minute sample.
    #[must_use]
    pub fn one(&self) -> f64 {
        self.one
    }

    /// The five-minute sample.
    #[must_use]
    pub fn five(&self) -> f64 {
        self.five
    }

    /// The fifteen-minute sample.
    #[must_use]
    pub fn fifteen(&self) -> f64 {
        self.fifteen
    }
}

impl TryFrom<LoadAverageWire> for LoadAverage {
    type Error = HostFactsError;

    fn try_from(wire: LoadAverageWire) -> Result<Self, Self::Error> {
        Self::new(wire.one, wire.five, wire.fifteen)
    }
}

impl From<LoadAverage> for LoadAverageWire {
    fn from(average: LoadAverage) -> Self {
        Self {
            one: average.one,
            five: average.five,
            fifteen: average.fifteen,
        }
    }
}

/// The selected host facts the node reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "HostFactsWire", into = "HostFactsWire")]
pub struct HostFacts {
    cpu_percent: f32,
    load_average: LoadAverage,
    memory_total_mb: u64,
    memory_used_mb: u64,
    addresses: Vec<String>,
    kernel: String,
    arch: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct HostFactsWire {
    cpu_percent: f32,
    load_average: LoadAverage,
    memory_total_mb: u64,
    memory_used_mb: u64,
    addresses: Vec<String>,
    kernel: String,
    arch: String,
}

impl HostFacts {
    /// Build host facts after validating every field.
    ///
    /// Addresses are parsed and stored in their canonical text form without
    /// duplicates, so the panel sees one stable representation per address.
    ///
    /// # Errors
    ///
    /// Returns [`HostFactsError::Validation`] naming the first invalid field:
    /// a CPU percentage outside `0..=100`, used memory above total memory, an
    /// address that is not an IP address, or a blank kernel or architecture.
    pub fn new(
        cpu_percent: f32,
        load_average: LoadAverage,
        memory_total_mb: u64,
        memory_used_mb: u64,
        addresses: Vec<String>,
        kernel: impl Into<String>,
        arch: impl Into<String>,
    ) -> Result<Self, HostFactsError> {
        if !cpu_percent.is_finite() || !(0.0..=100.0).contains(&cpu_percent) {
            return Err(validation(
                "cpu_percent",
                format!("{cpu_percent} is not a percentage between 0 and 100"),
            ));
        }
        if memory_used_mb > memory_total_mb {
            return Err(validation(
                "memory_used_mb",
                format!("{memory_used_mb} MB exceeds the {memory_total_mb} MB total"),
            ));
        }
        let mut normalized: Vec<String> = Vec::with_capacity(addresses.len());
        for address in addresses {
            let parsed: IpAddr = address.parse().map_err(|_| {
                validation("addresses", format!("`{address}` is not an IP address"))
            })?;
            let canonical = parsed.to_string();
            if !normalized.contains(&canonical) {
                normalized.push(canonical);
            }
        }
        let kernel = validate_text("kernel", &kernel.into())?;
        let arch = validate_text("arch", &arch.into())?;
        Ok(Self {
            cpu_percent,
            load_average,
            memory_total_mb,
            memory_used_mb,
            addresses: normalized,
            kernel,
            arch,
        })
    }

    /// The current global CPU usage percentage.
    #[must_use]
    pub fn cpu_percent(&self) -> f32 {
        self.cpu_percent
    }

    /// The host load average.
    #[must_use]
    pub fn load_average(&self) -> LoadAverage {
        self.load_average
    }

    /// Total host memory in mebibytes.
    #[must_use]
    pub fn memory_total_mb(&self) -> u64 {
        self.memory_total_mb
    }

    /// Used host memory in mebibytes.
    #[must_use]
    pub fn memory_used_mb(&self) -> u64 {
        self.memory_used_mb
    }

    /// The canonical host addresses.
    #[must_use]
    pub fn addresses(&self) -> &[String] {
        &self.addresses
    }

    /// The running kernel version.
    #[must_use]
    pub fn kernel(&self) -> &str {
        &self.kernel
    }

    /// The host CPU architecture.
    #[must_use]
    pub fn arch(&self) -> &str {
        &self.arch
    }
}

impl TryFrom<HostFactsWire> for HostFacts {
    type Error = HostFactsError;

    fn try_from(wire: HostFactsWire) -> Result<Self, Self::Error> {
        Self::new(
            wire.cpu_percent,
            wire.load_average,
            wire.memory_total_mb,
            wire.memory_used_mb,
            wire.addresses,
            wire.kernel,
            wire.arch,
        )
    }
}

impl From<HostFacts> for HostFactsWire {
    fn from(facts: HostFacts) -> Self {
        Self {
            cpu_percent: facts.cpu_percent,
            load_average: facts.load_average,
            memory_total_mb: facts.memory_total_mb,
            memory_used_mb: facts.memory_used_mb,
            addresses: facts.addresses,
            kernel: facts.kernel,
            arch: facts.arch,
        }
    }
}

fn validate_text(field: &str, value: &str) -> Result<String, HostFactsError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(validation(field, "must not be blank"));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(validation(field, "must not contain control characters"));
    }
    Ok(trimmed.to_owned())
}

/// The read-only port the host facts service reads from.
///
/// Implementations must not write host state or open network listeners; tests
/// substitute a fake that returns canned facts or a canned failure.
#[async_trait]
pub trait HostFactsSource: Send + Sync {
    /// Read the selected host facts.
    ///
    /// # Errors
    ///
    /// Returns [`HostFactsError::Unavailable`] when the host cannot report
    /// them.
    async fn facts(&self) -> Result<HostFacts, HostFactsError>;
}

/// Reads selected host facts from the running host with `sysinfo`.
pub struct SystemHostFacts {
    system: Arc<Mutex<System>>,
    networks: Arc<Mutex<Networks>>,
}

impl SystemHostFacts {
    /// Start a reader with an initial memory, CPU, and interface sample.
    ///
    /// # Errors
    ///
    /// Returns [`HostFactsError::Unavailable`] when the host interfaces cannot
    /// be enumerated.
    pub fn new() -> Result<Self, HostFactsError> {
        let mut system = System::new().map_err(|error| HostFactsError::Unavailable {
            reason: format!("cannot read host system: {error}"),
        })?;
        system.refresh_memory();
        system.refresh_cpu_usage();
        let networks =
            Networks::new_with_refreshed_list().map_err(|error| HostFactsError::Unavailable {
                reason: format!("cannot read host interfaces: {error}"),
            })?;
        Ok(Self {
            system: Arc::new(Mutex::new(system)),
            networks: Arc::new(Mutex::new(networks)),
        })
    }
}

#[async_trait]
impl HostFactsSource for SystemHostFacts {
    async fn facts(&self) -> Result<HostFacts, HostFactsError> {
        let system = Arc::clone(&self.system);
        let networks = Arc::clone(&self.networks);
        tokio::task::spawn_blocking(move || read_facts(&system, &networks))
            .await
            .map_err(|error| HostFactsError::Unavailable {
                reason: format!("host facts reader failed: {error}"),
            })?
    }
}

fn read_facts(
    system: &Mutex<System>,
    networks: &Mutex<Networks>,
) -> Result<HostFacts, HostFactsError> {
    let load = System::load_average().map_err(|error| HostFactsError::Unavailable {
        reason: format!("cannot read load average: {error}"),
    })?;
    let load_average = LoadAverage::new(load.one, load.five, load.fifteen)?;
    let kernel = System::kernel_version().map_err(|error| HostFactsError::Unavailable {
        reason: format!("cannot read kernel version: {error}"),
    })?;
    let arch = System::cpu_arch();

    let (cpu_percent, memory_total_mb, memory_used_mb) = {
        let mut guard = system.lock().unwrap_or_else(PoisonError::into_inner);
        guard.refresh_memory();
        guard.refresh_cpu_usage();
        let total_bytes = guard.total_memory();
        let used_bytes = guard.used_memory().min(total_bytes);
        (
            guard.global_cpu_usage(),
            total_bytes / (1024 * 1024),
            used_bytes / (1024 * 1024),
        )
    };

    let addresses = {
        let mut guard = networks.lock().unwrap_or_else(PoisonError::into_inner);
        guard.refresh(true);
        guard
            .values()
            .flat_map(|interface| {
                interface
                    .ip_networks()
                    .iter()
                    .map(|network| network.addr.to_string())
            })
            .collect::<Vec<_>>()
    };

    HostFacts::new(
        cpu_percent,
        load_average,
        memory_total_mb,
        memory_used_mb,
        addresses,
        kernel,
        arch,
    )
}
