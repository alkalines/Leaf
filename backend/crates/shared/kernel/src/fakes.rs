//! Test doubles for the ports `kernel` owns, behind the `fakes` feature.

use std::sync::{Arc, Mutex, PoisonError};

use jiff::{SignedDuration, Timestamp};

use crate::clock::Clock;

/// A clock pinned to one instant, for tests that assert on timestamps.
#[derive(Debug, Clone)]
pub struct FixedClock(Arc<Mutex<Timestamp>>);

impl FixedClock {
    /// A clock that always reports `at`, until [`FixedClock::advance`] moves it.
    #[must_use]
    pub fn new(at: Timestamp) -> Self {
        Self(Arc::new(Mutex::new(at)))
    }

    /// Move the clock forward by `seconds`.
    ///
    /// Tests that need a later reading advance the clock instead of sleeping.
    pub fn advance(&self, seconds: i64) {
        *self.lock() += SignedDuration::from_secs(seconds);
    }

    /// A poisoned lock still holds a valid instant, so the fake recovers it
    /// instead of panicking: a panicking test must not turn into a panicking
    /// fake.
    fn lock(&self) -> std::sync::MutexGuard<'_, Timestamp> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Clock for FixedClock {
    fn now(&self) -> Timestamp {
        *self.lock()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advance_moves_the_reported_instant() {
        let at: Timestamp = "2026-12-15T10:00:00Z".parse().expect("a valid timestamp");
        let clock = FixedClock::new(at);

        clock.advance(90);

        assert_eq!(
            clock.now(),
            "2026-12-15T10:01:30Z".parse::<Timestamp>().expect("valid")
        );
    }
}
