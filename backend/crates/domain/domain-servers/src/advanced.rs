//! Advanced VM configuration: boot order, CPU topology, NUMA, disk and memory settings.
//!
//! Every field carries its own invariant, so a configuration built through the
//! setters on [`crate::Server`] always holds values the node can apply. Values
//! outside the closed sets are rejected with [`DomainError::Validation`].

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// A device the firmware may boot from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BootDevice {
    /// The primary disk.
    Disk,
    /// The attached CD-ROM image.
    CdRom,
    /// Network boot.
    Network,
}

impl BootDevice {
    /// Every boot device, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 3] {
        [Self::Disk, Self::CdRom, Self::Network]
    }

    /// The wire form of the device.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Disk => "disk",
            Self::CdRom => "cdrom",
            Self::Network => "network",
        }
    }
}

/// The CPU emulation mode a node supports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CpuMode {
    /// Pass the host CPU through unchanged.
    HostPassthrough,
    /// Expose the closest named host CPU model.
    HostModel,
    /// A named custom CPU model.
    Custom(String),
}

impl CpuMode {
    /// Build a custom mode, rejecting a blank model name.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the model name is blank.
    pub fn custom(model: String) -> Result<Self, DomainError> {
        if model.trim().is_empty() {
            return Err(DomainError::validation("cpu_mode", "blank custom model"));
        }

        Ok(Self::Custom(model))
    }

    /// The wire form of the mode.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::HostPassthrough => "host-passthrough",
            Self::HostModel => "host-model",
            Self::Custom(model) => model,
        }
    }
}

/// The disk cache mode a node supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiskCacheMode {
    /// No host cache.
    None,
    /// Write through the host cache.
    WriteThrough,
    /// Write back through the host cache.
    WriteBack,
    /// Bypass the host cache for reads and writes.
    DirectSync,
    /// Allow unsafe cache behavior.
    Unsafe,
}

impl DiskCacheMode {
    /// Every cache mode, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 5] {
        [
            Self::None,
            Self::WriteThrough,
            Self::WriteBack,
            Self::DirectSync,
            Self::Unsafe,
        ]
    }

    /// The wire form of the mode.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::WriteThrough => "writethrough",
            Self::WriteBack => "writeback",
            Self::DirectSync => "directsync",
            Self::Unsafe => "unsafe",
        }
    }
}

/// The disk I/O mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IoMode {
    /// Thread-based I/O.
    Threads,
    /// Native asynchronous I/O.
    Native,
}

impl IoMode {
    /// Every I/O mode, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 2] {
        [Self::Threads, Self::Native]
    }

    /// The wire form of the mode.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Threads => "threads",
            Self::Native => "native",
        }
    }
}

/// A memory overcommit ratio, stored in percent so equality stays exact.
///
/// `100` means no overcommit (`1.0`); the ratio must be at least `1.0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct OvercommitRatio(u16);

impl OvercommitRatio {
    /// No overcommit, the default.
    #[must_use]
    pub const fn none() -> Self {
        Self(100)
    }

    /// Build a ratio from a percentage (`150` is `1.5x`).
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the percentage is below 100.
    pub fn from_percent(percent: u16) -> Result<Self, DomainError> {
        if percent < 100 {
            return Err(DomainError::validation(
                "memory_overcommit",
                "ratio must be at least 1",
            ));
        }

        Ok(Self(percent))
    }

    /// Build a ratio from a floating point multiplier, rejecting values below 1.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the ratio is below 1, not finite,
    /// or too large to represent in percent.
    pub fn from_ratio(ratio: f64) -> Result<Self, DomainError> {
        if !ratio.is_finite() || ratio < 1.0 {
            return Err(DomainError::validation(
                "memory_overcommit",
                "ratio must be at least 1",
            ));
        }

        let percent = (ratio * 100.0).round();
        if percent > f64::from(u16::MAX) {
            return Err(DomainError::validation(
                "memory_overcommit",
                "ratio is out of range",
            ));
        }

        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the value is finite, at least 100, and bounded by u16::MAX above"
        )]
        Ok(Self(percent as u16))
    }

    /// The percentage value (`150` for `1.5x`).
    #[must_use]
    pub fn percent(&self) -> u16 {
        self.0
    }

    /// The ratio as a floating point multiplier.
    #[must_use]
    pub fn ratio(&self) -> f64 {
        f64::from(self.0) / 100.0
    }
}

impl Default for OvercommitRatio {
    fn default() -> Self {
        Self::none()
    }
}

/// The sockets, cores per socket, and threads per core of a virtual CPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CpuTopology {
    sockets: u16,
    cores_per_socket: u16,
    threads_per_core: u16,
}

