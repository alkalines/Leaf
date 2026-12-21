//! Panel-signed asymmetric grants for node operations.
//!
//! The panel signs a [`GrantClaims`] document with its Ed25519 grant key and
//! hands the node a token of the form `leafgrant1.<payload>.<signature>`. The
//! node verifies the token with the public key only and checks that every
//! binding (audience, node, instance, action, path or object, size, expiry)
//! matches the operation it is about to perform. Single-use grants are consumed
//! through a [`GrantReplayGuard`] so a captured token cannot be presented twice.

use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;
use std::sync::Mutex;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::error::DomainError;

/// Version of the grant claims schema and token prefix.
pub const GRANT_VERSION: u8 = 1;

/// Prefix every grant token starts with.
pub const GRANT_TOKEN_PREFIX: &str = "leafgrant1";

/// Default lifetime of a grant, in seconds (five minutes).
pub const DEFAULT_GRANT_TTL_SECONDS: i64 = 300;

/// Maximum accepted clock skew for a grant's `issued_at`, in seconds.
const NOT_YET_VALID_SKEW_SECONDS: i64 = 60;

/// A unique grant identifier.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct GrantId(String);

impl GrantId {
    /// Mint a fresh unique identifier.
    #[must_use]
    pub fn generate() -> Self {
        Self(Uuid::now_v7().to_string())
    }

    /// Validate an identifier from a token or a test.
    ///
    /// # Errors
    ///
    /// Returns [`GrantError::BlankField`] when the value is blank and
    /// [`GrantError::FieldTooLong`] when it exceeds 64 characters.
    pub fn new(value: impl Into<String>) -> Result<Self, GrantError> {
        let value = value.into();
        if value.trim().is_empty() {
            return Err(GrantError::BlankField { field: "grant id" });
        }
        if value.len() > 64 {
            return Err(GrantError::FieldTooLong { field: "grant id" });
        }
        Ok(Self(value))
    }

    /// The identifier as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for GrantId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// The instance a grant is scoped to: kind plus provider id.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GrantInstance {
    kind: String,
    id: String,
}

impl GrantInstance {
    /// Build an instance binding.
    ///
    /// # Errors
    ///
    /// Returns [`GrantError::BlankField`] when the kind or id is blank.
    pub fn new(kind: impl Into<String>, id: impl Into<String>) -> Result<Self, GrantError> {
        let kind = kind.into();
        let id = id.into();
        if kind.trim().is_empty() {
            return Err(GrantError::BlankField {
                field: "instance kind",
            });
        }
        if id.trim().is_empty() {
            return Err(GrantError::BlankField {
                field: "instance id",
            });
        }
        Ok(Self { kind, id })
    }

    /// The instance kind, such as `vm`, `container`, or `game`.
    #[must_use]
    pub fn kind(&self) -> &str {
        &self.kind
    }

    /// The node-side provider id.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }
}

/// The bindings a signed grant carries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantClaims {
    version: u8,
    id: GrantId,
    audience: String,
    node_id: String,
    instance: Option<GrantInstance>,
    action: String,
    resource: Option<String>,
    max_size: Option<u64>,
    issued_at: i64,
    expires_at: i64,
    single_use: bool,
}

impl GrantClaims {
    /// Build a grant for one action on one node, valid from `issued_at` until
    /// `expires_at` (Unix seconds).
    ///
    /// # Errors
    ///
    /// Returns [`GrantError::BlankField`] for an empty audience, node, or
    /// action, and [`GrantError::InvalidLifetime`] when the expiry is not after
    /// the issue time.
    pub fn new(
        audience: impl Into<String>,
        node_id: impl Into<String>,
        action: impl Into<String>,
        issued_at: i64,
        expires_at: i64,
    ) -> Result<Self, GrantError> {
        let audience = audience.into();
        let node_id = node_id.into();
        let action = action.into();
        require_text("audience", &audience)?;
        require_text("node", &node_id)?;
        require_text("action", &action)?;
        if expires_at <= issued_at {
            return Err(GrantError::InvalidLifetime);
        }
        Ok(Self {
            version: GRANT_VERSION,
            id: GrantId::generate(),
            audience,
            node_id,
            instance: None,
            action,
            resource: None,
            max_size: None,
            issued_at,
            expires_at,
            single_use: false,
        })
    }

