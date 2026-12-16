//! Configuration-backed signing key for handoff tokens.

use crate::ports::SecretKey;

/// A `SecretKey` holding the configured handoff secret in memory.
#[derive(Debug, Clone)]
pub struct StaticSecretKey {
    key: Vec<u8>,
}

impl StaticSecretKey {
    /// Build from raw key bytes.
    #[must_use]
    pub fn new(key: impl Into<Vec<u8>>) -> Self {
        Self { key: key.into() }
    }
}

impl SecretKey for StaticSecretKey {
    fn key(&self) -> Vec<u8> {
        self.key.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_secret_key_returns_the_configured_bytes() {
        let key = StaticSecretKey::new("handoff-secret");

        assert_eq!(key.key(), b"handoff-secret");
    }

    #[test]
    fn static_secret_key_accepts_owned_bytes() {
        let key = StaticSecretKey::new(vec![1, 2, 3]);

        assert_eq!(key.key(), vec![1, 2, 3]);
    }
}