impl CpuTopology {
    /// Build a topology that matches `total_cores` exactly.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a factor is zero or the product
    /// does not equal the server's CPU count.
    pub fn matching(
        total_cores: u32,
        sockets: u16,
        cores_per_socket: u16,
        threads_per_core: u16,
    ) -> Result<Self, DomainError> {
        if sockets == 0 || cores_per_socket == 0 || threads_per_core == 0 {
            return Err(DomainError::validation(
                "cpu_topology",
                "each factor must be positive",
            ));
        }

        let product =
            u32::from(sockets) * u32::from(cores_per_socket) * u32::from(threads_per_core);
        if product != total_cores {
            return Err(DomainError::validation(
                "cpu_topology",
                "sockets, cores, and threads must multiply to the CPU count",
            ));
        }

        Ok(Self {
            sockets,
            cores_per_socket,
            threads_per_core,
        })
    }

    /// The number of CPU sockets.
    #[must_use]
    pub fn sockets(&self) -> u16 {
        self.sockets
    }

    /// The cores in each socket.
    #[must_use]
    pub fn cores_per_socket(&self) -> u16 {
        self.cores_per_socket
    }

    /// The hardware threads in each core.
    #[must_use]
    pub fn threads_per_core(&self) -> u16 {
        self.threads_per_core
    }
}

/// NUMA configuration: whether it is enabled and the optional node placement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct NumaConfig {
    enabled: bool,
    node: Option<u8>,
}

impl NumaConfig {
    /// Build a NUMA configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a node placement is given while
    /// NUMA is disabled.
    pub fn new(enabled: bool, node: Option<u8>) -> Result<Self, DomainError> {
        if node.is_some() && !enabled {
            return Err(DomainError::validation(
                "numa",
                "node placement requires NUMA enabled",
            ));
        }

        Ok(Self { enabled, node })
    }

    /// Whether NUMA is enabled.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// The node placement, when set.
    #[must_use]
    pub fn node(&self) -> Option<u8> {
        self.node
    }
}

/// The CD-ROM slots a server exposes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CdRomSlot {
    /// The first CD-ROM drive.
    Primary,
    /// The second CD-ROM drive.
    Secondary,
}

impl CdRomSlot {
    /// Every slot, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 2] {
        [Self::Primary, Self::Secondary]
    }

    /// The wire form of the slot.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Secondary => "secondary",
        }
    }
}

/// The tunables an administrator sets on an existing server.
///
/// Defaults are the values a freshly created server starts with: disk boot,
/// host CPU model, no pinning or NUMA, no disk limits, no overcommit, and MAC
/// anti-spoofing enabled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AdvancedConfig {
    boot_order: Vec<BootDevice>,
    cpu_mode: CpuMode,
    cpu_topology: Option<CpuTopology>,
    cpu_pinning: Vec<u16>,
    numa: NumaConfig,
    disk_cache: DiskCacheMode,
    io_mode: IoMode,
    iops_limit: Option<u32>,
    disk_bandwidth_limit_mbps: Option<u32>,
    memory_overcommit: OvercommitRatio,
    mac_anti_spoofing: bool,
    cdrom_primary: Option<uuid::Uuid>,
    cdrom_secondary: Option<uuid::Uuid>,
}

impl Default for AdvancedConfig {
    fn default() -> Self {
        Self {
            boot_order: vec![BootDevice::Disk],
            cpu_mode: CpuMode::HostModel,
            cpu_topology: None,
            cpu_pinning: Vec::new(),
            numa: NumaConfig::default(),
            disk_cache: DiskCacheMode::None,
            io_mode: IoMode::Threads,
            iops_limit: None,
            disk_bandwidth_limit_mbps: None,
            memory_overcommit: OvercommitRatio::none(),
            mac_anti_spoofing: true,
            cdrom_primary: None,
            cdrom_secondary: None,
        }
    }
}

impl AdvancedConfig {
    /// The boot order, first device first.
    #[must_use]
    pub fn boot_order(&self) -> &[BootDevice] {
        &self.boot_order
    }

    /// Replace the boot order, rejecting empty lists and duplicates.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the list is empty or repeats a
    /// device.
    pub fn set_boot_order(&mut self, order: Vec<BootDevice>) -> Result<(), DomainError> {
        if order.is_empty() {
            return Err(DomainError::validation("boot_order", "empty"));
        }

        for (index, device) in order.iter().enumerate() {
            if order[..index].contains(device) {
                return Err(DomainError::validation("boot_order", "duplicate device"));
            }
        }

        self.boot_order = order;
        Ok(())
    }

    /// The CPU mode.
    #[must_use]
    pub fn cpu_mode(&self) -> &CpuMode {
        &self.cpu_mode
    }

