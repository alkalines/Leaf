//! Per-resource rate limits for resource-consuming panel actions.
//!
//! Authorized requests share an allowance per action and resource (a server or
//! a user). Requests from callers lacking the permission are counted on a
//! separate per-user key, so a refused caller cannot exhaust the allowance of
//! the users who may perform the action.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use jiff::{SignedDuration, Timestamp};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};
use serde::{Deserialize, Serialize};

/// A resource-consuming action the panel rate limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RateLimitAction {
    /// Opening a server websocket.
    WebsocketConnect,
    /// Creating a server allocation.
    AllocationCreate,
    /// Restoring a backup.
    BackupRestore,
    /// Creating a server database.
    DatabaseCreate,
    /// Creating a server schedule.
    ScheduleCreate,
    /// Adding a server subuser.
    SubuserCreate,
    /// Pulling a remote URL into a server file.
    FilePull,
}

impl RateLimitAction {
    /// Every rate-limited action.
    pub const ALL: &'static [Self] = &[
        Self::WebsocketConnect,
        Self::AllocationCreate,
        Self::BackupRestore,
        Self::DatabaseCreate,
        Self::ScheduleCreate,
        Self::SubuserCreate,
        Self::FilePull,
    ];

    /// The configuration name of the action.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WebsocketConnect => "websocket",
            Self::AllocationCreate => "allocation-create",
            Self::BackupRestore => "backup-restore",
            Self::DatabaseCreate => "database-create",
            Self::ScheduleCreate => "schedule-create",
            Self::SubuserCreate => "subuser-create",
            Self::FilePull => "file-pull",
        }
    }
}

/// How many requests an action allows in a rolling window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateLimitPolicy {
    limit: u32,
    window_seconds: u64,
}

impl RateLimitPolicy {
    /// Build a policy with a positive limit and window.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the limit or window is zero.
    pub fn new(limit: u32, window_seconds: u64) -> Result<Self, DomainError> {
        if limit == 0 {
            return Err(DomainError::validation("rate_limit", "must be positive"));
        }
        if window_seconds == 0 {
            return Err(DomainError::validation(
                "rate_limit_window",
                "must be positive",
            ));
        }
        Ok(Self {
            limit,
            window_seconds,
        })
    }

    /// The number of requests allowed in the window.
    #[must_use]
    pub fn limit(&self) -> u32 {
        self.limit
    }

    /// The length of the rolling window, in seconds.
    #[must_use]
    pub fn window_seconds(&self) -> u64 {
        self.window_seconds
    }
}

/// The policies for every rate-limited action.
#[derive(Debug, Clone)]
pub struct RateLimitPolicies {
    policies: HashMap<RateLimitAction, RateLimitPolicy>,
}

impl Default for RateLimitPolicies {
    fn default() -> Self {
        let mut policies = HashMap::new();
        for action in RateLimitAction::ALL {
            let policy = match action {
                RateLimitAction::WebsocketConnect => RateLimitPolicy::new(60, 60),
                RateLimitAction::AllocationCreate
                | RateLimitAction::BackupRestore
                | RateLimitAction::DatabaseCreate
                | RateLimitAction::ScheduleCreate
                | RateLimitAction::SubuserCreate
                | RateLimitAction::FilePull => RateLimitPolicy::new(10, 60),
            }
            .expect("the built-in policies are positive");
            policies.insert(*action, policy);
        }
        Self { policies }
    }
}

impl RateLimitPolicies {
    /// Replace the policy for one action.
    pub fn set(&mut self, action: RateLimitAction, policy: RateLimitPolicy) {
        self.policies.insert(action, policy);
    }

    /// The policy for `action`.
    #[must_use]
    pub fn get(&self, action: RateLimitAction) -> RateLimitPolicy {
        self.policies
            .get(&action)
            .copied()
            .unwrap_or(RateLimitPolicy {
                limit: 10,
                window_seconds: 60,
            })
    }
}

/// What the allowance is counted against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RateLimitSubject {
    /// A server's allowance.
    Server(ServerId),
    /// A user's allowance.
    User(UserId),
}

/// One request to admit through the limiter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimitRequest {
    /// The action being attempted.
    pub action: RateLimitAction,
    /// The resource the action consumes.
    pub subject: RateLimitSubject,
    /// The caller attempting the action.
    pub user_id: UserId,
    /// Whether the caller holds the permission for the action.
    pub authorized: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum LimitKey {
    Authorized {
        action: RateLimitAction,
        subject: RateLimitSubject,
    },
    Denied {
        action: RateLimitAction,
        user_id: UserId,
    },
}

impl LimitKey {
    fn for_request(request: RateLimitRequest) -> Self {
        if request.authorized {
            Self::Authorized {
                action: request.action,
                subject: request.subject,
            }
        } else {
            Self::Denied {
                action: request.action,
                user_id: request.user_id,
            }
        }
    }
}

pub struct RateLimiter {
    policies: std::sync::RwLock<RateLimitPolicies>,
    clock: Arc<dyn Clock>,
    windows: Mutex<HashMap<LimitKey, Vec<Timestamp>>>,
}

impl RateLimiter {
    /// Build a limiter over the policies and clock.
    #[must_use]
    pub fn new(policies: RateLimitPolicies, clock: Arc<dyn Clock>) -> Self {
        Self {
            policies: std::sync::RwLock::new(policies),
            clock,
            windows: Mutex::new(HashMap::new()),
        }
    }

