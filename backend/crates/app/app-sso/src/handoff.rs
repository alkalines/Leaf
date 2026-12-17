//! Signed, expiring session handoff tokens (HMAC-SHA256).

use std::str::FromStr;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit, Mac};
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;
use sha2::Sha256;

use crate::ports::SecretKey;

/// How long a handoff token stays valid by default (five minutes).
pub const HANDOFF_TTL_SECONDS: i64 = 300;

type HmacSha256 = Hmac<Sha256>;

/// Issues and verifies signed handoff tokens.
pub trait HandoffSigner: Send + Sync {
    /// Issue a token for a user, valid for `ttl_seconds`.
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    fn issue(&self, user_id: UserId, ttl_seconds: i64) -> Result<String, DomainError>;

    /// Verify a token and return the user it logs in.
    ///
    /// # Errors
    ///
    /// Returns `DomainError::Forbidden` for a forged or expired token.
    fn verify(&self, token: &str) -> Result<UserId, DomainError>;
}

/// HMAC-SHA256 handoff signer. The token is base64url(payload).base64url(mac)
/// where payload is `user_id.expiry_unix`; expiry is inside the signed
/// payload, so neither part can be altered without invalidating the MAC.
pub struct HmacHandoffSigner {
    secrets: Arc<dyn SecretKey>,
    clock: Arc<dyn Clock>,
}

impl HmacHandoffSigner {
    /// Build a signer over a secret source and a clock.
    #[must_use]
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    pub fn new(secrets: Arc<dyn SecretKey>, clock: Arc<dyn Clock>) -> Self {
        Self { secrets, clock }
    }

    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    fn mac(&self, payload: &str) -> Result<Vec<u8>, DomainError> {
        let key = self.secrets.key();
        let mut mac = HmacSha256::new_from_slice(&key)
            .map_err(|_| DomainError::unavailable("handoff signing key"))?;
        mac.update(payload.as_bytes());
        Ok(mac.finalize().into_bytes().to_vec())
    }
}

impl HandoffSigner for HmacHandoffSigner {
    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    fn issue(&self, user_id: UserId, ttl_seconds: i64) -> Result<String, DomainError> {
        let expires = self.clock.now().as_second() + ttl_seconds;
        let payload = format!("{user_id}.{expires}");
        let signature = self.mac(&payload)?;
        Ok(format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(payload.as_bytes()),
            URL_SAFE_NO_PAD.encode(signature)
        ))
    }

    ///
    /// # Errors
    ///
    /// Propagates the underlying port or validation error.
    fn verify(&self, token: &str) -> Result<UserId, DomainError> {
        let (payload_b64, signature_b64) = token.split_once('.').ok_or(DomainError::Forbidden)?;
        let payload_bytes = URL_SAFE_NO_PAD
            .decode(payload_b64)
            .map_err(|_| DomainError::Forbidden)?;
        let payload = String::from_utf8(payload_bytes).map_err(|_| DomainError::Forbidden)?;
        let presented = URL_SAFE_NO_PAD
            .decode(signature_b64)
            .map_err(|_| DomainError::Forbidden)?;
        let expected = self.mac(&payload)?;
        if !constant_time_eq(&presented, &expected) {
            return Err(DomainError::Forbidden);
        }
        let (user_text, expires_text) = payload.rsplit_once('.').ok_or(DomainError::Forbidden)?;
        let expires: i64 = expires_text.parse().map_err(|_| DomainError::Forbidden)?;
        if expires <= self.clock.now().as_second() {
            return Err(DomainError::Forbidden);
        }
        UserId::from_str(user_text).map_err(|_| DomainError::Forbidden)
    }
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right) {
        diff |= a ^ b;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use leaf_kernel::clock::FixedClock;

    struct StaticKey;
    impl SecretKey for StaticKey {
        fn key(&self) -> Vec<u8> {
            b"test-handoff-secret".to_vec()
        }
    }

    fn signer(at: &str) -> HmacHandoffSigner {
        let instant: jiff::Timestamp = at.parse().expect("valid instant");
        HmacHandoffSigner::new(Arc::new(StaticKey), Arc::new(FixedClock::new(instant)))
    }

    #[test]
    fn issued_token_verifies_for_its_user() {
        let signer = signer("2026-12-16T10:00:00Z");
        let user = UserId::new();
        let token = signer.issue(user, HANDOFF_TTL_SECONDS).expect("issue");
        assert_eq!(signer.verify(&token).expect("verify"), user);
    }

    #[test]
    fn forged_token_is_refused() {
        let signer = signer("2026-12-16T10:00:00Z");
        let token = signer.issue(UserId::new(), 300).expect("issue");
        let forged = format!("{token}x");
        assert_eq!(signer.verify(&forged), Err(DomainError::Forbidden));
    }

    #[test]
    fn token_signed_with_another_key_is_refused() {
        let signer = signer("2026-12-16T10:00:00Z");
        let other = HmacHandoffSigner::new(
            Arc::new(FixedClockKey),
            Arc::new(FixedClock::new(
                "2026-12-16T10:00:00Z".parse().expect("valid"),
            )),
        );
        let token = other.issue(UserId::new(), 300).expect("issue");
        assert_eq!(signer.verify(&token), Err(DomainError::Forbidden));
    }

    struct FixedClockKey;
    impl SecretKey for FixedClockKey {
        fn key(&self) -> Vec<u8> {
            b"a-different-secret".to_vec()
        }
    }

    #[test]
    fn expired_token_is_refused() {
        let issuer = signer("2026-12-16T10:00:00Z");
        let token = issuer.issue(UserId::new(), 300).expect("issue");
        let later = signer("2026-12-16T10:06:00Z");
        assert_eq!(later.verify(&token), Err(DomainError::Forbidden));
    }
}