    /// Replace the unique identifier, for tests and deterministic callers.
    #[must_use]
    pub fn with_id(mut self, id: GrantId) -> Self {
        self.id = id;
        self
    }

    /// Bind the grant to one instance.
    #[must_use]
    pub fn with_instance(mut self, instance: GrantInstance) -> Self {
        self.instance = Some(instance);
        self
    }

    /// Bind the grant to one path or object.
    ///
    /// # Errors
    ///
    /// Returns [`GrantError::BlankField`] when the resource is blank.
    pub fn with_resource(mut self, resource: impl Into<String>) -> Result<Self, GrantError> {
        let resource = resource.into();
        require_text("resource", &resource)?;
        self.resource = Some(resource);
        Ok(self)
    }

    /// Cap the size in bytes the grant allows.
    #[must_use]
    pub fn with_max_size(mut self, max_size: u64) -> Self {
        self.max_size = Some(max_size);
        self
    }

    /// Mark the grant single-use, so the node refuses a second presentation.
    #[must_use]
    pub fn single_use(mut self) -> Self {
        self.single_use = true;
        self
    }

    /// The unique identifier.
    #[must_use]
    pub fn id(&self) -> &GrantId {
        &self.id
    }

    /// The audience the grant is addressed to.
    #[must_use]
    pub fn audience(&self) -> &str {
        &self.audience
    }

    /// The node the grant is bound to.
    #[must_use]
    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    /// The instance the grant is bound to, when any.
    #[must_use]
    pub fn instance(&self) -> Option<&GrantInstance> {
        self.instance.as_ref()
    }

    /// The action the grant authorizes.
    #[must_use]
    pub fn action(&self) -> &str {
        &self.action
    }

    /// The path or object the grant is bound to, when any.
    #[must_use]
    pub fn resource(&self) -> Option<&str> {
        self.resource.as_deref()
    }

    /// The size cap in bytes, when any.
    #[must_use]
    pub fn max_size(&self) -> Option<u64> {
        self.max_size
    }

    /// When the grant was issued, in Unix seconds.
    #[must_use]
    pub fn issued_at(&self) -> i64 {
        self.issued_at
    }

    /// When the grant expires, in Unix seconds.
    #[must_use]
    pub fn expires_at(&self) -> i64 {
        self.expires_at
    }

    /// Whether the grant is single-use.
    #[must_use]
    pub fn is_single_use(&self) -> bool {
        self.single_use
    }

    /// Whether the grant has expired at `now`.
    #[must_use]
    pub fn is_expired(&self, now: Timestamp) -> bool {
        self.expires_at <= now.as_second()
    }

    /// Encode the claims as canonical JSON bytes.
    ///
    /// # Errors
    ///
    /// Returns [`GrantError::Malformed`] when the claims cannot be serialized.
    pub fn payload(&self) -> Result<Vec<u8>, GrantError> {
        serde_json::to_vec(self).map_err(|_| GrantError::Malformed)
    }

    /// Sign the claims into a token with the panel's Ed25519 grant key.
    ///
    /// # Errors
    ///
    /// Returns [`GrantError::Malformed`] when the claims cannot be encoded.
    pub fn sign(&self, key: &SigningKey) -> Result<String, GrantError> {
        let payload = self.payload()?;
        let signature = key.sign(&payload);
        Ok(format!(
            "{GRANT_TOKEN_PREFIX}.{}.{}",
            URL_SAFE_NO_PAD.encode(&payload),
            URL_SAFE_NO_PAD.encode(signature.to_bytes())
        ))
    }
}

