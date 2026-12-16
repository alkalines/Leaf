//! Remote storage servers and the credentials they carry.

use std::collections::BTreeSet;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use serde::{Deserialize, Serialize};

use crate::ids::StorageServerId;

/// The transport a remote storage server speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StorageServerKind {
    /// SSH-accessible host.
    Ssh,
    /// Network-attached storage.
    Network,
}

impl StorageServerKind {
    /// Every kind, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 2] {
        [Self::Ssh, Self::Network]
    }

    /// The wire form of the kind.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Ssh => "ssh",
            Self::Network => "network",
        }
    }
}

/// Encrypted credentials for a storage server.
///
/// The ciphertext is stored as the adapter produced it; reads never return it,
/// so the type only exposes whether credentials are set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredCredentials {
    ciphertext: String,
}

impl StoredCredentials {
    /// Build a credentials record from a non-empty ciphertext.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the ciphertext is blank.
    pub fn new(ciphertext: String) -> Result<Self, DomainError> {
        if ciphertext.trim().is_empty() {
            return Err(DomainError::validation("credentials", "blank"));
        }

        Ok(Self { ciphertext })
    }

    /// The ciphertext, for the adapter that decrypts it.
    ///
    /// Never serialized into a read response: the HTTP layer omits the field.
    #[must_use]
    pub fn ciphertext(&self) -> &str {
        &self.ciphertext
    }
}

/// A remote storage server available to a set of nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageServer {
    id: StorageServerId,
    name: String,
    kind: StorageServerKind,
    address: String,
    credentials: Option<StoredCredentials>,
    nodes: BTreeSet<NodeId>,
}

impl StorageServer {
    /// Register a storage server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name or address is blank.
    pub fn new(
        id: StorageServerId,
        name: String,
        kind: StorageServerKind,
        address: String,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        if address.trim().is_empty() {
            return Err(DomainError::validation("address", "blank"));
        }

        Ok(Self {
            id,
            name,
            kind,
            address,
            credentials: None,
            nodes: BTreeSet::new(),
        })
    }

    /// The storage server identifier.
    #[must_use]
    pub fn id(&self) -> StorageServerId {
        self.id
    }

    /// The display name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The transport kind.
    #[must_use]
    pub fn kind(&self) -> StorageServerKind {
        self.kind
    }

    /// The address.
    #[must_use]
    pub fn address(&self) -> &str {
        &self.address
    }

    /// Whether credentials are stored, without exposing them.
    #[must_use]
    pub fn has_credentials(&self) -> bool {
        self.credentials.is_some()
    }

    /// The ciphertext, for an adapter that needs to decrypt it.
    #[must_use]
    pub fn credentials_ciphertext(&self) -> Option<&str> {
        self.credentials.as_ref().map(StoredCredentials::ciphertext)
    }

    /// The nodes allowed to use the server.
    #[must_use]
    pub fn nodes(&self) -> &BTreeSet<NodeId> {
        &self.nodes
    }

    /// Store encrypted credentials.
    pub fn set_credentials(&mut self, credentials: Option<StoredCredentials>) {
        self.credentials = credentials;
    }

    /// Allow a node to use the server.
    pub fn add_node(&mut self, node: NodeId) {
        self.nodes.insert(node);
    }

    /// Disallow a node from using the server.
    pub fn remove_node(&mut self, node: NodeId) -> bool {
        self.nodes.remove(&node)
    }

    /// Whether a node may use the server.
    #[must_use]
    pub fn is_allowed_for(&self, node: NodeId) -> bool {
        self.nodes.contains(&node)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> StorageServer {
        StorageServer::new(
            StorageServerId::new(),
            "nas-1".to_owned(),
            StorageServerKind::Ssh,
            "10.0.0.5".to_owned(),
        )
        .expect("valid storage server")
    }

    #[test]
    fn credentials_are_stored_encrypted() {
        let mut server = server();
        assert!(!server.has_credentials());

        server.set_credentials(Some(
            StoredCredentials::new("enc:v1:abc".to_owned()).expect("valid ciphertext"),
        ));

        assert!(server.has_credentials());
        assert_eq!(server.credentials_ciphertext(), Some("enc:v1:abc"));
        assert!(StoredCredentials::new(" ".to_owned()).is_err());
    }

    #[test]
    fn node_associations_gate_access() {
        let mut server = server();
        let node = NodeId::new();

        assert!(!server.is_allowed_for(node));
        server.add_node(node);
        assert!(server.is_allowed_for(node));
        assert!(server.remove_node(node));
        assert!(!server.is_allowed_for(node));
    }

    #[test]
    fn blank_name_or_address_is_rejected() {
        assert!(
            StorageServer::new(
                StorageServerId::new(),
                " ".to_owned(),
                StorageServerKind::Ssh,
                "10.0.0.5".to_owned(),
            )
            .is_err()
        );
        assert!(
            StorageServer::new(
                StorageServerId::new(),
                "nas".to_owned(),
                StorageServerKind::Network,
                " ".to_owned(),
            )
            .is_err()
        );
    }
}
