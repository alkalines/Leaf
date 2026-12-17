//! Errors raised by the domain layer.
//!
//! Every variant is a rule the domain refuses to break. Transport layers map
//! them to status codes (validation to `422`, conflict to `409`, and so on), so
//! the mapping stays out of the domain and the wording here is written for the
//! caller, not the end user.

use thiserror::Error;

/// A domain rule that rejected an operation.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DomainError {
    /// A value failed its invariant at construction.
    #[error("invalid {field}: {reason}")]
    Validation {
        /// Name of the offending field, as the caller names it.
        field: &'static str,
        /// Why the value is invalid.
        reason: String,
    },

    /// The requested resource does not exist or is invisible to the caller.
    #[error("{resource} not found")]
    NotFound {
        /// Resource name, in the singular.
        resource: &'static str,
    },

    /// The operation contradicts the current state.
    #[error("{0}")]
    Conflict(String),

    /// The caller is authenticated but not allowed.
    #[error("forbidden")]
    Forbidden,

    /// A dependency the operation needs is unreachable.
    #[error("{0} unavailable")]
    Unavailable(String),

    /// The provider does not serve this operation.
    #[error("unsupported operation: {0}")]
    Unsupported(String),

    /// The operation cannot proceed with the current capacity or state.
    #[error("{0}")]
    NotAcceptable(String),

    /// The caller is throttled and may retry after a wait.
    #[error("too many attempts; retry in {retry_after_seconds} seconds")]
    RateLimited {
        /// Seconds the caller must wait.
        retry_after_seconds: u64,
    },

    /// The caller exceeded a rate limit.
    #[error("{0}")]
    TooManyRequests(String),
}

impl DomainError {
    /// Build a [`DomainError::Validation`].
    #[must_use]
    pub fn validation(field: &'static str, reason: impl Into<String>) -> Self {
        Self::Validation {
            field,
            reason: reason.into(),
        }
    }

    /// Build a [`DomainError::NotFound`].
    #[must_use]
    pub fn not_found(resource: &'static str) -> Self {
        Self::NotFound { resource }
    }

    /// Build a [`DomainError::Conflict`].
    #[must_use]
    pub fn conflict(message: impl Into<String>) -> Self {
        Self::Conflict(message.into())
    }

    /// Build a [`DomainError::NotAcceptable`].
    #[must_use]
    pub fn not_acceptable(reason: impl Into<String>) -> Self {
        Self::NotAcceptable(reason.into())
    }

    /// Build a [`DomainError::Unavailable`].
    #[must_use]
    pub fn unavailable(dependency: impl Into<String>) -> Self {
        Self::Unavailable(dependency.into())
    }

    /// Build a [`DomainError::Unsupported`].
    #[must_use]
    pub fn unsupported(operation: impl Into<String>) -> Self {
        Self::Unsupported(operation.into())
    }

    /// Build a [`DomainError::RateLimited`].
    #[must_use]
    pub fn rate_limited(retry_after_seconds: u64) -> Self {
        Self::RateLimited {
            retry_after_seconds,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_error_names_the_field_and_the_reason() {
        let error = DomainError::validation("email", "missing @");

        assert_eq!(error.to_string(), "invalid email: missing @");
    }

    #[test]
    fn not_found_error_names_the_resource() {
        let error = DomainError::not_found("server");

        assert_eq!(error.to_string(), "server not found");
    }

    #[test]
    fn conflict_error_carries_the_message() {
        let error = DomainError::conflict("a running server cannot be deleted");

        assert_eq!(error.to_string(), "a running server cannot be deleted");
    }

    #[test]
    fn forbidden_and_unavailable_render() {
        assert_eq!(DomainError::Forbidden.to_string(), "forbidden");
        assert_eq!(
            DomainError::unavailable("node agent").to_string(),
            "node agent unavailable"
        );
    }

    #[test]
    fn unsupported_error_names_the_operation() {
        assert_eq!(
            DomainError::unsupported("live migrate").to_string(),
            "unsupported operation: live migrate"
        );
    }
}
