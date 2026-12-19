//! Signed, expiring transfer grants for direct file downloads and uploads.
//!
//! The panel mints a grant as `base64url(payload).base64url(hmac)`. The
//! payload names one server, one instance, one path, one action, and its
//! expiry, so neither the scope nor the deadline can be altered without
//! invalidating the signature.

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit, Mac};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use sha2::Sha256;

use crate::clock::Clock;
use crate::error::DomainError;
use crate::id::ServerId;

type HmacSha256 = Hmac<Sha256>;

/// How long a transfer grant stays valid by default (fifteen minutes).
pub const DEFAULT_TRANSFER_TTL_SECONDS: i64 = 900;

/// What a transfer grant authorizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferAction {
    /// Download a file.
    Download,
    /// Upload a file.
    Upload,
}

impl TransferAction {
    /// The wire form of the action.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Download => "download",
            Self::Upload => "upload",
        }
    }
}

/// A signed grant for moving one instance between two nodes.
///
/// The payload names the server, its node-side instance, both nodes, the
/// reserved allocations, and the expiry, so the scope and deadline cannot be
/// altered without invalidating the signature.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceTransferGrant {
    server_id: ServerId,
    instance: String,
    source_node: String,
    target_node: String,
    allocations: Vec<String>,
    expires_at: i64,
}

impl InstanceTransferGrant {
    /// Build a grant that expires at `expires_at` (Unix seconds).
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the instance or a node id is
    /// blank.
    pub fn new(
        server_id: ServerId,
        instance: String,
        source_node: String,
        target_node: String,
        allocations: Vec<String>,
        expires_at: i64,
    ) -> Result<Self, DomainError> {
        if instance.trim().is_empty() {
            return Err(DomainError::validation("instance", "blank"));
        }
        if source_node.trim().is_empty() {
            return Err(DomainError::validation("source_node", "blank"));
        }
        if target_node.trim().is_empty() {
            return Err(DomainError::validation("target_node", "blank"));
        }
        Ok(Self {
            server_id,
            instance,
            source_node,
            target_node,
            allocations,
            expires_at,
        })
    }

    /// The server the grant is scoped to.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.server_id
    }

    /// The node-side instance the grant is scoped to.
    #[must_use]
    pub fn instance(&self) -> &str {
        &self.instance
    }

    /// The node the instance leaves.
    #[must_use]
    pub fn source_node(&self) -> &str {
        &self.source_node
    }

    /// The node the instance moves to.
    #[must_use]
    pub fn target_node(&self) -> &str {
        &self.target_node
    }

    /// The allocations reserved for the instance on the target node.
    #[must_use]
    pub fn allocations(&self) -> &[String] {
        &self.allocations
    }

    /// When the grant expires, in Unix seconds.
    #[must_use]
    pub fn expires_at(&self) -> i64 {
        self.expires_at
    }

    /// Sign the grant into a URL-safe token.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the payload cannot be encoded
    /// or the key is unusable.
    pub fn mint(&self, key: &[u8]) -> Result<String, DomainError> {
        let payload = serde_json::to_vec(self)
            .map_err(|_| DomainError::unavailable("encoding the transfer grant"))?;
        let signature = mac(key, &payload)?;
        Ok(format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(&payload),
            URL_SAFE_NO_PAD.encode(signature)
        ))
    }

    /// Verify a token and return the grant it carries.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the token is malformed, its
    /// signature does not match, or it has expired at `now`.
    pub fn verify(token: &str, key: &[u8], now: Timestamp) -> Result<Self, DomainError> {
        let (payload_b64, signature_b64) = token.split_once('.').ok_or(DomainError::Forbidden)?;
        let payload = URL_SAFE_NO_PAD
            .decode(payload_b64)
            .map_err(|_| DomainError::Forbidden)?;
        let presented = URL_SAFE_NO_PAD
            .decode(signature_b64)
            .map_err(|_| DomainError::Forbidden)?;
        let expected = mac(key, &payload)?;
        if !constant_time_eq(&presented, &expected) {
            return Err(DomainError::Forbidden);
        }
        let grant: Self = serde_json::from_slice(&payload).map_err(|_| DomainError::Forbidden)?;
        if grant.expires_at <= now.as_second() {
            return Err(DomainError::Forbidden);
        }
        Ok(grant)
    }

    /// Verify that the token authorizes this instance transfer at `now`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the token is invalid, expired,
    /// or scoped to another instance, node, or allocation set.
    pub fn verify_for(
        token: &str,
        key: &[u8],
        now: Timestamp,
        instance: &str,
        source_node: &str,
        target_node: &str,
        allocations: &[String],
    ) -> Result<Self, DomainError> {
        let grant = Self::verify(token, key, now)?;
        if grant.instance != instance
            || grant.source_node != source_node
            || grant.target_node != target_node
            || grant.allocations != allocations
        {
            return Err(DomainError::Forbidden);
        }
        Ok(grant)
    }
}

