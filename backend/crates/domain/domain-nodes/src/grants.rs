//! Panel-issued asymmetric grants for node operations.
//!
//! The panel mints short-lived, scoped grants for node operations (file
//! transfers, instance transfers, tunnel capabilities) and signs them with its
//! Ed25519 grant key. A node verifies them with public material only, so no
//! shared signing secret ever lives on the node.

use std::sync::Arc;

use async_trait::async_trait;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::grants::{GrantClaims, GrantInstance};
use leaf_kernel::id::NodeId;

pub use leaf_kernel::grants::{
    DEFAULT_GRANT_TTL_SECONDS, GrantError, GrantId, GrantPublicKey, GrantRequest, GrantVerifier,
};

/// The file operation a panel-signed file grant authorizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileGrantAction {
    /// Read a file from an instance through a tunnel stream.
    Download,
    /// Write a file into an instance through a tunnel stream.
    Upload,
}

impl FileGrantAction {
    /// The action name the grant claims and the node verify.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Download => "file.download",
            Self::Upload => "file.upload",
        }
    }
}

impl std::fmt::Display for FileGrantAction {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The instance transfer operation a panel-signed transfer grant authorizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransferGrantAction {
    /// Export the instance archive from the source node through the panel relay.
    Export,
    /// Import the exported archive onto the destination node.
    Import,
}

impl TransferGrantAction {
    /// The action name the grant claims and the node verifies.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Export => "transfer.export",
            Self::Import => "transfer.import",
        }
    }
}

impl std::fmt::Display for TransferGrantAction {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The object-store operation a panel-signed object grant authorizes for one
/// transfer part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObjectStoreGrantAction {
    /// Upload the archive object from the source node.
    Put,
    /// Download the archive object onto the destination node.
    Get,
}

impl ObjectStoreGrantAction {
    /// The action name the grant claims and the node verifies.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Put => "transfer.object.put",
            Self::Get => "transfer.object.get",
        }
    }
}

impl std::fmt::Display for ObjectStoreGrantAction {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The audience every node-bound grant names.
pub const NODE_GRANT_AUDIENCE: &str = "leaf-node";

/// Signs grant claims with the panel's asymmetric grant key.
#[async_trait]
pub trait NodeGrantSigner: Send + Sync {
    /// Sign the claims into a token the node verifies with public material.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] when the panel's grant key is
    /// missing or unusable.
    async fn sign_grant(&self, claims: &GrantClaims) -> Result<String, DomainError>;
}

/// A minted grant token and the claims it carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MintedGrant {
    /// The signed token handed to the node.
    pub token: String,
    /// The claims bound into the token.
    pub claims: GrantClaims,
}

/// Mints scoped grants for a node with a configured signer, clock, and TTL.
pub struct NodeGrantIssuer {
    signer: Arc<dyn NodeGrantSigner>,
    clock: Arc<dyn Clock>,
    ttl_seconds: i64,
}

impl NodeGrantIssuer {
    /// Build an issuer with a positive default grant lifetime.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the lifetime is not positive.
    pub fn new(
        signer: Arc<dyn NodeGrantSigner>,
        clock: Arc<dyn Clock>,
        ttl_seconds: i64,
    ) -> Result<Self, DomainError> {
        if ttl_seconds <= 0 {
            return Err(DomainError::validation("ttl_seconds", "must be positive"));
        }
        Ok(Self {
            signer,
            clock,
            ttl_seconds,
        })
    }

    /// The configured default lifetime in seconds.
    #[must_use]
    pub fn ttl_seconds(&self) -> i64 {
        self.ttl_seconds
    }

    /// Mint a grant bound to `node`, one action, an optional instance, an
    /// optional path or object, and an optional size cap.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the action, instance, resource,
    /// or size is invalid, and [`DomainError::Unavailable`] when the signer
    /// cannot sign.
    pub async fn issue(
        &self,
        node: &NodeId,
        action: &str,
        instance: Option<GrantInstance>,
        resource: Option<&str>,
        max_size: Option<u64>,
        single_use: bool,
    ) -> Result<MintedGrant, DomainError> {
        let now = self.clock.now().as_second();
        let expires_at = now
            .checked_add(self.ttl_seconds)
            .ok_or_else(|| DomainError::validation("ttl_seconds", "overflows the expiry"))?;
        let mut claims = GrantClaims::new(
            NODE_GRANT_AUDIENCE,
            node.to_string(),
            action,
            now,
            expires_at,
        )?;
        if let Some(instance) = instance {
            claims = claims.with_instance(instance);
        }
        if let Some(resource) = resource {
            claims = claims.with_resource(resource)?;
        }
        if let Some(max_size) = max_size {
            claims = claims.with_max_size(max_size);
        }
        if single_use {
            claims = claims.single_use();
        }
        let token = self.signer.sign_grant(&claims).await?;
        Ok(MintedGrant { token, claims })
    }