    /// Replace the CPU mode.
    pub fn set_cpu_mode(&mut self, mode: CpuMode) {
        self.cpu_mode = mode;
    }

    /// The CPU topology, when set.
    #[must_use]
    pub fn cpu_topology(&self) -> Option<CpuTopology> {
        self.cpu_topology
    }

    /// Set the CPU topology for a server with `total_cores` cores.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the topology does not match the
    /// CPU count.
    pub fn set_cpu_topology(
        &mut self,
        total_cores: u32,
        sockets: u16,
        cores_per_socket: u16,
        threads_per_core: u16,
    ) -> Result<(), DomainError> {
        self.cpu_topology = Some(CpuTopology::matching(
            total_cores,
            sockets,
            cores_per_socket,
            threads_per_core,
        )?);
        Ok(())
    }

    /// Clear the explicit CPU topology.
    pub fn clear_cpu_topology(&mut self) {
        self.cpu_topology = None;
    }

    /// The host core indices the server is pinned to.
    #[must_use]
    pub fn cpu_pinning(&self) -> &[u16] {
        &self.cpu_pinning
    }

    /// Pin the server to host core indices, each within the node's core count.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when an index is outside the node's
    /// core count or repeated.
    pub fn set_cpu_pinning(
        &mut self,
        indices: Vec<u16>,
        node_cores: u16,
    ) -> Result<(), DomainError> {
        if node_cores == 0 {
            return Err(DomainError::validation("cpu_pinning", "node has no cores"));
        }

        for (index, core) in indices.iter().enumerate() {
            if *core >= node_cores {
                return Err(DomainError::validation(
                    "cpu_pinning",
                    "core index out of range",
                ));
            }
            if indices[..index].contains(core) {
                return Err(DomainError::validation(
                    "cpu_pinning",
                    "duplicate core index",
                ));
            }
        }

        self.cpu_pinning = indices;
        Ok(())
    }

    /// The NUMA configuration.
    #[must_use]
    pub fn numa(&self) -> NumaConfig {
        self.numa
    }

    /// Replace the NUMA configuration.
    pub fn set_numa(&mut self, numa: NumaConfig) {
        self.numa = numa;
    }

    /// The disk cache mode.
    #[must_use]
    pub fn disk_cache(&self) -> DiskCacheMode {
        self.disk_cache
    }

    /// Replace the disk cache mode.
    pub fn set_disk_cache(&mut self, mode: DiskCacheMode) {
        self.disk_cache = mode;
    }

    /// The disk I/O mode.
    #[must_use]
    pub fn io_mode(&self) -> IoMode {
        self.io_mode
    }

    /// Replace the disk I/O mode.
    pub fn set_io_mode(&mut self, mode: IoMode) {
        self.io_mode = mode;
    }

    /// The disk IOPS limit, when set.
    #[must_use]
    pub fn iops_limit(&self) -> Option<u32> {
        self.iops_limit
    }

    /// Set or clear the disk IOPS limit; zero is rejected as invalid.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the limit is zero.
    pub fn set_iops_limit(&mut self, limit: Option<u32>) -> Result<(), DomainError> {
        if limit == Some(0) {
            return Err(DomainError::validation("iops_limit", "must be positive"));
        }

        self.iops_limit = limit;
        Ok(())
    }

    /// The disk bandwidth limit in Mbps, when set.
    #[must_use]
    pub fn disk_bandwidth_limit_mbps(&self) -> Option<u32> {
        self.disk_bandwidth_limit_mbps
    }

    /// Set or clear the disk bandwidth limit; zero is rejected as invalid.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the limit is zero.
    pub fn set_disk_bandwidth_limit_mbps(&mut self, limit: Option<u32>) -> Result<(), DomainError> {
        if limit == Some(0) {
            return Err(DomainError::validation(
                "disk_bandwidth_limit",
                "must be positive",
            ));
        }

        self.disk_bandwidth_limit_mbps = limit;
        Ok(())
    }

    /// The memory overcommit ratio.
    #[must_use]
    pub fn memory_overcommit(&self) -> OvercommitRatio {
        self.memory_overcommit
    }

    /// Replace the memory overcommit ratio.
    pub fn set_memory_overcommit(&mut self, ratio: OvercommitRatio) {
        self.memory_overcommit = ratio;
    }

    /// Whether MAC anti-spoofing is enabled.
    #[must_use]
    pub fn mac_anti_spoofing(&self) -> bool {
        self.mac_anti_spoofing
    }

    /// Enable or disable MAC anti-spoofing.
    pub fn set_mac_anti_spoofing(&mut self, enabled: bool) {
        self.mac_anti_spoofing = enabled;
    }