/// A signed grant for one file transfer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferGrant {
    server_id: ServerId,
    instance: String,
    path: String,
    action: TransferAction,
    expires_at: i64,
}

impl TransferGrant {
    /// Build a grant that expires at `expires_at` (Unix seconds).
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the instance is blank.
    pub fn new(
        server_id: ServerId,
        instance: String,
        path: String,
        action: TransferAction,
        expires_at: i64,
    ) -> Result<Self, DomainError> {
        if instance.trim().is_empty() {
            return Err(DomainError::validation("instance", "blank"));
        }
        Ok(Self {
            server_id,
            instance,
            path,
            action,
            expires_at,
        })
    }

    /// The server the grant is scoped to.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.server_id
    }

    /// The node-side instance the grant is scoped to.
    #[must_use]
    pub fn instance(&self) -> &str {
        &self.instance
    }

    /// The file path the grant is scoped to.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The action the grant authorizes.
    #[must_use]
    pub fn action(&self) -> TransferAction {
        self.action
    }

    /// When the grant expires, in Unix seconds.
    #[must_use]
    pub fn expires_at(&self) -> i64 {
        self.expires_at
    }

    /// Sign the grant into a URL-safe token.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the payload cannot be encoded
    /// or the key is unusable.
    pub fn mint(&self, key: &[u8]) -> Result<String, DomainError> {
        let payload = serde_json::to_vec(self)
            .map_err(|_| DomainError::unavailable("encoding the transfer grant"))?;
        let signature = mac(key, &payload)?;
        Ok(format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(&payload),
            URL_SAFE_NO_PAD.encode(signature)
        ))
    }

    /// Verify a token and return the grant it carries.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the token is malformed, its
    /// signature does not match, or it has expired at `now`.
    pub fn verify(token: &str, key: &[u8], now: Timestamp) -> Result<Self, DomainError> {
        let (payload_b64, signature_b64) = token.split_once('.').ok_or(DomainError::Forbidden)?;
        let payload = URL_SAFE_NO_PAD
            .decode(payload_b64)
            .map_err(|_| DomainError::Forbidden)?;
        let presented = URL_SAFE_NO_PAD
            .decode(signature_b64)
            .map_err(|_| DomainError::Forbidden)?;
        let expected = mac(key, &payload)?;
        if !constant_time_eq(&presented, &expected) {
            return Err(DomainError::Forbidden);
        }
        let grant: Self = serde_json::from_slice(&payload).map_err(|_| DomainError::Forbidden)?;
        if grant.expires_at <= now.as_second() {
            return Err(DomainError::Forbidden);
        }
        Ok(grant)
    }

    /// Verify that the token authorizes `action` and `path` at `now`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the token is invalid, expired,
    /// or scoped to another action or path.
    pub fn verify_for(
        token: &str,
        key: &[u8],
        now: Timestamp,
        action: TransferAction,
        path: &str,
    ) -> Result<Self, DomainError> {
        let grant = Self::verify(token, key, now)?;
        if grant.action != action || grant.path != path {
            return Err(DomainError::Forbidden);
        }
        Ok(grant)
    }
}

