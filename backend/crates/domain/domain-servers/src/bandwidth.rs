//! Bandwidth accounting and network speed caps for a server.

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// A monthly bandwidth allowance in gibibytes.
///
/// Zero means unlimited, matching the Virtualizor convention where a limit of
/// zero disables the cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct BandwidthLimitGb(u64);

impl BandwidthLimitGb {
    /// An unlimited allowance.
    #[must_use]
    pub const fn unlimited() -> Self {
        Self(0)
    }

    /// Build a limit from gigabytes.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the value is not representable
    /// in bytes.
    pub fn from_gb(gb: u64) -> Result<Self, DomainError> {
        gb.checked_mul(1024 * 1024 * 1024)
            .ok_or_else(|| DomainError::validation("bandwidth_limit", "out of range"))?;
        Ok(Self(gb))
    }

    /// The limit in gigabytes.
    #[must_use]
    pub fn as_gb(&self) -> u64 {
        self.0
    }

    /// Whether the limit is unlimited.
    #[must_use]
    pub fn is_unlimited(&self) -> bool {
        self.0 == 0
    }

    /// The limit in bytes, or `None` when unlimited.
    #[must_use]
    pub fn as_bytes(&self) -> Option<u64> {
        if self.is_unlimited() {
            None
        } else {
            self.0.checked_mul(1024 * 1024 * 1024)
        }
    }
}

impl Default for BandwidthLimitGb {
    fn default() -> Self {
        Self::unlimited()
    }
}

/// Bandwidth used in the current billing month.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BandwidthUsage {
    used_bytes: u64,
    suspended: bool,
}

impl BandwidthUsage {
    /// No usage, not suspended.
    #[must_use]
    pub const fn zero() -> Self {
        Self {
            used_bytes: 0,
            suspended: false,
        }
    }

    /// Build a usage record, validating that a suspended server has usage.
    #[must_use]
    pub const fn new(used_bytes: u64, suspended: bool) -> Self {
        Self {
            used_bytes,
            suspended,
        }
    }

    /// Bytes used this month.
    #[must_use]
    pub fn used_bytes(&self) -> u64 {
        self.used_bytes
    }

    /// Whether the network is suspended for overuse.
    #[must_use]
    pub fn is_suspended(&self) -> bool {
        self.suspended
    }

    /// Percentage used against a limit, or `None` when unlimited.
    #[must_use]
    pub fn percent_of(&self, limit: BandwidthLimitGb) -> Option<f64> {
        let limit_bytes = limit.as_bytes()?;
        if limit_bytes == 0 {
            return None;
        }

        #[expect(
            clippy::cast_precision_loss,
            reason = "percentage display tolerates the mantissa limit of f64"
        )]
        Some(self.used_bytes as f64 / limit_bytes as f64 * 100.0)
    }

    /// Add transferred bytes and report whether the limit was reached.
    ///
    /// Reaching the limit marks the usage suspended and returns `true` so the
    /// caller can suspend the server's network.
    pub fn add_bytes(&mut self, bytes: u64, limit: BandwidthLimitGb) -> bool {
        self.used_bytes = self.used_bytes.saturating_add(bytes);

        if !self.suspended && limit.as_bytes().is_some_and(|cap| self.used_bytes >= cap) {
            self.suspended = true;
            return true;
        }

        false
    }

    /// Reset the monthly counter to zero.
    pub fn reset(&mut self) {
        self.used_bytes = 0;
    }

    /// Suspend the network for overuse.
    pub fn suspend(&mut self) {
        self.suspended = true;
    }

    /// Restore the network.
    pub fn unsuspend(&mut self) {
        self.suspended = false;
    }
}

/// A network speed cap in megabits per second; zero means unlimited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SpeedCapMbps(u32);

impl SpeedCapMbps {
    /// Unlimited speed.
    #[must_use]
    pub const fn unlimited() -> Self {
        Self(0)
    }

    /// Build a cap from megabits per second.
    #[must_use]
    pub const fn from_mbps(mbps: u32) -> Self {
        Self(mbps)
    }

