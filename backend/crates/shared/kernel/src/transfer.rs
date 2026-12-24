//! Signed, expiring transfer grants for direct file downloads, uploads, and
//! instance transfers.
//!
//! The panel mints a grant as `base64url(payload).base64url(signature)`, where
//! the signature is the panel's hybrid Ed25519 + ML-DSA-65 signature. The
//! payload names the server, the instance, the node scope, the action and path
//! where applicable, and the expiry, so neither scope nor deadline can be
//! altered without invalidating the signature. Nodes verify with the panel
//! identity pinned in their configuration; no shared secret is stored on a
//! node.

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jiff::Timestamp;
use pq_envelope::{HybridSignature, HybridSigningKey, HybridVerifyingKey};
use serde::{Deserialize, Serialize};

use crate::clock::Clock;
use crate::error::DomainError;
use crate::id::ServerId;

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

    /// Sign the grant into a URL-safe token with the panel signing key.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the payload cannot be encoded
    /// or signed.
    pub fn mint(&self, key: &HybridSigningKey) -> Result<String, DomainError> {
        sign_grant(self, key)
    }

    /// Verify a token and return the grant it carries.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the token is malformed, its
    /// signature does not match, or it has expired at `now`.
    pub fn verify(
        token: &str,
        key: &HybridVerifyingKey,
        now: Timestamp,
    ) -> Result<Self, DomainError> {
        let payload = verify_grant(token, key)?;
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
        key: &HybridVerifyingKey,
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
    node: String,
    path: String,
    action: TransferAction,
    expires_at: i64,
}

