//! Limits that bound one tunnel stream and one connection's open rate.

use std::time::Duration;

use leaf_kernel::error::DomainError;
use node_protocol::MAX_FRAME_CHUNK_BYTES;

use super::TunnelKind;

/// Default largest frame payload, matching the protocol chunk bound.
pub const DEFAULT_MAX_FRAME_BYTES: usize = MAX_FRAME_CHUNK_BYTES;
/// Default cumulative byte cap for one stream in both directions.
pub const DEFAULT_MAX_STREAM_BYTES: u64 = 1024 * 1024 * 1024;
/// Default number of frames that may queue per bounded stream channel.
pub const DEFAULT_MAX_IN_FLIGHT_FRAMES: usize = 32;
/// Default time without traffic before a stream closes.
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(60);
/// Default total lifetime of one stream.
pub const DEFAULT_ABSOLUTE_TIMEOUT: Duration = Duration::from_secs(3_600);
/// Default number of streams one connection may hold open.
pub const DEFAULT_MAX_OPEN_STREAMS: usize = 16;
/// Default number of streams one connection may open in a minute.
pub const DEFAULT_MAX_OPEN_RATE_PER_MINUTE: usize = 30;

/// Byte cap for a stream that moves large payloads.
const LARGE_STREAM_BYTES: u64 = 4 * DEFAULT_MAX_STREAM_BYTES;
/// Byte cap for a stream that mostly carries log or event text.
const SMALL_STREAM_BYTES: u64 = 64 * 1024 * 1024;

/// The bounds the node enforces on tunnel streams.
///
/// A manager applies one set to every stream it opens; callers serving one
/// kind choose [`TunnelLimits::for_kind`] when its defaults should differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TunnelLimits {
    max_frame_bytes: usize,
    max_stream_bytes: u64,
    max_in_flight_frames: usize,
    idle_timeout: Duration,
    absolute_timeout: Duration,
    max_open_streams: usize,
    max_open_rate_per_minute: usize,
}

impl Default for TunnelLimits {
    fn default() -> Self {
        Self {
            max_frame_bytes: DEFAULT_MAX_FRAME_BYTES,
            max_stream_bytes: DEFAULT_MAX_STREAM_BYTES,
            max_in_flight_frames: DEFAULT_MAX_IN_FLIGHT_FRAMES,
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            absolute_timeout: DEFAULT_ABSOLUTE_TIMEOUT,
            max_open_streams: DEFAULT_MAX_OPEN_STREAMS,
            max_open_rate_per_minute: DEFAULT_MAX_OPEN_RATE_PER_MINUTE,
        }
    }
}

impl TunnelLimits {
    /// The defaults for one stream kind: larger payload kinds get a larger
    /// cumulative cap, while log and event streams stay smaller.
    #[must_use]
    pub fn for_kind(kind: TunnelKind) -> Self {
        let max_stream_bytes = match kind {
            TunnelKind::File | TunnelKind::Backup | TunnelKind::Transfer => LARGE_STREAM_BYTES,
            TunnelKind::InstallLog | TunnelKind::Events => SMALL_STREAM_BYTES,
            TunnelKind::Console | TunnelKind::Vnc | TunnelKind::Sftp => DEFAULT_MAX_STREAM_BYTES,
        };
        Self {
            max_stream_bytes,
            ..Self::default()
        }
    }

    /// Bound one frame payload in bytes.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for zero or a value above the
    /// protocol chunk bound.
    pub fn with_max_frame_bytes(self, bytes: usize) -> Result<Self, DomainError> {
        if bytes == 0 || bytes > MAX_FRAME_CHUNK_BYTES {
            return Err(DomainError::validation(
                "max_frame_bytes",
                format!("must be between 1 and {MAX_FRAME_CHUNK_BYTES}"),
            ));
        }
        Ok(Self {
            max_frame_bytes: bytes,
            ..self
        })
    }

    /// Bound the cumulative bytes one stream moves in both directions.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for zero.
    pub fn with_max_stream_bytes(self, bytes: u64) -> Result<Self, DomainError> {
        if bytes == 0 {
            return Err(DomainError::validation(
                "max_stream_bytes",
                "must be non-zero",
            ));
        }
        Ok(Self {
            max_stream_bytes: bytes,
            ..self
        })
    }

    /// Bound how many frames may queue in each stream channel.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for zero.
    pub fn with_max_in_flight_frames(self, frames: usize) -> Result<Self, DomainError> {
        if frames == 0 {
            return Err(DomainError::validation(
                "max_in_flight_frames",
                "must be non-zero",
            ));
        }
        Ok(Self {
            max_in_flight_frames: frames,
            ..self
        })
    }

    /// Set the time without traffic before a stream closes.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a zero duration.
    pub fn with_idle_timeout(self, timeout: Duration) -> Result<Self, DomainError> {
        if timeout.is_zero() {
            return Err(DomainError::validation("idle_timeout", "must be non-zero"));
        }
        Ok(Self {
            idle_timeout: timeout,
            ..self
        })
    }

    /// Set the total lifetime of one stream.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a zero duration.
    pub fn with_absolute_timeout(self, timeout: Duration) -> Result<Self, DomainError> {
        if timeout.is_zero() {
            return Err(DomainError::validation(
                "absolute_timeout",
                "must be non-zero",
            ));
        }
        Ok(Self {
            absolute_timeout: timeout,
            ..self
        })
    }

    /// Bound how many streams one connection may hold open.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for zero.
    pub fn with_max_open_streams(self, streams: usize) -> Result<Self, DomainError> {
        if streams == 0 {
            return Err(DomainError::validation(
                "max_open_streams",
                "must be non-zero",
            ));
        }
        Ok(Self {
            max_open_streams: streams,
            ..self
        })
    }

    /// Bound how many streams one connection may open in a minute.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for zero.
    pub fn with_max_open_rate_per_minute(self, opens: usize) -> Result<Self, DomainError> {
        if opens == 0 {
            return Err(DomainError::validation(
                "max_open_rate_per_minute",
                "must be non-zero",
            ));
        }
        Ok(Self {
            max_open_rate_per_minute: opens,
            ..self
        })
    }

    /// Largest frame payload, in bytes.
    #[must_use]
    pub fn max_frame_bytes(&self) -> usize {
        self.max_frame_bytes
    }

    /// Cumulative byte cap for one stream, both directions.
    #[must_use]
    pub fn max_stream_bytes(&self) -> u64 {
        self.max_stream_bytes
    }

    /// Bounded channel capacity for each stream.
    #[must_use]
    pub fn max_in_flight_frames(&self) -> usize {
        self.max_in_flight_frames
    }

    /// Time without traffic before a stream closes.
    #[must_use]
    pub fn idle_timeout(&self) -> Duration {
        self.idle_timeout
    }

    /// Total lifetime of one stream.
    #[must_use]
    pub fn absolute_timeout(&self) -> Duration {
        self.absolute_timeout
    }

    /// Streams one connection may hold open.
    #[must_use]
    pub fn max_open_streams(&self) -> usize {
        self.max_open_streams
    }

    /// Streams one connection may open per minute.
    #[must_use]
    pub fn max_open_rate_per_minute(&self) -> usize {
        self.max_open_rate_per_minute
    }
}