/// What a node operation expects a grant to authorize.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantRequest {
    audience: String,
    node_id: String,
    instance: Option<GrantInstance>,
    action: String,
    resource: Option<String>,
    size: Option<u64>,
}

impl GrantRequest {
    /// Build the expected bindings for one operation.
    ///
    /// # Errors
    ///
    /// Returns [`GrantError::BlankField`] for an empty audience, node, or
    /// action.
    pub fn new(
        audience: impl Into<String>,
        node_id: impl Into<String>,
        action: impl Into<String>,
    ) -> Result<Self, GrantError> {
        let audience = audience.into();
        let node_id = node_id.into();
        let action = action.into();
        require_text("audience", &audience)?;
        require_text("node", &node_id)?;
        require_text("action", &action)?;
        Ok(Self {
            audience,
            node_id,
            instance: None,
            action,
            resource: None,
            size: None,
        })
    }

    /// Expect the grant to name this instance.
    #[must_use]
    pub fn with_instance(mut self, instance: GrantInstance) -> Self {
        self.instance = Some(instance);
        self
    }

    /// Expect the grant to name this path or object.
    ///
    /// # Errors
    ///
    /// Returns [`GrantError::BlankField`] when the resource is blank.
    pub fn with_resource(mut self, resource: impl Into<String>) -> Result<Self, GrantError> {
        let resource = resource.into();
        require_text("resource", &resource)?;
        self.resource = Some(resource);
        Ok(self)
    }

    /// The size in bytes the operation will transfer.
    #[must_use]
    pub fn with_size(mut self, size: u64) -> Self {
        self.size = Some(size);
        self
    }
}

/// The panel's Ed25519 public grant key, the only material a node holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GrantPublicKey([u8; 32]);

impl GrantPublicKey {
    /// Wrap raw public key bytes.
    #[must_use]
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The raw public key bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Build a verifier from this key.
    ///
    /// # Errors
    ///
    /// Returns [`GrantError::InvalidKey`] when the bytes are not a valid
    /// Ed25519 public key.
    pub fn verifier(&self) -> Result<GrantVerifier, GrantError> {
        let key = VerifyingKey::from_bytes(&self.0).map_err(|_| GrantError::InvalidKey)?;
        if key.is_weak() {
            return Err(GrantError::InvalidKey);
        }
        Ok(GrantVerifier { key })
    }
}

impl FromStr for GrantPublicKey {
    type Err = GrantError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let bytes = URL_SAFE_NO_PAD
            .decode(text.trim())
            .map_err(|_| GrantError::InvalidKey)?;
        let bytes: [u8; 32] = bytes.try_into().map_err(|_| GrantError::InvalidKey)?;
        Ok(Self(bytes))
    }
}

impl fmt::Display for GrantPublicKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&URL_SAFE_NO_PAD.encode(self.0))
    }
}

/// Verifies grant tokens with public material only.
#[derive(Debug, Clone)]
pub struct GrantVerifier {
    key: VerifyingKey,
}

impl GrantVerifier {
    /// Verify a token's signature and decode its claims, without checking the
    /// bindings or the expiry.
    ///
    /// # Errors
    ///
    /// Returns [`GrantError::Malformed`] for a malformed token,
    /// [`GrantError::UnsupportedVersion`] for another schema version, and
    /// [`GrantError::InvalidSignature`] when the signature does not verify.
    pub fn verify(&self, token: &str) -> Result<GrantClaims, GrantError> {
        let mut parts = token.split('.');
        let prefix = parts.next().ok_or(GrantError::Malformed)?;
        let payload_b64 = parts.next().ok_or(GrantError::Malformed)?;
        let signature_b64 = parts.next().ok_or(GrantError::Malformed)?;
        if parts.next().is_some() || prefix != GRANT_TOKEN_PREFIX {
            return Err(GrantError::Malformed);
        }
        let payload = URL_SAFE_NO_PAD
            .decode(payload_b64)
            .map_err(|_| GrantError::Malformed)?;
        let signature_bytes = URL_SAFE_NO_PAD
            .decode(signature_b64)
            .map_err(|_| GrantError::Malformed)?;
        let signature_bytes: [u8; 64] = signature_bytes
            .try_into()
            .map_err(|_| GrantError::Malformed)?;
        let signature = Signature::from_bytes(&signature_bytes);
        self.key
            .verify_strict(&payload, &signature)
            .map_err(|_| GrantError::InvalidSignature)?;
        let claims: GrantClaims =
            serde_json::from_slice(&payload).map_err(|_| GrantError::Malformed)?;
        if claims.version != GRANT_VERSION {
            return Err(GrantError::UnsupportedVersion);
        }
        Ok(claims)
    }

