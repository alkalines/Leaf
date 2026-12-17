//! Signed, expiring single sign-on tokens.
//!
//! A token is `user_id.expiry_unix.signature_hex`, signed with HMAC-SHA256
//! over `user_id.expiry_unix`. Verification is constant time and refuses both
//! a forged signature and an expired token.
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

use crate::error::DomainError;
use crate::id::UserId;

/// Signs and verifies single sign-on tokens.
#[derive(Debug, Clone)]
pub struct SsoSigner {
    secret: Vec<u8>,
}

impl SsoSigner {
    /// Build a signer from a shared secret.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the secret is blank.
    pub fn new(secret: &str) -> Result<Self, DomainError> {
        if secret.trim().is_empty() {
            return Err(DomainError::validation("sso_secret", "blank"));
        }
        Ok(Self {
            secret: secret.as_bytes().to_vec(),
        })
    }

    /// Issue a token valid until `expires_at`.
    #[must_use]
    pub fn issue(&self, user_id: UserId, expires_at: jiff::Timestamp) -> String {
        let payload = format!("{user_id}.{}", expires_at.as_second());
        let signature = self.sign(&payload);
        format!("{payload}.{signature}")
    }

    /// Verify a token at `now`, returning the account it names.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the signature is invalid or the
    /// token has expired, and [`DomainError::Validation`] when malformed.
    pub fn verify(&self, token: &str, now: jiff::Timestamp) -> Result<UserId, DomainError> {
        let mut parts = token.split('.');
        let user_text = parts
            .next()
            .ok_or_else(|| DomainError::validation("token", "malformed"))?;
        let expiry_text = parts
            .next()
            .ok_or_else(|| DomainError::validation("token", "malformed"))?;
        let signature = parts
            .next()
            .ok_or_else(|| DomainError::validation("token", "malformed"))?;
        if parts.next().is_some() {
            return Err(DomainError::validation("token", "malformed"));
        }
        let payload = format!("{user_text}.{expiry_text}");
        if !constant_time_eq(&self.sign(&payload), signature) {
            return Err(DomainError::Forbidden);
        }
        let expiry: i64 = expiry_text
            .parse()
            .map_err(|_| DomainError::validation("token", "malformed"))?;
        if now.as_second() > expiry {
            return Err(DomainError::Forbidden);
        }
        user_text.parse().map_err(|_| DomainError::Forbidden)
    }

    fn sign(&self, payload: &str) -> String {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.secret).expect("HMAC accepts any key");
        mac.update(payload.as_bytes());
        hex::encode(mac.finalize().into_bytes())
    }
}

fn constant_time_eq(left: &str, right: &str) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.bytes()
        .zip(right.bytes())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> jiff::Timestamp {
        text.parse().expect("a valid instant")
    }

    #[test]
    fn token_round_trips_and_expires() {
        let signer = SsoSigner::new("secret").expect("valid secret");
        let user = UserId::new();
        let token = signer.issue(user, at("2026-12-15T11:00:00Z"));
        assert_eq!(
            signer
                .verify(&token, at("2026-12-15T10:00:00Z"))
                .expect("valid token"),
            user
        );
        assert_eq!(
            signer
                .verify(&token, at("2026-12-15T12:00:00Z"))
                .expect_err("expired"),
            DomainError::Forbidden
        );
    }

    #[test]
    fn forged_token_is_refused() {
        let signer = SsoSigner::new("secret").expect("valid secret");
        let user = UserId::new();
        let mut token = signer.issue(user, at("2026-12-15T11:00:00Z"));
        token.push('0');
        assert_eq!(
            signer
                .verify(&token, at("2026-12-15T10:00:00Z"))
                .expect_err("forged"),
            DomainError::Forbidden
        );
    }

    #[test]
    fn blank_secret_is_rejected() {
        assert!(SsoSigner::new("  ").is_err());
    }
}
