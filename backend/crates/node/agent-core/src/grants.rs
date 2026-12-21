//! Node-side verification of panel-signed asymmetric grants.
//!
//! The node holds only the panel's public grant key. [`NodeGrantAuthority`]
//! verifies a token's signature, checks that its audience, node, instance,
//! action, path or object, size, and expiry match the operation, and consumes
//! single-use ids so a captured grant cannot be replayed.

use jiff::Timestamp;
use leaf_kernel::error::DomainError;
use leaf_kernel::grants::{
    GrantClaims, GrantInstance, GrantPublicKey, GrantReplayGuard, GrantRequest, GrantVerifier,
};

/// The audience node-bound grants name.
pub const NODE_GRANT_AUDIENCE: &str = "leaf-node";
/// The grant action a file download tunnel stream requires.
pub const FILE_DOWNLOAD_ACTION: &str = "file.download";

/// The grant action a file upload tunnel stream requires.
pub const FILE_UPLOAD_ACTION: &str = "file.upload";

/// The grant action a transfer export tunnel stream requires.
pub const TRANSFER_EXPORT_ACTION: &str = "transfer.export";

/// The grant action a transfer import tunnel stream requires.
pub const TRANSFER_IMPORT_ACTION: &str = "transfer.import";

/// The grant action an object-store transfer upload requires.
pub const TRANSFER_OBJECT_PUT_ACTION: &str = "transfer.object.put";

/// The grant action an object-store transfer download requires.
pub const TRANSFER_OBJECT_GET_ACTION: &str = "transfer.object.get";

/// The grant action a backup download tunnel stream requires.
pub const BACKUP_DOWNLOAD_ACTION: &str = "backup.download";

/// The grant action a backup upload tunnel stream requires.
pub const BACKUP_UPLOAD_ACTION: &str = "backup.upload";

/// Maximum accepted clock skew for a grant's `issued_at`, in seconds.
const NOT_YET_VALID_SKEW_SECONDS: i64 = 60;

/// Authorizes node operations from panel-signed grants with public material
/// only.
pub struct NodeGrantAuthority {
    verifier: GrantVerifier,
    replay: GrantReplayGuard,
    node_id: String,
    audience: String,
}

impl std::fmt::Debug for NodeGrantAuthority {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NodeGrantAuthority")
            .field("node_id", &self.node_id)
            .field("audience", &self.audience)
            .finish_non_exhaustive()
    }
}

impl NodeGrantAuthority {
    /// Build an authority from the panel's public grant key for one node and
    /// audience.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the node id or audience is
    /// blank, and [`DomainError::Unavailable`] when the public key is invalid.
    pub fn new(
        public_key: GrantPublicKey,
        node_id: impl Into<String>,
        audience: impl Into<String>,
    ) -> Result<Self, DomainError> {
        let node_id = node_id.into();
        let audience = audience.into();
        if node_id.trim().is_empty() {
            return Err(DomainError::validation("node_id", "blank"));
        }
        if audience.trim().is_empty() {
            return Err(DomainError::validation("audience", "blank"));
        }
        let verifier = public_key.verifier()?;
        Ok(Self {
            verifier,
            replay: GrantReplayGuard::new(),
            node_id,
            audience,
        })
    }

    /// Build an authority for a node using the standard node audience.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the node id is blank, and
    /// [`DomainError::Unavailable`] when the public key is invalid.
    pub fn for_node(
        public_key: GrantPublicKey,
        node_id: impl Into<String>,
    ) -> Result<Self, DomainError> {
        Self::new(public_key, node_id, NODE_GRANT_AUDIENCE)
    }

    /// The node this authority answers for.
    #[must_use]
    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    /// Authorize a token against an explicit request.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the signature, expiry, bindings,
    /// or single-use id check fails.
    pub fn authorize(
        &self,
        token: &str,
        request: &GrantRequest,
        now: Timestamp,
    ) -> Result<GrantClaims, DomainError> {
        let claims = self.replay.authorize(&self.verifier, token, request, now)?;
        Ok(claims)
    }

    /// Authorize a token for one operation on this node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the action or resource is
    /// blank, and [`DomainError::Forbidden`] when the token does not authorize
    /// the operation.
    pub fn authorize_operation(
        &self,
        token: &str,
        action: &str,
        instance: Option<GrantInstance>,
        resource: Option<&str>,
        size: Option<u64>,
        now: Timestamp,
    ) -> Result<GrantClaims, DomainError> {
        let mut request = GrantRequest::new(&self.audience, &self.node_id, action)?;
        if let Some(instance) = instance {
            request = request.with_instance(instance);
        }
        if let Some(resource) = resource {
            request = request.with_resource(resource)?;
        }
        if let Some(size) = size {
            request = request.with_size(size);
        }
        self.authorize(token, &request, now)
    }