    /// Verify a token and check that it authorizes `request` at `now`.
    ///
    /// # Errors
    ///
    /// Returns the matching [`GrantError`] when the signature, expiry, or any
    /// binding (audience, node, instance, action, path or object, size) does
    /// not match the request.
    pub fn authorize(
        &self,
        token: &str,
        request: &GrantRequest,
        now: Timestamp,
    ) -> Result<GrantClaims, GrantError> {
        let claims = self.verify(token)?;
        if claims.expires_at <= now.as_second() {
            return Err(GrantError::Expired);
        }
        if claims.issued_at > now.as_second() + NOT_YET_VALID_SKEW_SECONDS {
            return Err(GrantError::NotYetValid);
        }
        if claims.audience != request.audience {
            return Err(GrantError::WrongAudience);
        }
        if claims.node_id != request.node_id {
            return Err(GrantError::WrongNode);
        }
        if claims.instance != request.instance {
            return Err(GrantError::WrongInstance);
        }
        if claims.action != request.action {
            return Err(GrantError::WrongAction);
        }
        if claims.resource != request.resource {
            return Err(GrantError::WrongResource);
        }
        if let Some(max_size) = claims.max_size {
            match request.size {
                Some(size) if size <= max_size => {}
                _ => return Err(GrantError::SizeExceeded),
            }
        }
        Ok(claims)
    }
}

/// Consumes single-use grant ids and refuses a second presentation.
#[derive(Debug, Default)]
pub struct GrantReplayGuard {
    seen: Mutex<HashMap<GrantId, i64>>,
}

impl GrantReplayGuard {
    /// Build an empty guard.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Record a single-use grant, refusing an id that was already consumed.
    ///
    /// # Errors
    ///
    /// Returns [`GrantError::Replayed`] when a single-use id was seen before.
    pub fn consume(&self, claims: &GrantClaims, now: Timestamp) -> Result<(), GrantError> {
        if !claims.single_use {
            return Ok(());
        }
        let mut seen = self.lock();
        let now_second = now.as_second();
        seen.retain(|_, expires_at| *expires_at > now_second);
        if seen.contains_key(&claims.id) {
            return Err(GrantError::Replayed);
        }
        seen.insert(claims.id.clone(), claims.expires_at);
        Ok(())
    }

    /// Verify a token against `request` and consume it when single-use.
    ///
    /// # Errors
    ///
    /// Returns the matching [`GrantError`] from verification or replay refusal.
    pub fn authorize(
        &self,
        verifier: &GrantVerifier,
        token: &str,
        request: &GrantRequest,
        now: Timestamp,
    ) -> Result<GrantClaims, GrantError> {
        let claims = verifier.authorize(token, request, now)?;
        self.consume(&claims, now)?;
        Ok(claims)
    }