    /// Mint a single-use file grant bound to one node, instance, path, and
    /// positive byte cap.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the path is blank, the cap is
    /// zero, or the signer cannot sign.
    pub async fn issue_file(
        &self,
        node: &NodeId,
        action: FileGrantAction,
        instance: GrantInstance,
        path: &str,
        max_size: u64,
    ) -> Result<MintedGrant, DomainError> {
        if max_size == 0 {
            return Err(DomainError::validation("max_size", "must be positive"));
        }
        self.issue(
            node,
            action.as_str(),
            Some(instance),
            Some(path),
            Some(max_size),
            true,
        )
        .await
    }
    /// Mint a single-use transfer grant bound to one node, instance, action,
    /// and transfer id.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the transfer id is blank and
    /// propagates the signing failure.
    pub async fn issue_transfer(
        &self,
        node: &NodeId,
        action: TransferGrantAction,
        instance: GrantInstance,
        transfer_id: &str,
    ) -> Result<MintedGrant, DomainError> {
        if transfer_id.trim().is_empty() {
            return Err(DomainError::validation("transfer_id", "must not be blank"));
        }
        self.issue(
            node,
            action.as_str(),
            Some(instance),
            Some(transfer_id),
            None,
            true,
        )
        .await
    }

    /// Mint a single-use object-store grant bound to one node, instance,
    /// object key, action, and positive byte cap.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the object key is blank or the
    /// cap is zero, and propagates the signing failure.
    pub async fn issue_object_store(
        &self,
        node: &NodeId,
        action: ObjectStoreGrantAction,
        instance: GrantInstance,
        object_key: &str,
        max_size: u64,
    ) -> Result<MintedGrant, DomainError> {
        if object_key.trim().is_empty() {
            return Err(DomainError::validation("object_key", "must not be blank"));
        }
        if max_size == 0 {
            return Err(DomainError::validation("max_size", "must be positive"));
        }
        self.issue(
            node,
            action.as_str(),
            Some(instance),
            Some(object_key),
            Some(max_size),
            true,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use leaf_kernel::fakes::FixedClock;

    use super::*;

    #[derive(Default)]
    struct RecordingSigner {
        signed: Mutex<Vec<GrantClaims>>,
    }

    #[async_trait]
    impl NodeGrantSigner for RecordingSigner {
        async fn sign_grant(&self, claims: &GrantClaims) -> Result<String, DomainError> {
            self.signed
                .lock()
                .expect("the test signer lock is not poisoned")
                .push(claims.clone());
            Ok(format!("signed:{}", claims.id()))
        }
    }

    fn clock() -> Arc<dyn Clock> {
        let at: jiff::Timestamp = "2026-12-21T10:00:00Z".parse().expect("a valid timestamp");
        Arc::new(FixedClock::new(at))
    }

    #[tokio::test]
    async fn issued_grant_binds_node_action_instance_resource_size_and_expiry() {
        let signer = Arc::new(RecordingSigner::default());
        let issuer = NodeGrantIssuer::new(signer.clone(), clock(), 300).expect("valid ttl");
        let node = NodeId::new();

        let minted = issuer
            .issue(
                &node,
                "file.download",
                Some(GrantInstance::new("vm", "leaf-abc").expect("valid instance")),
                Some("/srv/file.txt"),
                Some(1_024),
                true,
            )
            .await
            .expect("issues");

        let claims = &minted.claims;
        assert_eq!(claims.audience(), NODE_GRANT_AUDIENCE);
        assert_eq!(claims.node_id(), node.to_string());
        assert_eq!(claims.action(), "file.download");
        assert_eq!(claims.instance().expect("instance").kind(), "vm");
        assert_eq!(claims.instance().expect("instance").id(), "leaf-abc");
        assert_eq!(claims.resource(), Some("/srv/file.txt"));
        assert_eq!(claims.max_size(), Some(1_024));
        assert!(claims.is_single_use());
        assert_eq!(
            claims.expires_at() - claims.issued_at(),
            300,
            "the expiry is the clock plus the configured ttl"
        );
        assert_eq!(minted.token, format!("signed:{}", claims.id()));
        assert_eq!(signer.signed.lock().expect("lock").len(), 1);
    }

    #[tokio::test]
    async fn each_grant_gets_a_unique_id() {
        let signer = Arc::new(RecordingSigner::default());
        let issuer = NodeGrantIssuer::new(signer, clock(), 300).expect("valid ttl");
        let node = NodeId::new();

        let first = issuer
            .issue(&node, "file.download", None, None, None, false)
            .await
            .expect("issues");
        let second = issuer
            .issue(&node, "file.download", None, None, None, false)
            .await
            .expect("issues");
        assert_ne!(first.claims.id(), second.claims.id());
        assert!(!first.claims.is_single_use());
        assert!(!second.claims.is_single_use());
    }

    #[tokio::test]
    async fn invalid_action_resource_or_ttl_is_refused() {
        let signer = Arc::new(RecordingSigner::default());
        assert!(NodeGrantIssuer::new(signer.clone(), clock(), 0).is_err());
        let issuer = NodeGrantIssuer::new(signer, clock(), 300).expect("valid ttl");
        let node = NodeId::new();

        assert!(
            issuer
                .issue(&node, "  ", None, None, None, false)
                .await
                .is_err()
        );
        assert!(
            issuer
                .issue(&node, "file.download", None, Some(" "), None, false)
                .await
                .is_err()
        );
    }
    #[tokio::test]
    async fn file_grant_actions_bind_path_size_and_are_single_use() {
        let signer = Arc::new(RecordingSigner::default());
        let issuer = NodeGrantIssuer::new(signer, clock(), 300).expect("valid ttl");
        let node = NodeId::new();
        let instance = GrantInstance::new("vm", "leaf-abc").expect("valid instance");

        for (action, expected) in [
            (FileGrantAction::Download, "file.download"),
            (FileGrantAction::Upload, "file.upload"),
        ] {
            let minted = issuer
                .issue_file(&node, action, instance.clone(), "/srv/file.txt", 1_024)
                .await
                .expect("issues a file grant");
            assert_eq!(minted.claims.action(), expected);
            assert_eq!(minted.claims.resource(), Some("/srv/file.txt"));
            assert_eq!(minted.claims.max_size(), Some(1_024));
            assert_eq!(minted.claims.instance(), Some(&instance));
            assert!(minted.claims.is_single_use());
        }

        assert!(
            issuer
                .issue_file(&node, FileGrantAction::Upload, instance, "/srv/file.txt", 0)
                .await
                .is_err(),
            "a file grant needs a positive size cap"
        );
    }

    #[tokio::test]
    async fn transfer_grants_bind_node_instance_action_transfer_id_expiry_and_single_use() {
        let signer = Arc::new(RecordingSigner::default());
        let issuer = NodeGrantIssuer::new(signer, clock(), 300).expect("valid ttl");
        let node = NodeId::new();
        let instance = GrantInstance::new("vm", "leaf-abc").expect("valid instance");

        for (action, expected) in [
            (TransferGrantAction::Export, "transfer.export"),
            (TransferGrantAction::Import, "transfer.import"),
        ] {
            let minted = issuer
                .issue_transfer(&node, action, instance.clone(), "transfer-1")
                .await
                .expect("issues a transfer grant");
            let claims = &minted.claims;
            assert_eq!(claims.audience(), NODE_GRANT_AUDIENCE);
            assert_eq!(claims.node_id(), node.to_string());
            assert_eq!(claims.action(), expected);
            assert_eq!(claims.instance(), Some(&instance));
            assert_eq!(claims.resource(), Some("transfer-1"));
            assert!(claims.is_single_use());
            assert_eq!(
                claims.expires_at() - claims.issued_at(),
                300,
                "the expiry is the clock plus the configured ttl"
            );
        }

        let first = issuer
            .issue_transfer(
                &node,
                TransferGrantAction::Export,
                instance.clone(),
                "transfer-1",
            )
            .await
            .expect("issues");
        let second = issuer
            .issue_transfer(
                &node,
                TransferGrantAction::Export,
                instance.clone(),
                "transfer-1",
            )
            .await
            .expect("issues");
        assert_ne!(
            first.claims.id(),
            second.claims.id(),
            "each transfer grant carries a unique id"
        );

        assert!(
            issuer
                .issue_transfer(&node, TransferGrantAction::Export, instance, " ")
                .await
                .is_err(),
            "a transfer grant needs a transfer id"
        );
    }

    #[tokio::test]
    async fn object_store_grants_bind_node_instance_object_action_size_and_expiry() {
        let signer = Arc::new(RecordingSigner::default());
        let issuer = NodeGrantIssuer::new(signer, clock(), 300).expect("valid ttl");
        let node = NodeId::new();
        let instance = GrantInstance::new("container", "leaf-abc").expect("valid instance");

        for (action, expected) in [
            (ObjectStoreGrantAction::Put, "transfer.object.put"),
            (ObjectStoreGrantAction::Get, "transfer.object.get"),
        ] {
            let minted = issuer
                .issue_object_store(
                    &node,
                    action,
                    instance.clone(),
                    "transfers/t1/archive",
                    4_096,
                )
                .await
                .expect("issues an object-store grant");
            let claims = &minted.claims;
            assert_eq!(claims.audience(), NODE_GRANT_AUDIENCE);
            assert_eq!(claims.node_id(), node.to_string());
            assert_eq!(claims.action(), expected);
            assert_eq!(claims.instance(), Some(&instance));
            assert_eq!(claims.resource(), Some("transfers/t1/archive"));
            assert_eq!(claims.max_size(), Some(4_096));
            assert!(claims.is_single_use());
            assert_eq!(claims.expires_at() - claims.issued_at(), 300);
        }

        assert!(
            issuer
                .issue_object_store(
                    &node,
                    ObjectStoreGrantAction::Put,
                    instance.clone(),
                    " ",
                    10
                )
                .await
                .is_err(),
            "an object-store grant needs an object key"
        );
        assert!(
            issuer
                .issue_object_store(&node, ObjectStoreGrantAction::Put, instance, "object", 0)
                .await
                .is_err(),
            "an object-store grant needs a positive size cap"
        );
    }
}
