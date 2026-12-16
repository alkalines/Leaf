//! Cryptographic secret generation and digests for the auth service.

use app_auth::SecretGenerator;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest as _, Sha256};

/// Generates URL-safe secrets, numeric codes, and recovery codes, and hashes
/// them with SHA-256 for storage.
///
/// API keys and tokens are high-entropy random values, so a fast digest is
/// enough: unlike a password, there is no low-entropy guess to slow down.
#[derive(Debug, Clone, Copy, Default)]
pub struct SecureSecrets;

impl SecretGenerator for SecureSecrets {
    fn secret(&self) -> String {
        let mut bytes = [0_u8; 32];
        rand::fill(&mut bytes);
        URL_SAFE_NO_PAD.encode(bytes)
    }

    fn code(&self) -> String {
        format!("{:06}", rand::random::<u32>() % 1_000_000)
    }

    fn recovery_code(&self) -> String {
        let mut bytes = [0_u8; 5];
        rand::fill(&mut bytes);
        let encoded = URL_SAFE_NO_PAD.encode(bytes);
        let upper: String = encoded
            .chars()
            .map(|c| c.to_ascii_uppercase())
            .filter(char::is_ascii_alphanumeric)
            .take(8)
            .collect();
        format!("{upper:0<8}")
    }

    fn digest(&self, secret: &str) -> String {
        let digest = Sha256::digest(secret.as_bytes());
        hex(&digest)
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_distinct_and_url_safe() {
        let first = SecureSecrets.secret();
        let second = SecureSecrets.secret();

        assert_ne!(first, second);
        assert!(
            first
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        );
    }

    #[test]
    fn a_digest_is_stable_and_differs_by_input() {
        assert_eq!(SecureSecrets.digest("one"), SecureSecrets.digest("one"));
        assert_ne!(SecureSecrets.digest("one"), SecureSecrets.digest("two"));
    }

    #[test]
    fn a_code_is_six_digits() {
        let code = SecureSecrets.code();
        assert_eq!(code.len(), 6);
        assert!(code.chars().all(|c| c.is_ascii_digit()));
    }
}