    /// Replace the policy for one action.
    pub fn set_policy(&self, action: RateLimitAction, policy: RateLimitPolicy) {
        self.policies
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .set(action, policy);
    }

    /// The policy for one action.
    #[must_use]
    pub fn policy(&self, action: RateLimitAction) -> RateLimitPolicy {
        self.policies
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(action)
    }
    /// Admit one request or refuse it with the retry delay.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::RateLimited`] when the request exceeds the
    /// action's allowance for its key.
    pub fn check(&self, request: RateLimitRequest) -> Result<(), DomainError> {
        let policy = self.policy(request.action);
        let now = self.clock.now();
        let window =
            SignedDuration::from_secs(i64::try_from(policy.window_seconds).unwrap_or(i64::MAX));
        let cutoff = now - window;
        let key = LimitKey::for_request(request);

        let mut windows = self.lock();
        let entries = windows.entry(key).or_default();
        entries.retain(|at| *at > cutoff);

        let limit = usize::try_from(policy.limit).unwrap_or(usize::MAX);
        if entries.len() >= limit {
            let oldest = entries.first().copied().unwrap_or(now);
            let retry = (oldest + window).as_second() - now.as_second();
            return Err(DomainError::rate_limited(
                u64::try_from(retry.max(1)).unwrap_or(1),
            ));
        }

        entries.push(now);
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<LimitKey, Vec<Timestamp>>> {
        self.windows.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use leaf_kernel::clock::FixedClock;

    struct MovingClock(std::sync::atomic::AtomicI64);

    impl MovingClock {
        fn new(at: Timestamp) -> Self {
            Self(std::sync::atomic::AtomicI64::new(at.as_second()))
        }

        fn advance(&self, seconds: i64) {
            self.0
                .fetch_add(seconds, std::sync::atomic::Ordering::SeqCst);
        }
    }

    impl Clock for MovingClock {
        fn now(&self) -> Timestamp {
            Timestamp::from_second(self.0.load(std::sync::atomic::Ordering::SeqCst))
                .expect("a valid instant")
        }
    }

    fn at(second: i64) -> Timestamp {
        "2026-12-17T12:00:00Z"
            .parse::<Timestamp>()
            .expect("valid instant")
            + SignedDuration::from_secs(second)
    }

    fn limiter(limit: u32, window_seconds: u64) -> RateLimiter {
        let mut policies = RateLimitPolicies::default();
        policies.set(
            RateLimitAction::SubuserCreate,
            RateLimitPolicy::new(limit, window_seconds).expect("valid policy"),
        );
        RateLimiter::new(policies, Arc::new(FixedClock::new(at(0))))
    }

    fn request(subject: RateLimitSubject, user_id: UserId, authorized: bool) -> RateLimitRequest {
        RateLimitRequest {
            action: RateLimitAction::SubuserCreate,
            subject,
            user_id,
            authorized,
        }
    }

    #[test]
    fn requests_beyond_the_limit_are_refused_with_a_retry_delay() {
        let limiter = limiter(2, 60);
        let server = RateLimitSubject::Server(ServerId::new());
        let user = UserId::new();

        limiter.check(request(server, user, true)).expect("first");
        limiter.check(request(server, user, true)).expect("second");

        assert_eq!(
            limiter.check(request(server, user, true)),
            Err(DomainError::rate_limited(60))
        );
    }

    #[test]
    fn the_window_slides_past_old_requests() {
        let server = RateLimitSubject::Server(ServerId::new());
        let user = UserId::new();
        let mut policies = RateLimitPolicies::default();
        policies.set(
            RateLimitAction::SubuserCreate,
            RateLimitPolicy::new(1, 60).expect("valid"),
        );
        let clock = Arc::new(MovingClock::new(at(0)));
        let limiter = RateLimiter::new(policies, clock.clone());
        limiter.check(request(server, user, true)).expect("first");
        assert!(limiter.check(request(server, user, true)).is_err());

        clock.advance(61);
        limiter
            .check(request(server, user, true))
            .expect("after window");
    }

    #[test]
    fn an_unauthorized_caller_is_throttled_on_its_own_key() {
        let limiter = limiter(1, 60);
        let server = RateLimitSubject::Server(ServerId::new());
        let denied = UserId::new();
        let allowed = UserId::new();

        limiter
            .check(request(server, allowed, true))
            .expect("allowed");
        limiter
            .check(request(server, denied, false))
            .expect("denied first");
        assert_eq!(
            limiter.check(request(server, denied, false)),
            Err(DomainError::rate_limited(60))
        );
        // The denied caller's attempts did not consume the server allowance.
        assert_eq!(
            limiter.check(request(server, allowed, true)),
            Err(DomainError::rate_limited(60))
        );
    }

    #[test]
    fn two_unauthorized_callers_do_not_share_a_throttle() {
        let limiter = limiter(1, 60);
        let server = RateLimitSubject::Server(ServerId::new());
        let first = UserId::new();
        let second = UserId::new();

        limiter.check(request(server, first, false)).expect("first");
        limiter
            .check(request(server, second, false))
            .expect("second");

        assert!(limiter.check(request(server, first, false)).is_err());
        assert!(limiter.check(request(server, second, false)).is_err());
    }

    #[test]
    fn zero_limits_are_rejected() {
        assert!(RateLimitPolicy::new(0, 60).is_err());
        assert!(RateLimitPolicy::new(1, 0).is_err());
    }
}
