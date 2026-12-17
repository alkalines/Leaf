//! How bearer authentication can fail, split by the HTTP response it means.

use leaf_kernel::error::DomainError;
use thiserror::Error;

/// A rejected API-key authentication.
///
/// `Unauthenticated` covers every credential problem (missing shape, unknown
/// prefix, wrong secret, revoked, expired) so a caller cannot tell them apart;
/// `Forbidden` is reserved for a valid key presented from an address its
/// allowlist excludes. Storage failures surface as the inner [`DomainError`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AuthError {
    /// The key is missing, unknown, wrong, revoked, or expired (HTTP 401).
    #[error("unauthenticated")]
    Unauthenticated,
    /// The key is valid but this address is outside its allowlist (HTTP 403).
    #[error("forbidden")]
    Forbidden,
    /// A backing store failed while resolving or recording the key.
    #[error(transparent)]
    Store(#[from] DomainError),
}
