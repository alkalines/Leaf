//! Resource limits and feature quotas a server carries.

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// The resource limits applied to a server's instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceLimits {
    swap_mb: i64,
    io_weight: u16,
    cpu_percent: u32,
    cpu_threads: Option<String>,
    oom_killer: bool,
}

impl Default for ResourceLimits {
    fn default() -> Self {
        Self {
            swap_mb: 0,
            io_weight: 500,
            cpu_percent: 0,
            cpu_threads: None,
            oom_killer: true,
        }
    }
}

impl ResourceLimits {
    /// Build validated resource limits.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when swap is below `-1`, the IO
    /// weight is outside `1..=1000`, the CPU percentage exceeds `100000`, or
    /// the thread pinning string is blank.
    pub fn new(
        swap_mb: i64,
        io_weight: u16,
        cpu_percent: u32,
        cpu_threads: Option<String>,
        oom_killer: bool,
    ) -> Result<Self, DomainError> {
        if swap_mb < -1 {
            return Err(DomainError::validation("swap_mb", "must be -1 or greater"));
        }
        if !(1..=1000).contains(&io_weight) {
            return Err(DomainError::validation("io_weight", "must be 1 to 1000"));
        }
        if cpu_percent > 100_000 {
            return Err(DomainError::validation(
                "cpu_percent",
                "must be at most 100000",
            ));
        }
        if cpu_threads
            .as_deref()
            .is_some_and(|threads| threads.trim().is_empty())
        {
            return Err(DomainError::validation("cpu_threads", "blank"));
        }
        Ok(Self {
            swap_mb,
            io_weight,
            cpu_percent,
            cpu_threads,
            oom_killer,
        })
    }

    /// Swap in megabytes; `-1` means unlimited.
    #[must_use]
    pub fn swap_mb(&self) -> i64 {
        self.swap_mb
    }
    /// Whether swap is unlimited.
    #[must_use]
    pub fn swap_unlimited(&self) -> bool {
        self.swap_mb == -1
    }
    /// Relative IO weight, 1 to 1000.
    #[must_use]
    pub fn io_weight(&self) -> u16 {
        self.io_weight
    }
    /// CPU limit as a percentage.
    #[must_use]
    pub fn cpu_percent(&self) -> u32 {
        self.cpu_percent
    }
    /// Pinned CPU threads, when set.
    #[must_use]
    pub fn cpu_threads(&self) -> Option<&str> {
        self.cpu_threads.as_deref()
    }
    /// Whether the OOM killer is enabled.
    #[must_use]
    pub fn oom_killer(&self) -> bool {
        self.oom_killer
    }
}

/// The feature quotas a server carries.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeatureLimits {
    databases: u32,
    allocations: u32,
    backups: u32,
}

impl FeatureLimits {
    /// Build feature quotas.
    #[must_use]
    pub fn new(databases: u32, allocations: u32, backups: u32) -> Self {
        Self {
            databases,
            allocations,
            backups,
        }
    }

    /// Maximum databases the server may create.
    #[must_use]
    pub fn databases(&self) -> u32 {
        self.databases
    }
    /// Maximum allocations the server may hold.
    #[must_use]
    pub fn allocations(&self) -> u32 {
        self.allocations
    }
    /// Maximum backups the server may keep.
    #[must_use]
    pub fn backups(&self) -> u32 {
        self.backups
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_limits_are_accepted_and_defaults_are_zero_quotas() {
        let limits = ResourceLimits::new(-1, 500, 200, None, true).expect("valid");
        assert!(limits.swap_unlimited());
        assert_eq!(limits.cpu_percent(), 200);
        assert_eq!(FeatureLimits::default().databases(), 0);
        assert_eq!(FeatureLimits::default().allocations(), 0);
        assert_eq!(FeatureLimits::default().backups(), 0);
    }

    #[test]
    fn out_of_range_limits_are_rejected() {
        assert!(ResourceLimits::new(-2, 500, 0, None, true).is_err());
        assert!(ResourceLimits::new(0, 0, 0, None, true).is_err());
        assert!(ResourceLimits::new(0, 1001, 0, None, true).is_err());
        assert!(ResourceLimits::new(0, 500, 100_001, None, true).is_err());
        assert!(ResourceLimits::new(0, 500, 0, Some(" ".to_owned()), true).is_err());
    }
}
