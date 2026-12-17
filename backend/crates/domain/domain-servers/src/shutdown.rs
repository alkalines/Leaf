//! Self-shutdown scheduling: the time at which a server powers itself off.

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// A daily self-shutdown time in UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SelfShutdown {
    hour: u8,
    minute: u8,
}

impl SelfShutdown {
    /// Build a self-shutdown time.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the hour is past 23 or the
    /// minute is past 59.
    pub fn new(hour: u8, minute: u8) -> Result<Self, DomainError> {
        if hour > 23 {
            return Err(DomainError::validation(
                "self_shutdown",
                "hour out of range",
            ));
        }
        if minute > 59 {
            return Err(DomainError::validation(
                "self_shutdown",
                "minute out of range",
            ));
        }

        Ok(Self { hour, minute })
    }

    /// The hour of the day (0..=23).
    #[must_use]
    pub fn hour(&self) -> u8 {
        self.hour
    }

    /// The minute of the hour (0..=59).
    #[must_use]
    pub fn minute(&self) -> u8 {
        self.minute
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_time_is_kept() {
        let at = SelfShutdown::new(23, 30).expect("valid time");
        assert_eq!(at.hour(), 23);
        assert_eq!(at.minute(), 30);
    }

    #[test]
    fn out_of_range_time_is_rejected() {
        assert!(SelfShutdown::new(24, 0).is_err());
        assert!(SelfShutdown::new(12, 60).is_err());
    }
}