    /// Number of retained single-use ids, for tests.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    /// Whether no single-use id is retained.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<GrantId, i64>> {
        match self.seen.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

/// Why a grant was refused or could not be built.
#[derive(Debug, Error)]
pub enum GrantError {
    /// The token or payload is not well formed.
    #[error("malformed grant")]
    Malformed,
    /// The grant schema version is not supported.
    #[error("unsupported grant version")]
    UnsupportedVersion,
    /// The verification key is not a valid Ed25519 public key.
    #[error("invalid grant verification key")]
    InvalidKey,
    /// The signature does not verify with the panel's public key.
    #[error("grant signature does not verify")]
    InvalidSignature,
    /// The grant has expired.
    #[error("grant expired")]
    Expired,
    /// The grant is issued in the future.
    #[error("grant is not yet valid")]
    NotYetValid,
    /// The grant names another audience.
    #[error("grant is for another audience")]
    WrongAudience,
    /// The grant names another node.
    #[error("grant is for another node")]
    WrongNode,
    /// The grant names another instance or none.
    #[error("grant is for another instance")]
    WrongInstance,
    /// The grant authorizes another action.
    #[error("grant authorizes another action")]
    WrongAction,
    /// The grant names another path or object.
    #[error("grant names another resource")]
    WrongResource,
    /// The requested size exceeds the grant's cap.
    #[error("requested size exceeds the grant")]
    SizeExceeded,
    /// A single-use grant was presented again.
    #[error("grant was already used")]
    Replayed,
    /// A required field is blank.
    #[error("{field} is blank")]
    BlankField {
        /// The blank field.
        field: &'static str,
    },
    /// A field exceeds its maximum length.
    #[error("{field} is too long")]
    FieldTooLong {
        /// The oversized field.
        field: &'static str,
    },
    /// The expiry is not after the issue time.
    #[error("grant expiry must be after its issue time")]
    InvalidLifetime,
}

impl From<GrantError> for DomainError {
    fn from(error: GrantError) -> Self {
        match error {
            GrantError::BlankField { field } => DomainError::validation(field, "blank"),
            GrantError::FieldTooLong { field } => DomainError::validation(field, "too long"),
            GrantError::InvalidLifetime => {
                DomainError::validation("expires_at", "not after issued_at")
            }
            GrantError::InvalidKey => DomainError::unavailable("the grant verification key"),
            _ => DomainError::Forbidden,
        }
    }
}

fn require_text(field: &'static str, value: &str) -> Result<(), GrantError> {
    if value.trim().is_empty() {
        return Err(GrantError::BlankField { field });
    }
    if value.len() > 512 {
        return Err(GrantError::FieldTooLong { field });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signing_key() -> SigningKey {
        SigningKey::from_bytes(&[7u8; 32])
    }

    fn public_key(key: &SigningKey) -> GrantPublicKey {
        GrantPublicKey::from_bytes(key.verifying_key().to_bytes())
    }

    fn at(second: i64) -> Timestamp {
        Timestamp::from_second(second).expect("a valid timestamp")
    }

    fn claims() -> GrantClaims {
        GrantClaims::new("node", "node-1", "file.download", 1_000, 1_600)
            .expect("valid claims")
            .with_instance(GrantInstance::new("vm", "leaf-abc").expect("valid instance"))
            .with_resource("/srv/file.txt")
            .expect("valid resource")
            .with_max_size(1_024)
            .single_use()
    }

    fn request() -> GrantRequest {
        GrantRequest::new("node", "node-1", "file.download")
            .expect("valid request")
            .with_instance(GrantInstance::new("vm", "leaf-abc").expect("valid instance"))
            .with_resource("/srv/file.txt")
            .expect("valid resource")
            .with_size(512)
    }

    #[test]
    fn valid_grant_is_accepted_for_the_matching_request() {
        let key = signing_key();
        let token = claims().sign(&key).expect("signs");
        let verifier = public_key(&key).verifier().expect("valid key");
        let granted = verifier
            .authorize(&token, &request(), at(1_100))
            .expect("accepted");
        assert_eq!(granted.action(), "file.download");
        assert_eq!(granted.node_id(), "node-1");
        assert!(granted.is_single_use());
    }

    #[test]
    fn expired_grant_is_refused() {
        let key = signing_key();
        let token = claims().sign(&key).expect("signs");
        let verifier = public_key(&key).verifier().expect("valid key");
        let error = verifier
            .authorize(&token, &request(), at(1_600))
            .expect_err("expired");
        assert!(matches!(error, GrantError::Expired));
    }

    #[test]
    fn future_issued_grant_is_refused() {
        let key = signing_key();
        let token = claims().sign(&key).expect("signs");
        let verifier = public_key(&key).verifier().expect("valid key");
        let error = verifier
            .authorize(&token, &request(), at(900))
            .expect_err("not yet valid");
        assert!(matches!(error, GrantError::NotYetValid));
    }

    #[test]
    fn wrong_audience_node_instance_action_resource_or_size_is_refused() {
        let key = signing_key();
        let token = claims().sign(&key).expect("signs");
        let verifier = public_key(&key).verifier().expect("valid key");
        let now = at(1_100);

        let wrong_audience = GrantRequest::new("panel", "node-1", "file.download")
            .expect("valid")
            .with_instance(GrantInstance::new("vm", "leaf-abc").expect("valid"))
            .with_resource("/srv/file.txt")
            .expect("valid")
            .with_size(512);
        assert!(matches!(
            verifier.authorize(&token, &wrong_audience, now),
            Err(GrantError::WrongAudience)
        ));

        let wrong_node = GrantRequest::new("node", "node-2", "file.download")
            .expect("valid")
            .with_instance(GrantInstance::new("vm", "leaf-abc").expect("valid"))
            .with_resource("/srv/file.txt")
            .expect("valid")
            .with_size(512);
        assert!(matches!(
            verifier.authorize(&token, &wrong_node, now),
            Err(GrantError::WrongNode)
        ));

        let wrong_instance = GrantRequest::new("node", "node-1", "file.download")
            .expect("valid")
            .with_instance(GrantInstance::new("container", "leaf-abc").expect("valid"))
            .with_resource("/srv/file.txt")
            .expect("valid")
            .with_size(512);
        assert!(matches!(
            verifier.authorize(&token, &wrong_instance, now),
            Err(GrantError::WrongInstance)
        ));

        let wrong_action = GrantRequest::new("node", "node-1", "file.upload")
            .expect("valid")
            .with_instance(GrantInstance::new("vm", "leaf-abc").expect("valid"))
            .with_resource("/srv/file.txt")
            .expect("valid")
            .with_size(512);
        assert!(matches!(
            verifier.authorize(&token, &wrong_action, now),
            Err(GrantError::WrongAction)
        ));

        let wrong_resource = GrantRequest::new("node", "node-1", "file.download")
            .expect("valid")
            .with_instance(GrantInstance::new("vm", "leaf-abc").expect("valid"))
            .with_resource("/srv/other.txt")
            .expect("valid")
            .with_size(512);
        assert!(matches!(
            verifier.authorize(&token, &wrong_resource, now),
            Err(GrantError::WrongResource)
        ));

        let too_large = GrantRequest::new("node", "node-1", "file.download")
            .expect("valid")
            .with_instance(GrantInstance::new("vm", "leaf-abc").expect("valid"))
            .with_resource("/srv/file.txt")
            .expect("valid")
            .with_size(2_048);
        assert!(matches!(
            verifier.authorize(&token, &too_large, now),
            Err(GrantError::SizeExceeded)
        ));
    }

    #[test]
    fn tampered_payload_or_signature_or_foreign_key_is_refused() {
        let key = signing_key();
        let token = claims().sign(&key).expect("signs");
        let verifier = public_key(&key).verifier().expect("valid key");
        let now = at(1_100);

        let mut parts = token.split('.').collect::<Vec<_>>();
        let tampered_payload = format!(
            "{}.{}.{}",
            parts[0],
            URL_SAFE_NO_PAD.encode(b"{\"tampered\":true}"),
            parts[2]
        );
        assert!(matches!(
            verifier.authorize(&tampered_payload, &request(), now),
            Err(GrantError::InvalidSignature)
        ));

        let tampered_signature = format!(
            "{}.{}.{}",
            parts[0],
            parts[1],
            URL_SAFE_NO_PAD.encode([0u8; 64])
        );
        assert!(matches!(
            verifier.authorize(&tampered_signature, &request(), now),
            Err(GrantError::InvalidSignature)
        ));

        let foreign = SigningKey::from_bytes(&[9u8; 32]);
        let foreign_token = claims().sign(&foreign).expect("signs");
        assert!(matches!(
            verifier.authorize(&foreign_token, &request(), now),
            Err(GrantError::InvalidSignature)
        ));

        parts.reverse();
        let malformed = parts.join(".");
        assert!(matches!(
            verifier.authorize(&malformed, &request(), now),
            Err(GrantError::Malformed)
        ));
    }

    #[test]
    fn single_use_grant_is_consumed_once_and_repeat_is_refused() {
        let key = signing_key();
        let token = claims().sign(&key).expect("signs");
        let verifier = public_key(&key).verifier().expect("valid key");
        let guard = GrantReplayGuard::new();
        let now = at(1_100);

        guard
            .authorize(&verifier, &token, &request(), now)
            .expect("first use accepted");
        assert!(matches!(
            guard.authorize(&verifier, &token, &request(), now),
            Err(GrantError::Replayed)
        ));
        assert_eq!(guard.len(), 1);
    }

    #[test]
    fn non_single_use_grant_may_be_presented_again() {
        let key = signing_key();
        let reusable = GrantClaims::new("node", "node-1", "file.download", 1_000, 1_600)
            .expect("valid claims")
            .with_instance(GrantInstance::new("vm", "leaf-abc").expect("valid"))
            .with_resource("/srv/file.txt")
            .expect("valid")
            .with_max_size(1_024);
        let token = reusable.sign(&key).expect("signs");
        let verifier = public_key(&key).verifier().expect("valid key");
        let guard = GrantReplayGuard::new();
        let now = at(1_100);

        guard
            .authorize(&verifier, &token, &request(), now)
            .expect("first use accepted");
        guard
            .authorize(&verifier, &token, &request(), now)
            .expect("second use accepted");
        assert!(guard.is_empty());
    }

    #[test]
    fn expired_single_use_ids_are_pruned() {
        let key = signing_key();
        let token = claims().sign(&key).expect("signs");
        let verifier = public_key(&key).verifier().expect("valid key");
        let guard = GrantReplayGuard::new();
        guard
            .authorize(&verifier, &token, &request(), at(1_100))
            .expect("first use accepted");
        let later = at(2_000);
        let fresh = GrantClaims::new("node", "node-1", "file.download", 1_900, 2_500)
            .expect("valid claims")
            .single_use();
        let fresh_token = fresh.sign(&key).expect("signs");
        let fresh_request = GrantRequest::new("node", "node-1", "file.download").expect("valid");
        guard
            .authorize(&verifier, &fresh_token, &fresh_request, later)
            .expect("fresh grant accepted");
        assert_eq!(guard.len(), 1);
    }

    #[test]
    fn unique_ids_differ_and_public_key_round_trips() {
        assert_ne!(GrantId::generate(), GrantId::generate());
        let key = signing_key();
        let public = public_key(&key);
        let text = public.to_string();
        let parsed: GrantPublicKey = text.parse().expect("parses");
        assert_eq!(parsed, public);
        assert!(GrantPublicKey::from_bytes([0u8; 32]).verifier().is_err());
    }

    #[test]
    fn invalid_claims_are_rejected() {
        assert!(matches!(
            GrantClaims::new(" ", "node-1", "file.download", 1, 2),
            Err(GrantError::BlankField { .. })
        ));
        assert!(matches!(
            GrantClaims::new("node", "node-1", "file.download", 2, 2),
            Err(GrantError::InvalidLifetime)
        ));
        assert!(matches!(
            GrantClaims::new("node", "node-1", "file.download", 2, 1),
            Err(GrantError::InvalidLifetime)
        ));
    }
}
