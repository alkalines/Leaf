//! Tunnel session policy: allowed origins, lifetimes, and open rate limits.

use std::collections::BTreeSet;

use leaf_kernel::error::DomainError;

/// A browser `Origin` value, normalized for allowlist comparison.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Origin(String);

impl Origin {
    /// Build a normalized origin, refusing a blank value.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the origin is empty or
    /// whitespace.
    pub fn new(value: impl Into<String>) -> Result<Self, DomainError> {
        let value = value.into();
        let normalized = normalize_origin(&value);
        if normalized.is_empty() {
            return Err(DomainError::validation("origin", "must not be blank"));
        }
        Ok(Self(normalized))
    }

    /// The normalized origin text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn normalize_origin(value: &str) -> String {
    value.trim().trim_end_matches('/').to_ascii_lowercase()
}

/// How many stream opens one user or server may start in a rolling window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenRateLimit {
    max_opens: u32,
    window_seconds: i64,
}

impl OpenRateLimit {
    /// Build an open rate limit with a positive count and window.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the count or window is not
    /// positive.
    pub fn new(max_opens: u32, window_seconds: i64) -> Result<Self, DomainError> {
        if max_opens == 0 {
            return Err(DomainError::validation("max_opens", "must be positive"));
        }
        if window_seconds <= 0 {
            return Err(DomainError::validation(
                "window_seconds",
                "must be positive",
            ));
        }
        Ok(Self {
            max_opens,
            window_seconds,
        })
    }

    /// The maximum opens allowed in one window.
    #[must_use]
    pub fn max_opens(self) -> u32 {
        self.max_opens
    }

    /// The rolling window length in seconds.
    #[must_use]
    pub fn window_seconds(self) -> i64 {
        self.window_seconds
    }
}

/// Default largest frame payload, matching the node's 64 KiB frame bound.
pub const DEFAULT_MAX_FRAME_BYTES: usize = 64 * 1024;
/// Default cumulative byte cap for one stream in both directions.
pub const DEFAULT_MAX_STREAM_BYTES: u64 = 1024 * 1024 * 1024;
/// Default number of frames buffered for a slow browser consumer.
pub const DEFAULT_MAX_BUFFERED_FRAMES: usize = 32;
/// Default time a slow consumer may stall before its stream is cancelled.
pub const DEFAULT_SLOW_CONSUMER_TIMEOUT_SECONDS: i64 = 5;

/// The policy the tunnel session manager enforces on every open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelConfig {
    allowed_origins: BTreeSet<String>,
    require_origin: bool,
    grant_ttl_seconds: i64,
    absolute_timeout_seconds: i64,
    idle_timeout_seconds: i64,
    open_rate_limit: OpenRateLimit,
    max_frame_bytes: usize,
    max_stream_bytes: u64,
    max_buffered_frames: usize,
    slow_consumer_timeout_seconds: i64,
}

impl TunnelConfig {
    /// Build a tunnel policy with positive lifetimes and at least the given
    /// allowed origins.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when an origin is blank or any
    /// lifetime is not positive.
    pub fn new(
        allowed_origins: impl IntoIterator<Item = impl Into<String>>,
        grant_ttl_seconds: i64,
        absolute_timeout_seconds: i64,
        idle_timeout_seconds: i64,
        open_rate_limit: OpenRateLimit,
    ) -> Result<Self, DomainError> {
        let mut origins = BTreeSet::new();
        for origin in allowed_origins {
            origins.insert(Origin::new(origin)?.as_str().to_owned());
        }
        if grant_ttl_seconds <= 0 {
            return Err(DomainError::validation(
                "grant_ttl_seconds",
                "must be positive",
            ));
        }
        if absolute_timeout_seconds <= 0 {
            return Err(DomainError::validation(
                "absolute_timeout_seconds",
                "must be positive",
            ));
        }
        if idle_timeout_seconds <= 0 {
            return Err(DomainError::validation(
                "idle_timeout_seconds",
                "must be positive",
            ));
        }
        Ok(Self {
            allowed_origins: origins,
            require_origin: true,
            grant_ttl_seconds,
            absolute_timeout_seconds,
            idle_timeout_seconds,
            open_rate_limit,
            max_frame_bytes: DEFAULT_MAX_FRAME_BYTES,
            max_stream_bytes: DEFAULT_MAX_STREAM_BYTES,
            max_buffered_frames: DEFAULT_MAX_BUFFERED_FRAMES,
            slow_consumer_timeout_seconds: DEFAULT_SLOW_CONSUMER_TIMEOUT_SECONDS,
        })
    }