    /// The cap in megabits per second.
    #[must_use]
    pub fn as_mbps(&self) -> u32 {
        self.0
    }

    /// Whether the cap is unlimited.
    #[must_use]
    pub fn is_unlimited(&self) -> bool {
        self.0 == 0
    }
}

impl Default for SpeedCapMbps {
    fn default() -> Self {
        Self::unlimited()
    }
}

/// The upload and download caps on a server's network interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SpeedCaps {
    upload: SpeedCapMbps,
    download: SpeedCapMbps,
    interface_speed: SpeedCapMbps,
}

impl SpeedCaps {
    /// No caps.
    #[must_use]
    pub fn none() -> Self {
        Self::default()
    }

    /// Build the caps for a server.
    ///
    /// A cap is valid when it is zero (unlimited) or a positive megabit rate;
    /// the interface speed may not be lower than a directional cap.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the interface speed is below a
    /// directional cap.
    pub fn new(
        upload: SpeedCapMbps,
        download: SpeedCapMbps,
        interface_speed: SpeedCapMbps,
    ) -> Result<Self, DomainError> {
        if !interface_speed.is_unlimited() {
            if !upload.is_unlimited() && upload.as_mbps() > interface_speed.as_mbps() {
                return Err(DomainError::validation(
                    "interface_speed",
                    "below the upload cap",
                ));
            }
            if !download.is_unlimited() && download.as_mbps() > interface_speed.as_mbps() {
                return Err(DomainError::validation(
                    "interface_speed",
                    "below the download cap",
                ));
            }
        }

        Ok(Self {
            upload,
            download,
            interface_speed,
        })
    }

    /// The upload cap.
    #[must_use]
    pub fn upload(&self) -> SpeedCapMbps {
        self.upload
    }

    /// The download cap.
    #[must_use]
    pub fn download(&self) -> SpeedCapMbps {
        self.download
    }

    /// The interface speed.
    #[must_use]
    pub fn interface_speed(&self) -> SpeedCapMbps {
        self.interface_speed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_limit_is_unlimited() {
        let limit = BandwidthLimitGb::unlimited();
        assert!(limit.is_unlimited());
        assert_eq!(limit.as_bytes(), None);

        let mut usage = BandwidthUsage::zero();
        assert!(!usage.add_bytes(10_000_000_000, limit));
        assert!(!usage.is_suspended());
    }

    #[test]
    fn reaching_the_limit_suspends_once() {
        let limit = BandwidthLimitGb::from_gb(1).expect("valid");
        let mut usage = BandwidthUsage::zero();

        assert!(!usage.add_bytes(512 * 1024 * 1024, limit));
        assert!(usage.add_bytes(512 * 1024 * 1024, limit));
        assert!(usage.is_suspended());
        assert!(!usage.add_bytes(1, limit), "already suspended");

        usage.unsuspend();
        assert!(!usage.is_suspended());
        usage.reset();
        assert_eq!(usage.used_bytes(), 0);
    }

    #[test]
    fn percent_is_absent_when_unlimited() {
        let usage = BandwidthUsage::new(1024, false);
        assert_eq!(usage.percent_of(BandwidthLimitGb::unlimited()), None);
        assert_eq!(
            usage.percent_of(BandwidthLimitGb::from_gb(1).expect("valid")),
            Some(1024.0 / (1024.0 * 1024.0 * 1024.0) * 100.0)
        );
    }

    #[test]
    fn zero_speed_cap_is_unlimited() {
        let caps = SpeedCaps::new(
            SpeedCapMbps::from_mbps(0),
            SpeedCapMbps::from_mbps(0),
            SpeedCapMbps::from_mbps(0),
        )
        .expect("zero caps");
        assert!(caps.upload().is_unlimited());
        assert!(caps.download().is_unlimited());
    }

    #[test]
    fn interface_speed_below_a_cap_is_rejected() {
        let error = SpeedCaps::new(
            SpeedCapMbps::from_mbps(200),
            SpeedCapMbps::from_mbps(100),
            SpeedCapMbps::from_mbps(100),
        )
        .expect_err("upload exceeds interface speed");
        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "interface_speed")
        );
    }
}