/// Mints and verifies transfer grants with a configured key and clock.
pub struct TransferSigner {
    key: Vec<u8>,
    clock: Arc<dyn Clock>,
    ttl_seconds: i64,
}

impl TransferSigner {
    /// Build a signer over the configured key, clock, and lifetime.
    #[must_use]
    pub fn new(key: impl Into<Vec<u8>>, clock: Arc<dyn Clock>, ttl_seconds: i64) -> Self {
        Self {
            key: key.into(),
            clock,
            ttl_seconds,
        }
    }

    /// Mint a token for one transfer, returning the token and its expiry.
    ///
    /// # Errors
    ///
    /// Propagates the grant validation or encoding failure.
    pub fn mint(
        &self,
        server_id: ServerId,
        instance: String,
        path: String,
        action: TransferAction,
    ) -> Result<(String, Timestamp), DomainError> {
        let expires_at = self.clock.now().as_second() + self.ttl_seconds;
        let grant = TransferGrant::new(server_id, instance, path, action, expires_at)?;
        let token = grant.mint(&self.key)?;
        let expiry = Timestamp::from_second(expires_at)
            .map_err(|_| DomainError::unavailable("transfer expiry"))?;
        Ok((token, expiry))
    }

    /// Verify a token at the signer's clock.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for an invalid or expired token.
    pub fn verify(&self, token: &str) -> Result<TransferGrant, DomainError> {
        TransferGrant::verify(token, &self.key, self.clock.now())
    }

    /// Mint a token for one instance transfer, returning the token and expiry.
    ///
    /// # Errors
    ///
    /// Propagates the grant validation or encoding failure.
    pub fn mint_instance_transfer(
        &self,
        server_id: ServerId,
        instance: String,
        source_node: String,
        target_node: String,
        allocations: Vec<String>,
    ) -> Result<(String, Timestamp), DomainError> {
        let expires_at = self.clock.now().as_second() + self.ttl_seconds;
        let grant = InstanceTransferGrant::new(
            server_id,
            instance,
            source_node,
            target_node,
            allocations,
            expires_at,
        )?;
        let token = grant.mint(&self.key)?;
        let expiry = Timestamp::from_second(expires_at)
            .map_err(|_| DomainError::unavailable("transfer expiry"))?;
        Ok((token, expiry))
    }

    /// Verify an instance transfer token at the signer's clock.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for an invalid or expired token.
    pub fn verify_instance_transfer(
        &self,
        token: &str,
    ) -> Result<InstanceTransferGrant, DomainError> {
        InstanceTransferGrant::verify(token, &self.key, self.clock.now())
    }
}

