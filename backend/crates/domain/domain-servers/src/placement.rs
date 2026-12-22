//! Where a server lives on its node: its root disk pool or its data location.

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// The node-side placement recorded with a server.
///
/// A VM or container records the Incus pool of its root disk; a game server
/// records the storage location of its data directory. Either field may be
/// absent when the node has no configured locations to choose from.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ServerPlacement {
    /// The Incus pool of a VM or container root disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pool: Option<String>,
    /// The storage location of a game server's data directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    location: Option<String>,
}

impl ServerPlacement {
    /// Build a placement, rejecting blank names.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a chosen pool or location name
    /// is blank.
    pub fn new(pool: Option<String>, location: Option<String>) -> Result<Self, DomainError> {
        let pool = trim_name("pool", pool)?;
        let location = trim_name("location", location)?;
        Ok(Self { pool, location })
    }

    /// The Incus pool of a VM or container root disk.
    #[must_use]
    pub fn pool(&self) -> Option<&str> {
        self.pool.as_deref()
    }

    /// The storage location of a game server's data directory.
    #[must_use]
    pub fn location(&self) -> Option<&str> {
        self.location.as_deref()
    }
}

fn trim_name(field: &'static str, value: Option<String>) -> Result<Option<String>, DomainError> {
    match value {
        Some(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Err(DomainError::validation(field, "blank"));
            }
            Ok(Some(trimmed.to_owned()))
        }
        None => Ok(None),
    }
}