    /// Whether an absent `Origin` is refused. Defaults to `true`.
    #[must_use]
    pub fn with_origin_required(mut self, require: bool) -> Self {
        self.require_origin = require;
        self
    }

    /// Cap one frame at `bytes`, at most the node's 64 KiB frame bound.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the cap is zero or above the
    /// protocol chunk bound.
    pub fn with_max_frame_bytes(mut self, bytes: usize) -> Result<Self, DomainError> {
        if bytes == 0 || bytes > DEFAULT_MAX_FRAME_BYTES {
            return Err(DomainError::validation(
                "max_frame_bytes",
                format!("must be between 1 and {DEFAULT_MAX_FRAME_BYTES}"),
            ));
        }
        self.max_frame_bytes = bytes;
        Ok(self)
    }

    /// Cap one stream's cumulative bytes in both directions.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the cap is zero.
    pub fn with_max_stream_bytes(mut self, bytes: u64) -> Result<Self, DomainError> {
        if bytes == 0 {
            return Err(DomainError::validation(
                "max_stream_bytes",
                "must be positive",
            ));
        }
        self.max_stream_bytes = bytes;
        Ok(self)
    }

    /// Bound how many node frames may wait for a slow browser consumer.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the buffer size is zero.
    pub fn with_max_buffered_frames(mut self, frames: usize) -> Result<Self, DomainError> {
        if frames == 0 {
            return Err(DomainError::validation(
                "max_buffered_frames",
                "must be positive",
            ));
        }
        self.max_buffered_frames = frames;
        Ok(self)
    }

    /// How long a slow browser consumer may stall before cancellation.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the timeout is not positive.
    pub fn with_slow_consumer_timeout_seconds(mut self, seconds: i64) -> Result<Self, DomainError> {
        if seconds <= 0 {
            return Err(DomainError::validation(
                "slow_consumer_timeout_seconds",
                "must be positive",
            ));
        }
        self.slow_consumer_timeout_seconds = seconds;
        Ok(self)
    }

    /// The largest frame payload the panel accepts or sends.
    #[must_use]
    pub fn max_frame_bytes(&self) -> usize {
        self.max_frame_bytes
    }

    /// The cumulative byte cap for one stream.
    #[must_use]
    pub fn max_stream_bytes(&self) -> u64 {
        self.max_stream_bytes
    }

    /// The number of node frames buffered for a slow consumer.
    #[must_use]
    pub fn max_buffered_frames(&self) -> usize {
        self.max_buffered_frames
    }

    /// How long a slow consumer may stall before cancellation.
    #[must_use]
    pub fn slow_consumer_timeout_seconds(&self) -> i64 {
        self.slow_consumer_timeout_seconds
    }

    /// The capability lifetime in seconds.
    #[must_use]
    pub fn grant_ttl_seconds(&self) -> i64 {
        self.grant_ttl_seconds
    }

    /// The absolute session lifetime in seconds.
    #[must_use]
    pub fn absolute_timeout_seconds(&self) -> i64 {
        self.absolute_timeout_seconds
    }

    /// The idle session timeout in seconds.
    #[must_use]
    pub fn idle_timeout_seconds(&self) -> i64 {
        self.idle_timeout_seconds
    }

    /// The open rate limit applied per user and per server.
    #[must_use]
    pub fn open_rate_limit(&self) -> OpenRateLimit {
        self.open_rate_limit
    }

    /// The configured origins, normalized.
    #[must_use]
    pub fn allowed_origins(&self) -> &BTreeSet<String> {
        &self.allowed_origins
    }

    /// Whether `origin` is accepted under this policy.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a missing origin when one is
    /// required or for an origin outside the allowlist.
    pub(crate) fn check_origin(&self, origin: Option<&Origin>) -> Result<(), DomainError> {
        match origin {
            Some(origin) if self.allowed_origins.contains(origin.as_str()) => Ok(()),
            Some(_) => Err(DomainError::Forbidden),
            None if self.require_origin => Err(DomainError::Forbidden),
            None => Ok(()),
        }
    }
}
