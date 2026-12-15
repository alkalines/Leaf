//! `AuthService` and the `PasswordHasher` port.

use domain_users::PasswordHash;
use leaf_kernel::error::DomainError;

/// Hashes and verifies passwords.
///
/// The panel stores only what `hash` produced; `verify` is the only way to learn
/// whether a typed password matches. `crypto` implements this with Argon2, and
/// tests implement it with a fake that costs nothing.
pub trait PasswordHasher: Send + Sync {
    /// Hash a plaintext password.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the password is empty or the
    /// hasher cannot produce an encoding.
    fn hash(&self, password: &str) -> Result<PasswordHash, DomainError>;

    /// Whether `password` matches `hash`.
    ///
    /// A malformed hash verifies against nothing rather than failing loudly: the
    /// caller only ever asks "is this the password", and a corrupted row must not
    /// turn into a different error path at login.
    fn verify(&self, password: &str, hash: &PasswordHash) -> bool;
}

/// Issues and checks time-based one-time passwords.
///
/// Secrets are base32, which is what authenticator apps read from the otpauth
/// URI; the panel stores the secret and nothing derived from it.
pub trait TotpProvider: Send + Sync {
    /// A fresh secret, base32 encoded.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the system random source fails.
    fn generate_secret(&self) -> Result<String, DomainError>;

    /// The code valid at `unix_seconds` for `secret`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the secret is not base32.
    fn code_at(&self, secret: &str, unix_seconds: u64) -> Result<String, DomainError>;

    /// Whether `code` is valid for `secret` at `unix_seconds`, allowing one step
    /// of clock drift in either direction.
    fn verify_at(&self, secret: &str, code: &str, unix_seconds: u64) -> bool;

    /// The `otpauth://` URI an authenticator app scans.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the secret is not base32.
    fn otpauth_uri(&self, secret: &str, account: &str) -> Result<String, DomainError>;
}
