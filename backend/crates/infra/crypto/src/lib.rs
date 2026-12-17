//! Argon2 password hasher, TOTP, and secret generation for the panel ports.

pub mod secrets;

pub mod cipher;

pub use cipher::AeadCipher;

use app_auth::{PasswordHasher, TotpProvider};
use argon2::password_hash::PasswordHasher as _;
use argon2::password_hash::PasswordVerifier as _;
use argon2::password_hash::phc::PasswordHash as PhcHash;
use argon2::{Algorithm, Argon2, Params, Version};
use domain_users::PasswordHash;
use leaf_kernel::error::DomainError;
pub use secrets::SecureSecrets;
use totp_rs::{Builder, Secret};

/// Argon2id with the OWASP-recommended parameters for interactive login:
/// 19 MiB of memory, 2 iterations, one lane.
fn hasher() -> Argon2<'static> {
    let params =
        Params::new(19_456, 2, 1, None).expect("the parameters are within Argon2's limits");

    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

/// The panel's `PasswordHasher`, backed by Argon2id.
#[derive(Debug, Clone, Copy, Default)]
pub struct Argon2Hasher;

impl PasswordHasher for Argon2Hasher {
    fn hash(&self, password: &str) -> Result<PasswordHash, DomainError> {
        if password.is_empty() {
            return Err(DomainError::validation("password", "blank"));
        }

        let encoded = hasher()
            .hash_password(password.as_bytes())
            .map_err(|error| DomainError::unavailable(format!("hashing the password: {error}")))?
            .to_string();

        PasswordHash::from_encoded(encoded)
    }

    fn verify(&self, password: &str, hash: &PasswordHash) -> bool {
        let Ok(parsed) = PhcHash::new(hash.as_str()) else {
            return false;
        };

        hasher()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok()
    }
}

/// The panel's `TotpProvider`, backed by `totp-rs`.
///
/// Every method takes the secret and the instant explicitly, so a test drives
/// time instead of waiting for a window to roll over.
#[derive(Debug, Clone)]
pub struct TotpCode {
    issuer: String,
}

impl Default for TotpCode {
    fn default() -> Self {
        Self {
            issuer: "Leaf".to_owned(),
        }
    }
}

impl TotpCode {
    /// A provider that labels its codes with `issuer`.
    #[must_use]
    pub fn with_issuer(issuer: impl Into<String>) -> Self {
        Self {
            issuer: issuer.into(),
        }
    }

    /// The generator for a secret and account name.
    ///
    /// `skew` stays at the crate default of one step, which is what lets a phone
    /// whose clock is half a minute off still log in.
    fn totp(&self, secret: &str, account: &str) -> Result<totp_rs::Totp, DomainError> {
        let secret = Secret::try_from_base32(secret)
            .map_err(|error| DomainError::validation("totp_secret", error.to_string()))?;

        Builder::new()
            .with_secret(secret)
            .with_issuer(Some(self.issuer.clone()))
            .with_account_name(account)
            .build()
            .map_err(|error| DomainError::validation("totp_secret", error.to_string()))
    }
}

impl TotpProvider for TotpCode {
    fn generate_secret(&self) -> Result<String, DomainError> {
        Ok(Secret::generate().to_base32())
    }

    fn code_at(&self, secret: &str, unix_seconds: u64) -> Result<String, DomainError> {
        Ok(self
            .totp(secret, "Leaf")?
            .generate(unix_seconds)
            .to_string())
    }

    fn verify_at(&self, secret: &str, code: &str, unix_seconds: u64) -> bool {
        let Ok(totp) = self.totp(secret, "Leaf") else {
            return false;
        };

        totp.check(code, unix_seconds).is_some()
    }

    fn otpauth_uri(&self, secret: &str, account: &str) -> Result<String, DomainError> {
        self.totp(secret, account)?
            .to_url()
            .map_err(|error| DomainError::validation("totp_secret", error.to_string()))
    }
}
