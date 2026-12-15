//! The clock port.
//!
//! Liveness stamps and timestamps read the time through this port so tests can
//! drive time with [`FixedClock`] instead of sleeping. Production code uses
//! [`SystemClock`].

use jiff::Timestamp;

/// Source of the current time.
pub trait Clock: Send + Sync {
    /// The current instant, in UTC.
    fn now(&self) -> Timestamp;
}

/// The host clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }
}

#[cfg(feature = "fakes")]
pub use crate::fakes::FixedClock;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_clock_moves_forward() {
        let clock = SystemClock;
        let first = clock.now();
        let second = clock.now();

        assert!(second >= first, "{second} is before {first}");
    }

    #[cfg(feature = "fakes")]
    #[test]
    fn fixed_clock_returns_the_value_it_was_built_with() {
        let at: Timestamp = "2026-12-15T10:00:00Z".parse().expect("a valid timestamp");
        let clock = FixedClock::new(at);

        assert_eq!(clock.now(), at);
    }
}
