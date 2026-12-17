//! Who owns a server: a user account or an organization.

use leaf_kernel::id::{OrganizationId, UserId};
use serde::{Deserialize, Serialize};

/// The owner of a server: a user or an organization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "id", rename_all = "kebab-case")]
pub enum ServerOwner {
    /// A server owned by a user account.
    User(UserId),
    /// A server owned by an organization.
    Organization(OrganizationId),
}

impl ServerOwner {
    /// The owner kind as storage and the API render it.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::User(_) => "user",
            Self::Organization(_) => "organization",
        }
    }

    /// The owner identifier as text.
    #[must_use]
    pub fn id_text(self) -> String {
        match self {
            Self::User(id) => id.to_string(),
            Self::Organization(id) => id.to_string(),
        }
    }
}