    /// Authorize a transfer grant bound to one instance and action, accepting
    /// any transfer id resource.
    ///
    /// Used by the panel-mediated export and import RPCs, which carry no
    /// transfer id, and by object-store grants whose resource is the object
    /// key. The grant still must name this node, this instance, this action,
    /// a resource, and an unexpired deadline, and a single-use id is consumed.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the signature, expiry, scope,
    /// resource presence, or replay check fails.
    pub fn authorize_transfer_action(
        &self,
        token: &str,
        action: &str,
        instance: &GrantInstance,
        now: Timestamp,
    ) -> Result<GrantClaims, DomainError> {
        let claims = self
            .verifier
            .verify(token)
            .map_err(|_| DomainError::Forbidden)?;
        let now_second = now.as_second();
        let valid = claims.expires_at() > now_second
            && claims.issued_at() <= now_second + NOT_YET_VALID_SKEW_SECONDS
            && claims.audience() == self.audience
            && claims.node_id() == self.node_id
            && claims.action() == action
            && claims.instance() == Some(instance)
            && claims.resource().is_some();
        if !valid {
            return Err(DomainError::Forbidden);
        }
        self.replay
            .consume(&claims, now)
            .map_err(|_| DomainError::Forbidden)?;
        Ok(claims)
    }
    /// The claims a signed token carries, after signature verification and
    /// before any binding or replay check.
    ///
    /// Used by a direct session endpoint, which reads the instance binding from
    /// the capability before verifying the bindings and consuming the
    /// single-use id.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the token is malformed or its
    /// signature does not verify.
    pub fn claims_of(&self, token: &str) -> Result<GrantClaims, DomainError> {
        self.verifier
            .verify(token)
            .map_err(|_| DomainError::Forbidden)
    }

