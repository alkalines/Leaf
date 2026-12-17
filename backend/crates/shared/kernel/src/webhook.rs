//! Webhook payload signing.

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

/// Sign a webhook body with `secret`, returning lowercase hex.
#[must_use]
pub fn signature(secret: &str, body: &[u8]) -> String {
    let Ok(mut mac) = HmacSha256::new_from_slice(secret.as_bytes()) else {
        return String::new();
    };
    mac.update(body);
    hex::encode(mac.finalize().into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signature_matches_the_secret_and_body() {
        let signature = signature("secret", b"body");
        assert_eq!(signature.len(), 64);
        assert_ne!(signature, self::signature("secret", b"other"));
        assert_ne!(signature, self::signature("another", b"body"));
    }
}
