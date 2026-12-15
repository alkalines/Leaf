//! One reading of an instance's resource usage.

/// What a provider measured for one instance at one instant.
#[derive(Debug, Clone, PartialEq)]
pub struct InstanceStats {
    /// The instance the reading belongs to.
    pub provider_id: String,
    /// CPU load, as a percentage of one core.
    pub cpu_percent: f64,
    /// Memory in use, in megabytes.
    pub memory_used_mb: u64,
    /// The instance's memory limit, in megabytes.
    pub memory_limit_mb: u64,
    /// Disk in use, in gigabytes.
    pub disk_used_gb: u64,
}

/// One reading of a node's resource usage.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeStats {
    /// CPU load across the node, as a percentage.
    pub cpu_percent: f64,
    /// Memory in use, in megabytes.
    pub memory_used_mb: u64,
    /// Total memory, in megabytes.
    pub memory_total_mb: u64,
    /// Disk in use, in gigabytes.
    pub disk_used_gb: u64,
    /// Total disk, in gigabytes.
    pub disk_total_gb: u64,
}