fn mac(key: &[u8], payload: &[u8]) -> Result<Vec<u8>, DomainError> {
    let mut mac = HmacSha256::new_from_slice(key)
        .map_err(|_| DomainError::unavailable("transfer signing key"))?;
    mac.update(payload);
    Ok(mac.finalize().into_bytes().to_vec())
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
    use crate::clock::FixedClock;

    const KEY: &[u8] = b"test-transfer-secret";

    fn now() -> Timestamp {
        "2026-12-17T12:00:00Z".parse().expect("valid instant")
    }

    fn grant(action: TransferAction) -> TransferGrant {
        TransferGrant::new(
            ServerId::new(),
            "instance-1".to_owned(),
            "/data/world.zip".to_owned(),
            action,
            now().as_second() + 300,
        )
        .expect("valid grant")
    }

    #[test]
    fn a_grant_round_trips_through_its_token() {
        let grant = grant(TransferAction::Download);
        let token = grant.mint(KEY).expect("minted");

        let verified = TransferGrant::verify(&token, KEY, now()).expect("verified");

        assert_eq!(verified, grant);
    }

    #[test]
    fn an_expired_grant_is_rejected() {
        let grant = grant(TransferAction::Download);
        let token = grant.mint(KEY).expect("minted");
        let later = now() + jiff::SignedDuration::from_secs(301);

        assert_eq!(
            TransferGrant::verify(&token, KEY, later),
            Err(DomainError::Forbidden)
        );
    }

    #[test]
    fn an_altered_token_is_rejected() {
        let grant = grant(TransferAction::Download);
        let token = grant.mint(KEY).expect("minted");
        let mut altered = token.into_bytes();
        let last = altered.last_mut().expect("a non-empty token");
        *last = if *last == b'A' { b'B' } else { b'A' };

        assert_eq!(
            TransferGrant::verify(std::str::from_utf8(&altered).expect("ascii"), KEY, now()),
            Err(DomainError::Forbidden)
        );
    }

    #[test]
    fn a_token_signed_with_another_key_is_rejected() {
        let token = grant(TransferAction::Download).mint(KEY).expect("minted");

        assert_eq!(
            TransferGrant::verify(&token, b"another-key", now()),
            Err(DomainError::Forbidden)
        );
    }

    #[test]
    fn a_token_is_bound_to_its_action_and_path() {
        let token = grant(TransferAction::Upload).mint(KEY).expect("minted");

        assert_eq!(
            TransferGrant::verify_for(
                &token,
                KEY,
                now(),
                TransferAction::Download,
                "/data/world.zip"
            ),
            Err(DomainError::Forbidden)
        );
        assert_eq!(
            TransferGrant::verify_for(
                &token,
                KEY,
                now(),
                TransferAction::Upload,
                "/data/other.zip"
            ),
            Err(DomainError::Forbidden)
        );
        assert!(
            TransferGrant::verify_for(
                &token,
                KEY,
                now(),
                TransferAction::Upload,
                "/data/world.zip"
            )
            .is_ok()
        );
    }

    #[test]
    fn the_signer_mints_with_the_configured_lifetime() {
        let signer = TransferSigner::new(
            KEY.to_vec(),
            Arc::new(FixedClock::new(now())),
            DEFAULT_TRANSFER_TTL_SECONDS,
        );
        let (token, expires) = signer
            .mint(
                ServerId::new(),
                "instance-1".to_owned(),
                "/data/world.zip".to_owned(),
                TransferAction::Download,
            )
            .expect("minted");

        assert_eq!(
            expires.as_second(),
            now().as_second() + DEFAULT_TRANSFER_TTL_SECONDS
        );
        assert!(signer.verify(&token).is_ok());
    }

    #[test]
    fn an_instance_transfer_grant_round_trips_and_is_scoped() {
        let signer = TransferSigner::new(
            KEY.to_vec(),
            Arc::new(FixedClock::new(now())),
            DEFAULT_TRANSFER_TTL_SECONDS,
        );
        let server = ServerId::new();
        let allocations = vec!["alloc-1".to_owned()];
        let (token, expires) = signer
            .mint_instance_transfer(
                server,
                "leaf-abc".to_owned(),
                "node-a".to_owned(),
                "node-b".to_owned(),
                allocations.clone(),
            )
            .expect("minted");

        assert_eq!(
            expires.as_second(),
            now().as_second() + DEFAULT_TRANSFER_TTL_SECONDS
        );
        let grant = signer.verify_instance_transfer(&token).expect("verified");
        assert_eq!(grant.server_id(), server);
        assert_eq!(grant.instance(), "leaf-abc");
        assert_eq!(grant.allocations(), allocations.as_slice());
        assert_eq!(
            InstanceTransferGrant::verify_for(
                &token,
                KEY,
                now(),
                "leaf-other",
                "node-a",
                "node-b",
                &allocations
            ),
            Err(DomainError::Forbidden)
        );
        assert_eq!(
            InstanceTransferGrant::verify_for(
                &token,
                KEY,
                now(),
                "leaf-abc",
                "node-a",
                "node-c",
                &allocations
            ),
            Err(DomainError::Forbidden)
        );
        let later = now() + jiff::SignedDuration::from_secs(901);
        assert_eq!(
            InstanceTransferGrant::verify(&token, KEY, later),
            Err(DomainError::Forbidden)
        );
    }
}
