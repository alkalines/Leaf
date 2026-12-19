//! Ports the auth service needs beyond password hashing and TOTP.

use async_trait::async_trait;
use leaf_kernel::error::DomainError;

/// Generates random secrets and hashes them for storage.
pub trait SecretGenerator: Send + Sync {
    /// A fresh opaque secret, URL-safe.
    fn secret(&self) -> String;

    /// A fresh six-digit numeric code.
    fn code(&self) -> String;

    /// A fresh recovery code, human-readable.
    fn recovery_code(&self) -> String;

    /// The stored digest of a secret or recovery code.
    fn digest(&self, secret: &str) -> String;
}

/// Delivers codes and links to an account's email address.
#[async_trait]
pub trait Mailer: Send + Sync {
    /// Send a password-reset link carrying `token`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when delivery fails.
    async fn send_password_reset(&self, to: &str, token: &str) -> Result<(), DomainError>;

    /// Send an email-verification link carrying `token`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when delivery fails.
    async fn send_email_verification(&self, to: &str, token: &str) -> Result<(), DomainError>;

    /// Send a two-factor email code.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when delivery fails.
    async fn send_two_factor_code(&self, to: &str, code: &str) -> Result<(), DomainError>;
}

/// A pluggable login captcha.
pub trait CaptchaVerifier: Send + Sync {
    /// Whether the provider is enabled; when it is not, no captcha is required.
    fn is_enabled(&self) -> bool;

    /// Whether `response` is a valid captcha answer.
    fn verify(&self, response: Option<&str>) -> bool;
}

/// A captcha that is never enabled, for tests and default wiring.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoCaptcha;

impl CaptchaVerifier for NoCaptcha {
    fn is_enabled(&self) -> bool {
        false
    }

    fn verify(&self, _response: Option<&str>) -> bool {
        true
    }
}