impl TransferGrant {
    /// Build a grant that expires at `expires_at` (Unix seconds).
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the instance or node is blank.
    pub fn new(
        server_id: ServerId,
        instance: String,
        node: String,
        path: String,
        action: TransferAction,
        expires_at: i64,
    ) -> Result<Self, DomainError> {
        if instance.trim().is_empty() {
            return Err(DomainError::validation("instance", "blank"));
        }
        if node.trim().is_empty() {
            return Err(DomainError::validation("node", "blank"));
        }
        Ok(Self {
            server_id,
            instance,
            node,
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

    /// The node the grant is scoped to.
    #[must_use]
    pub fn node(&self) -> &str {
        &self.node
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

    /// Sign the grant into a URL-safe token with the panel signing key.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the payload cannot be encoded
    /// or signed.
    pub fn mint(&self, key: &HybridSigningKey) -> Result<String, DomainError> {
        sign_grant(self, key)
    }

    /// Verify a token and return the grant it carries.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the token is malformed, its
    /// signature does not match, or it has expired at `now`.
    pub fn verify(
        token: &str,
        key: &HybridVerifyingKey,
        now: Timestamp,
    ) -> Result<Self, DomainError> {
        let payload = verify_grant(token, key)?;
        let grant: Self = serde_json::from_slice(&payload).map_err(|_| DomainError::Forbidden)?;
        if grant.expires_at <= now.as_second() {
            return Err(DomainError::Forbidden);
        }
        Ok(grant)
    }

    /// Verify that the token authorizes `action`, `path`, and `node` at `now`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the token is invalid, expired,
    /// or scoped to another action, path, or node.
    pub fn verify_for(
        token: &str,
        key: &HybridVerifyingKey,
        now: Timestamp,
        action: TransferAction,
        path: &str,
        node: &str,
    ) -> Result<Self, DomainError> {
        let grant = Self::verify(token, key, now)?;
        if grant.action != action || grant.path != path || grant.node != node {
            return Err(DomainError::Forbidden);
        }
        Ok(grant)
    }
}

fn sign_grant<T: Serialize>(grant: &T, key: &HybridSigningKey) -> Result<String, DomainError> {
    let payload =
        serde_json::to_vec(grant).map_err(|_| DomainError::unavailable("encoding the grant"))?;
    let signature = key
        .sign(&payload)
        .map_err(|error| DomainError::unavailable(error.to_string()))?;
    let signature_json = serde_json::to_vec(&signature)
        .map_err(|_| DomainError::unavailable("encoding the grant signature"))?;
    Ok(format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(&payload),
        URL_SAFE_NO_PAD.encode(signature_json)
    ))
}

fn verify_grant(token: &str, key: &HybridVerifyingKey) -> Result<Vec<u8>, DomainError> {
    let (payload_b64, signature_b64) = token.split_once('.').ok_or(DomainError::Forbidden)?;
    let payload = URL_SAFE_NO_PAD
        .decode(payload_b64)
        .map_err(|_| DomainError::Forbidden)?;
    let signature_bytes = URL_SAFE_NO_PAD
        .decode(signature_b64)
        .map_err(|_| DomainError::Forbidden)?;
    let signature: HybridSignature =
        serde_json::from_slice(&signature_bytes).map_err(|_| DomainError::Forbidden)?;
    key.verify(&payload, &signature)
        .map_err(|_| DomainError::Forbidden)?;
    Ok(payload)
}

/// Mints and verifies transfer grants with the panel signing key and clock.
pub struct TransferSigner {
    signing: Arc<HybridSigningKey>,
    verifying: HybridVerifyingKey,
    clock: Arc<dyn Clock>,
    ttl_seconds: i64,
}

impl TransferSigner {
    /// Build a signer over the panel signing key, clock, and lifetime.
    #[must_use]
    pub fn new(signing: Arc<HybridSigningKey>, clock: Arc<dyn Clock>, ttl_seconds: i64) -> Self {
        let verifying = signing.verifying_key();
        Self {
            signing,
            verifying,
            clock,
            ttl_seconds,
        }
    }

    /// The panel verifying key credentials are checked against.
    #[must_use]
    pub fn verifying_key(&self) -> &HybridVerifyingKey {
        &self.verifying
    }

    /// Mint a token for one file transfer, returning the token and its expiry.
    ///
    /// # Errors
    ///
    /// Propagates the grant validation or encoding failure.
    pub fn mint(
        &self,
        server_id: ServerId,
        instance: String,
        node: String,
        path: String,
        action: TransferAction,
    ) -> Result<(String, Timestamp), DomainError> {
        let expires_at = self.clock.now().as_second() + self.ttl_seconds;
        let grant = TransferGrant::new(server_id, instance, node, path, action, expires_at)?;
        let token = grant.mint(&self.signing)?;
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
        TransferGrant::verify(token, &self.verifying, self.clock.now())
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
        let token = grant.mint(&self.signing)?;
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
        InstanceTransferGrant::verify(token, &self.verifying, self.clock.now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::FixedClock;
    use pq_envelope::IdentityKeypair;

    fn now() -> Timestamp {
        "2026-12-17T12:00:00Z".parse().expect("valid instant")
    }

    fn panel() -> (Arc<HybridSigningKey>, HybridVerifyingKey) {
        let identity = IdentityKeypair::generate().expect("panel identity");
        (
            Arc::new(identity.signing().clone()),
            identity.public().signing().clone(),
        )
    }

    fn grant(node: &str, action: TransferAction) -> TransferGrant {
        TransferGrant::new(
            ServerId::new(),
            "instance-1".to_owned(),
            node.to_owned(),
            "/data/world.zip".to_owned(),
            action,
            now().as_second() + 300,
        )
        .expect("valid grant")
    }

    #[test]
    fn a_grant_round_trips_through_its_token() {
        let (signing, verifying) = panel();
        let grant = grant("node-a", TransferAction::Download);
        let token = grant.mint(&signing).expect("minted");

        let verified = TransferGrant::verify(&token, &verifying, now()).expect("verified");
        assert_eq!(verified, grant);
    }

    #[test]
    fn an_expired_grant_is_rejected() {
        let (signing, verifying) = panel();
        let grant = grant("node-a", TransferAction::Download);
        let token = grant.mint(&signing).expect("minted");
        let later = now() + jiff::SignedDuration::from_secs(301);
        assert_eq!(
            TransferGrant::verify(&token, &verifying, later),
            Err(DomainError::Forbidden)
        );
    }

    #[test]
    fn an_altered_token_is_rejected() {
        let (signing, verifying) = panel();
        let grant = grant("node-a", TransferAction::Download);
        let token = grant.mint(&signing).expect("minted");
        let mut altered = token.into_bytes();
        let last = altered.last_mut().expect("a non-empty token");
        *last = if *last == b'A' { b'B' } else { b'A' };
        assert_eq!(
            TransferGrant::verify(
                std::str::from_utf8(&altered).expect("ascii"),
                &verifying,
                now()
            ),
            Err(DomainError::Forbidden)
        );
    }

    #[test]
    fn a_token_signed_by_another_key_is_rejected() {
        let (signing, _) = panel();
        let (_, other) = panel();
        let token = grant("node-a", TransferAction::Download)
            .mint(&signing)
            .expect("minted");
        assert_eq!(
            TransferGrant::verify(&token, &other, now()),
            Err(DomainError::Forbidden)
        );
    }

    #[test]
    fn a_token_is_bound_to_its_action_path_and_node() {
        let (signing, verifying) = panel();
        let token = grant("node-a", TransferAction::Upload)
            .mint(&signing)
            .expect("minted");

        assert_eq!(
            TransferGrant::verify_for(
                &token,
                &verifying,
                now(),
                TransferAction::Download,
                "/data/world.zip",
                "node-a"
            ),
            Err(DomainError::Forbidden)
        );
        assert_eq!(
            TransferGrant::verify_for(
                &token,
                &verifying,
                now(),
                TransferAction::Upload,
                "/data/other.zip",
                "node-a"
            ),
            Err(DomainError::Forbidden)
        );
        assert_eq!(
            TransferGrant::verify_for(
                &token,
                &verifying,
                now(),
                TransferAction::Upload,
                "/data/world.zip",
                "node-b"
            ),
            Err(DomainError::Forbidden)
        );
        assert!(
            TransferGrant::verify_for(
                &token,
                &verifying,
                now(),
                TransferAction::Upload,
                "/data/world.zip",
                "node-a"
            )
            .is_ok()
        );
    }

    #[test]
    fn the_signer_mints_with_the_configured_lifetime() {
        let (signing, verifying) = panel();
        let signer = TransferSigner::new(
            signing,
            Arc::new(FixedClock::new(now())),
            DEFAULT_TRANSFER_TTL_SECONDS,
        );
        let (token, expires) = signer
            .mint(
                ServerId::new(),
                "instance-1".to_owned(),
                "node-a".to_owned(),
                "/data/world.zip".to_owned(),
                TransferAction::Download,
            )
            .expect("minted");
        assert_eq!(
            expires.as_second(),
            now().as_second() + DEFAULT_TRANSFER_TTL_SECONDS
        );
        assert!(signer.verify(&token).is_ok());
        assert_eq!(signer.verifying_key(), &verifying);
    }

    #[test]
    fn an_instance_transfer_grant_round_trips_and_is_scoped() {
        let (signing, verifying) = panel();
        let signer = TransferSigner::new(
            signing,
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
                &verifying,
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
                &verifying,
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
            InstanceTransferGrant::verify(&token, &verifying, later),
            Err(DomainError::Forbidden)
        );
    }
}