    /// The action a signed token names, after signature verification and
    /// before the binding checks.
    ///
    /// Used to tell a capability for another stream kind from one that is not
    /// authorized at all.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the token is malformed or its
    /// signature does not verify.
    pub fn action_of(&self, token: &str) -> Result<String, DomainError> {
        Ok(self.claims_of(token)?.action().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use ed25519_dalek::SigningKey;
    use leaf_kernel::grants::GrantClaims;

    use super::*;

    fn signing_key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn public_key(key: &SigningKey) -> GrantPublicKey {
        GrantPublicKey::from_bytes(key.verifying_key().to_bytes())
    }

    fn at(second: i64) -> Timestamp {
        Timestamp::from_second(second).expect("a valid timestamp")
    }

    fn claims() -> GrantClaims {
        GrantClaims::new(NODE_GRANT_AUDIENCE, "node-1", "file.download", 1_000, 1_600)
            .expect("valid claims")
            .with_instance(GrantInstance::new("vm", "leaf-abc").expect("valid instance"))
            .with_resource("/srv/file.txt")
            .expect("valid resource")
            .with_max_size(1_024)
            .single_use()
    }

    fn authority(key: &SigningKey) -> NodeGrantAuthority {
        NodeGrantAuthority::for_node(public_key(key), "node-1").expect("valid authority")
    }

    #[test]
    fn valid_grant_is_accepted_once() {
        let key = signing_key(7);
        let token = claims().sign(&key).expect("signs");
        let authority = authority(&key);
        let instance = GrantInstance::new("vm", "leaf-abc").expect("valid instance");

        let granted = authority
            .authorize_operation(
                &token,
                "file.download",
                Some(instance.clone()),
                Some("/srv/file.txt"),
                Some(512),
                at(1_100),
            )
            .expect("accepted");
        assert_eq!(granted.action(), "file.download");

        let replay = authority
            .authorize_operation(
                &token,
                "file.download",
                Some(instance),
                Some("/srv/file.txt"),
                Some(512),
                at(1_100),
            )
            .expect_err("replayed single-use grant refused");
        assert_eq!(replay, DomainError::Forbidden);
    }

    #[test]
    fn expired_grant_is_refused() {
        let key = signing_key(7);
        let token = claims().sign(&key).expect("signs");
        let authority = authority(&key);
        let instance = GrantInstance::new("vm", "leaf-abc").expect("valid instance");
        let error = authority
            .authorize_operation(
                &token,
                "file.download",
                Some(instance),
                Some("/srv/file.txt"),
                Some(512),
                at(1_600),
            )
            .expect_err("expired");
        assert_eq!(error, DomainError::Forbidden);
    }

    #[test]
    fn wrong_action_path_object_instance_node_or_size_is_refused() {
        let key = signing_key(7);
        let token = claims().sign(&key).expect("signs");
        let authority = authority(&key);
        let instance = GrantInstance::new("vm", "leaf-abc").expect("valid instance");
        let now = at(1_100);

        let wrong_action = authority.authorize_operation(
            &token,
            "file.upload",
            Some(instance.clone()),
            Some("/srv/file.txt"),
            Some(512),
            now,
        );
        assert_eq!(
            wrong_action.expect_err("wrong action"),
            DomainError::Forbidden
        );

        let wrong_path = authority.authorize_operation(
            &token,
            "file.download",
            Some(instance.clone()),
            Some("/srv/other.txt"),
            Some(512),
            now,
        );
        assert_eq!(wrong_path.expect_err("wrong path"), DomainError::Forbidden);

        let wrong_object = authority.authorize_operation(
            &token,
            "file.download",
            Some(instance),
            Some("/srv/file.txt"),
            Some(2_048),
            now,
        );
        assert_eq!(
            wrong_object.expect_err("size exceeded"),
            DomainError::Forbidden
        );

        let wrong_instance = authority.authorize_operation(
            &token,
            "file.download",
            Some(GrantInstance::new("container", "leaf-abc").expect("valid instance")),
            Some("/srv/file.txt"),
            Some(512),
            now,
        );
        assert_eq!(
            wrong_instance.expect_err("wrong instance"),
            DomainError::Forbidden
        );

        let wrong_node = NodeGrantAuthority::for_node(public_key(&key), "node-2")
            .expect("valid authority")
            .authorize_operation(
                &token,
                "file.download",
                Some(GrantInstance::new("vm", "leaf-abc").expect("valid instance")),
                Some("/srv/file.txt"),
                Some(512),
                now,
            );
        assert_eq!(wrong_node.expect_err("wrong node"), DomainError::Forbidden);
    }

    #[test]
    fn node_verifies_with_public_material_only_and_cannot_mint() {
        let panel_key = signing_key(7);
        let attacker_key = signing_key(9);
        let forged = claims().sign(&attacker_key).expect("signs");
        let authority = authority(&panel_key);
        let instance = GrantInstance::new("vm", "leaf-abc").expect("valid instance");

        let refused = authority.authorize_operation(
            &forged,
            "file.download",
            Some(instance),
            Some("/srv/file.txt"),
            Some(512),
            at(1_100),
        );
        assert_eq!(
            refused.expect_err("foreign signature refused"),
            DomainError::Forbidden
        );

        // The authority is built from public bytes only and exposes no signing
        // operation, so a node holding it cannot produce a valid token.
        let public = public_key(&panel_key);
        assert!(NodeGrantAuthority::for_node(public, "node-1").is_ok());
    }

    #[test]
    fn reusable_grant_may_be_presented_twice() {
        let key = signing_key(7);
        let reusable =
            GrantClaims::new(NODE_GRANT_AUDIENCE, "node-1", "file.download", 1_000, 1_600)
                .expect("valid claims")
                .with_resource("/srv/file.txt")
                .expect("valid resource");
        let token = reusable.sign(&key).expect("signs");
        let authority = authority(&key);
        let now = at(1_100);
        authority
            .authorize_operation(
                &token,
                "file.download",
                None,
                Some("/srv/file.txt"),
                None,
                now,
            )
            .expect("first accepted");
        authority
            .authorize_operation(
                &token,
                "file.download",
                None,
                Some("/srv/file.txt"),
                None,
                now,
            )
            .expect("second accepted");
    }

    #[test]
    fn invalid_public_key_or_blank_node_is_refused() {
        assert!(
            NodeGrantAuthority::for_node(GrantPublicKey::from_bytes([0u8; 32]), "node-1").is_err()
        );
        let key = signing_key(7);
        assert!(NodeGrantAuthority::for_node(public_key(&key), " ").is_err());
    }

    fn transfer_claims(action: &str) -> GrantClaims {
        GrantClaims::new(NODE_GRANT_AUDIENCE, "node-1", action, 1_000, 1_600)
            .expect("valid claims")
            .with_instance(GrantInstance::new("container", "leaf-abc").expect("valid instance"))
            .with_resource("transfer-1")
            .expect("valid resource")
            .single_use()
    }

    #[test]
    fn transfer_grants_verify_with_public_material_only_and_refuse_replay() {
        let key = signing_key(7);
        let authority = authority(&key);
        let instance = GrantInstance::new("container", "leaf-abc").expect("valid instance");
        let now = at(1_100);

        for action in [TRANSFER_EXPORT_ACTION, TRANSFER_IMPORT_ACTION] {
            let token = transfer_claims(action).sign(&key).expect("signs");
            let granted = authority
                .authorize_operation(
                    &token,
                    action,
                    Some(instance.clone()),
                    Some("transfer-1"),
                    None,
                    now,
                )
                .expect("valid transfer grant accepted");
            assert_eq!(granted.action(), action);
            assert_eq!(granted.resource(), Some("transfer-1"));

            let replay = authority.authorize_operation(
                &token,
                action,
                Some(instance.clone()),
                Some("transfer-1"),
                None,
                now,
            );
            assert_eq!(
                replay.expect_err("replayed single-use grant refused"),
                DomainError::Forbidden
            );
        }
    }

    #[test]
    fn transfer_grants_refuse_a_wrong_scope_expiry_or_foreign_signature() {
        let key = signing_key(7);
        let authority = authority(&key);
        let instance = GrantInstance::new("container", "leaf-abc").expect("valid instance");
        let now = at(1_100);
        let token = transfer_claims(TRANSFER_EXPORT_ACTION)
            .sign(&key)
            .expect("signs");
        let wrong_node = NodeGrantAuthority::for_node(public_key(&key), "node-2")
            .expect("valid authority")
            .authorize_operation(
                &token,
                TRANSFER_EXPORT_ACTION,
                Some(instance.clone()),
                Some("transfer-1"),
                None,
                now,
            );
        assert_eq!(wrong_node.expect_err("wrong node"), DomainError::Forbidden);

        let wrong_instance = authority.authorize_operation(
            &token,
            TRANSFER_EXPORT_ACTION,
            Some(GrantInstance::new("vm", "leaf-abc").expect("valid instance")),
            Some("transfer-1"),
            None,
            now,
        );
        assert_eq!(
            wrong_instance.expect_err("wrong instance"),
            DomainError::Forbidden
        );

        let wrong_action = authority.authorize_operation(
            &token,
            TRANSFER_IMPORT_ACTION,
            Some(instance.clone()),
            Some("transfer-1"),
            None,
            now,
        );
        assert_eq!(
            wrong_action.expect_err("wrong action"),
            DomainError::Forbidden
        );

        let wrong_transfer = authority.authorize_operation(
            &token,
            TRANSFER_EXPORT_ACTION,
            Some(instance.clone()),
            Some("transfer-2"),
            None,
            now,
        );
        assert_eq!(
            wrong_transfer.expect_err("wrong transfer id"),
            DomainError::Forbidden
        );

        let expired = authority.authorize_operation(
            &token,
            TRANSFER_EXPORT_ACTION,
            Some(instance.clone()),
            Some("transfer-1"),
            None,
            at(1_600),
        );
        assert_eq!(expired.expect_err("expired"), DomainError::Forbidden);

        let foreign = transfer_claims(TRANSFER_EXPORT_ACTION)
            .sign(&signing_key(9))
            .expect("signs");
        let refused = authority.authorize_operation(
            &foreign,
            TRANSFER_EXPORT_ACTION,
            Some(instance),
            Some("transfer-1"),
            None,
            now,
        );
        assert_eq!(
            refused.expect_err("foreign signature refused"),
            DomainError::Forbidden
        );
    }

    #[test]
    fn transfer_action_authorization_requires_instance_and_resource_without_a_specific_id() {
        let key = signing_key(7);
        let authority = authority(&key);
        let instance = GrantInstance::new("container", "leaf-abc").expect("valid instance");
        let now = at(1_100);
        let token = transfer_claims(TRANSFER_EXPORT_ACTION)
            .sign(&key)
            .expect("signs");

        authority
            .authorize_transfer_action(&token, TRANSFER_EXPORT_ACTION, &instance, now)
            .expect("accepts the bound transfer grant");
        let replay =
            authority.authorize_transfer_action(&token, TRANSFER_EXPORT_ACTION, &instance, now);
        assert_eq!(
            replay.expect_err("replayed grant refused"),
            DomainError::Forbidden
        );

        let unbounded = GrantClaims::new(
            NODE_GRANT_AUDIENCE,
            "node-1",
            TRANSFER_EXPORT_ACTION,
            1_000,
            1_600,
        )
        .expect("valid claims")
        .with_instance(instance.clone())
        .single_use()
        .sign(&key)
        .expect("signs");
        assert_eq!(
            authority
                .authorize_transfer_action(&unbounded, TRANSFER_EXPORT_ACTION, &instance, now)
                .expect_err("a transfer grant must name its transfer id"),
            DomainError::Forbidden
        );
    }
}
