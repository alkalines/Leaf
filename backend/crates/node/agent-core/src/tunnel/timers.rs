//! Deadlines for tunnel idle and absolute timeouts, injectable for tests.

use std::sync::Arc;

use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};
use leaf_kernel::clock::Clock;
use tokio::sync::Notify;

/// Waits until a tunnel deadline on the manager clock.
#[async_trait]
pub trait TunnelTimers: Send + Sync {
    /// Resolve once `deadline` has been reached.
    async fn wait_until(&self, deadline: Timestamp);
}

/// Wall-clock timers backed by tokio time.
pub struct SystemTimers {
    clock: Arc<dyn Clock>,
}

impl SystemTimers {
    /// Build timers that read `clock` and sleep with tokio.
    #[must_use]
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self { clock }
    }
}

#[async_trait]
impl TunnelTimers for SystemTimers {
    async fn wait_until(&self, deadline: Timestamp) {
        loop {
            let now = self.clock.now();
            let Ok(remaining) = std::time::Duration::try_from(deadline.duration_since(now)) else {
                return;
            };
            if remaining.is_zero() {
                return;
            }
            tokio::time::sleep(remaining).await;
        }
    }
}

/// Deterministic timers for tests: a wait resolves once the injected clock
/// reaches its deadline and [`wake`](Self::wake) is called.
pub struct ManualTimers {
    clock: Arc<dyn Clock>,
    wake: Notify,
}

impl ManualTimers {
    /// Build timers driven by `clock`.
    #[must_use]
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            wake: Notify::new(),
        }
    }

    /// Wake every waiting timer so it re-checks the clock.
    pub fn wake(&self) {
        self.wake.notify_waiters();
    }
}

#[async_trait]
impl TunnelTimers for ManualTimers {
    async fn wait_until(&self, deadline: Timestamp) {
        loop {
            let notified = self.wake.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.clock.now() >= deadline {
                return;
            }
            notified.await;
        }
    }
}

/// Add `timeout` to `start`, saturating at the largest representable instant.
pub(super) fn add_timeout(start: Timestamp, timeout: std::time::Duration) -> Timestamp {
    let seconds = i64::try_from(timeout.as_secs()).unwrap_or(i64::MAX);
    let nanos = i32::try_from(timeout.subsec_nanos()).unwrap_or(0);
    let mut deadline = start;
    deadline += SignedDuration::new(seconds, nanos);
    deadline
}
