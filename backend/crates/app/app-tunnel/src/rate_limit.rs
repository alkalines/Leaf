//! Per-user and per-server rolling open limits.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use jiff::{SignedDuration, Timestamp};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};

use crate::config::OpenRateLimit;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum RateKey {
    User(UserId),
    Server(ServerId),
}

/// Rolling windows for tunnel opens, keyed by user and by server.
pub(crate) struct OpenRateLimiter {
    windows: Mutex<HashMap<RateKey, Vec<Timestamp>>>,
}

impl OpenRateLimiter {
    pub(crate) fn new() -> Self {
        Self {
            windows: Mutex::new(HashMap::new()),
        }
    }

    /// Admit one open or refuse it with the retry delay.
    ///
    /// Both keys are checked before either is recorded, so a refused attempt
    /// never consumes the other side's allowance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::RateLimited`] when the user or the server has
    /// reached the configured allowance.
    pub(crate) fn check_and_record(
        &self,
        now: Timestamp,
        user: UserId,
        server: ServerId,
        limit: OpenRateLimit,
    ) -> Result<(), DomainError> {
        let window = SignedDuration::from_secs(limit.window_seconds());
        let cutoff = now - window;
        let max = usize::try_from(limit.max_opens()).unwrap_or(usize::MAX);
        let user_key = RateKey::User(user);
        let server_key = RateKey::Server(server);
        let mut windows = self.lock();

        {
            let entries = windows.entry(user_key).or_default();
            entries.retain(|at| *at > cutoff);
            if entries.len() >= max {
                return Err(DomainError::rate_limited(retry_after(entries, window, now)));
            }
        }
        {
            let entries = windows.entry(server_key).or_default();
            entries.retain(|at| *at > cutoff);
            if entries.len() >= max {
                return Err(DomainError::rate_limited(retry_after(entries, window, now)));
            }
        }

        windows.entry(user_key).or_default().push(now);
        windows.entry(server_key).or_default().push(now);
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<RateKey, Vec<Timestamp>>> {
        self.windows.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn retry_after(entries: &[Timestamp], window: SignedDuration, now: Timestamp) -> u64 {
    let oldest = entries.first().copied().unwrap_or(now);
    let retry = (oldest + window).as_second() - now.as_second();
    u64::try_from(retry.max(1)).unwrap_or(1)
}