    /// The ISO attached to a CD-ROM slot, when any.
    #[must_use]
    pub fn cdrom(&self, slot: CdRomSlot) -> Option<uuid::Uuid> {
        match slot {
            CdRomSlot::Primary => self.cdrom_primary,
            CdRomSlot::Secondary => self.cdrom_secondary,
        }
    }

    /// Attach an ISO to a slot, rejecting an occupied slot.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the slot already holds an ISO.
    pub fn attach_cdrom(&mut self, slot: CdRomSlot, iso_id: uuid::Uuid) -> Result<(), DomainError> {
        let target = match slot {
            CdRomSlot::Primary => &mut self.cdrom_primary,
            CdRomSlot::Secondary => &mut self.cdrom_secondary,
        };

        if let Some(existing) = target {
            if *existing == iso_id {
                return Ok(());
            }
            return Err(DomainError::conflict(format!(
                "the {slot} cd-rom slot already holds an iso",
                slot = slot.as_str()
            )));
        }

        *target = Some(iso_id);
        Ok(())
    }

    /// Detach the ISO from a slot.
    pub fn detach_cdrom(&mut self, slot: CdRomSlot) {
        match slot {
            CdRomSlot::Primary => self.cdrom_primary = None,
            CdRomSlot::Secondary => self.cdrom_secondary = None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boot_order_rejects_empty_and_duplicates() {
        let mut config = AdvancedConfig::default();

        assert!(config.set_boot_order(vec![]).is_err());
        assert!(
            config
                .set_boot_order(vec![BootDevice::Disk, BootDevice::Disk])
                .is_err()
        );
        config
            .set_boot_order(vec![BootDevice::Disk, BootDevice::CdRom])
            .expect("distinct devices are accepted");
        assert_eq!(config.boot_order(), &[BootDevice::Disk, BootDevice::CdRom]);
    }

    #[test]
    fn topology_must_match_cpu_count() {
        let mut config = AdvancedConfig::default();

        config.set_cpu_topology(4, 2, 2, 1).expect("2 * 2 * 1 is 4");
        let error = config
            .set_cpu_topology(4, 2, 3, 1)
            .expect_err("2 * 3 * 1 is not 4");
        assert!(matches!(error, DomainError::Validation { field, .. } if field == "cpu_topology"));
    }

    #[test]
    fn pinning_rejects_out_of_range_and_duplicate_cores() {
        let mut config = AdvancedConfig::default();

        let error = config
            .set_cpu_pinning(vec![0, 8], 8)
            .expect_err("core 8 is outside 0..8");
        assert!(matches!(error, DomainError::Validation { field, .. } if field == "cpu_pinning"));

        let error = config
            .set_cpu_pinning(vec![1, 1], 8)
            .expect_err("duplicate index");
        assert!(matches!(error, DomainError::Validation { field, .. } if field == "cpu_pinning"));

        config.set_cpu_pinning(vec![0, 3], 8).expect("in range");
        assert_eq!(config.cpu_pinning(), &[0, 3]);
    }

    #[test]
    fn overcommit_below_one_is_rejected() {
        assert!(OvercommitRatio::from_percent(99).is_err());
        assert!(OvercommitRatio::from_ratio(0.5).is_err());
        assert_eq!(
            OvercommitRatio::from_ratio(1.5).expect("valid").ratio(),
            1.5
        );
    }

    #[test]
    fn numa_placement_requires_enabled() {
        assert!(NumaConfig::new(false, Some(1)).is_err());
        let numa = NumaConfig::new(true, Some(1)).expect("enabled with placement");
        assert!(numa.enabled());
        assert_eq!(numa.node(), Some(1));
    }

    #[test]
    fn cdrom_slot_rejects_a_second_iso() {
        let mut config = AdvancedConfig::default();
        let first = uuid::Uuid::now_v7();
        let second = uuid::Uuid::now_v7();

        config
            .attach_cdrom(CdRomSlot::Primary, first)
            .expect("first iso");
        config
            .attach_cdrom(CdRomSlot::Primary, first)
            .expect("same iso is idempotent");
        let error = config
            .attach_cdrom(CdRomSlot::Primary, second)
            .expect_err("slot is occupied");
        assert!(matches!(error, DomainError::Conflict(_)));

        config.detach_cdrom(CdRomSlot::Primary);
        assert_eq!(config.cdrom(CdRomSlot::Primary), None);
    }

    #[test]
    fn invalid_disk_limits_are_rejected() {
        let mut config = AdvancedConfig::default();
        assert!(config.set_iops_limit(Some(0)).is_err());
        assert!(config.set_disk_bandwidth_limit_mbps(Some(0)).is_err());
        config.set_iops_limit(Some(500)).expect("positive");
        assert_eq!(config.iops_limit(), Some(500));
    }
}
