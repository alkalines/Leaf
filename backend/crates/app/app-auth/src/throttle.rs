//! In-memory login failure tracking for the configured throttling policy.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use domain_users::LoginThrottle;
use jiff::{SignedDuration, Timestamp};
use leaf_kernel::error::DomainError;

#[derive(Debug, Default)]
struct FailureState {
    failures: u32,
    banned_until: Option<Timestamp>,
}

/// Tracks failed login attempts per throttle key and enforces the ban window.
#[derive(Debug, Default)]
pub(crate) struct LoginThrottleState {
    failures: Mutex<HashMap<String, FailureState>>,
}

impl LoginThrottleState {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, FailureState>> {
        self.failures.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Refuse the attempt while its key is banned at `now`.
    pub(crate) fn check(
        &self,
        key: &str,
        throttle: LoginThrottle,
        now: Timestamp,
    ) -> Result<(), DomainError> {
        let failures = self.lock();
        if let Some(state) = failures.get(key)
            && let Some(until) = state.banned_until
            && now < until
        {
            let remaining = (until.as_second() - now.as_second()).max(1);
            return Err(DomainError::rate_limited(
                u64::try_from(remaining).unwrap_or(1),
            ));
        }
        let _ = throttle;
        Ok(())
    }

    /// Count one credential failure and start a ban once the limit is reached.
    pub(crate) fn record_failure(&self, key: &str, throttle: LoginThrottle, now: Timestamp) {
        let mut failures = self.lock();
        let state = failures.entry(key.to_owned()).or_default();
        if state.banned_until.is_some_and(|until| now >= until) {
            state.banned_until = None;
            state.failures = 0;
        }
        state.failures = state.failures.saturating_add(1);
        if state.failures >= throttle.max_attempts() {
            let ban = i64::try_from(throttle.ban_seconds()).unwrap_or(i64::MAX);
            state.banned_until = Some(now + SignedDuration::from_secs(ban));
        }
    }

    /// Forget a key's failures after a successful credential check.
    pub(crate) fn clear(&self, key: &str) {
        self.lock().remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(second: i64) -> Timestamp {
        "2026-12-15T10:00:00Z"
            .parse::<Timestamp>()
            .expect("valid instant")
            + SignedDuration::from_secs(second)
    }

    #[test]
    fn a_key_is_banned_after_the_limit_and_allowed_once_the_window_passes() {
        let state = LoginThrottleState::default();
        let throttle = LoginThrottle::new(2, 60).expect("valid throttle");

        state.record_failure("user@example.com", throttle, at(0));
        state.record_failure("user@example.com", throttle, at(1));

        assert_eq!(
            state
                .check("user@example.com", throttle, at(2))
                .expect_err("banned"),
            DomainError::RateLimited {
                retry_after_seconds: 59
            }
        );
        state
            .check("user@example.com", throttle, at(61))
            .expect("ban elapsed");
    }

    #[test]
    fn clearing_a_key_forgets_its_failures() {
        let state = LoginThrottleState::default();
        let throttle = LoginThrottle::new(1, 60).expect("valid throttle");

        state.record_failure("user@example.com", throttle, at(0));
        state.clear("user@example.com");

        state
            .check("user@example.com", throttle, at(1))
            .expect("cleared key is not banned");
    }
}
