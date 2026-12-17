//! A subuser: an account granted access to one server with a set of server
//! permissions.

use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::server_permission::ServerPermissionSet;

/// Identifier of a subuser assignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SubuserId(Uuid);

impl SubuserId {
    /// Generate a fresh, time-ordered identifier.
    #[must_use]
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }

    /// Wrap an existing UUID, which is how a database row becomes an id.
    #[must_use]
    pub fn from_uuid(uuid: Uuid) -> Self {
        Self(uuid)
    }

    /// Borrow the underlying UUID.
    #[must_use]
    pub fn as_uuid(&self) -> Uuid {
        self.0
    }
}

impl Default for SubuserId {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for SubuserId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl FromStr for SubuserId {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Uuid::parse_str(text)
            .map(Self)
            .map_err(|_| DomainError::validation("subuser_id", "not a UUID"))
    }
}

impl Serialize for SubuserId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for SubuserId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::from_str(&text).map_err(serde::de::Error::custom)
    }
}

/// An account granted access to one server with an explicit permission set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subuser {
    id: SubuserId,
    server_id: ServerId,
    user_id: UserId,
    permissions: ServerPermissionSet,
}

impl Subuser {
    /// Grant `user_id` access to `server_id` with `permissions`.
    ///
    /// The set always includes websocket connect.
    #[must_use]
    pub fn new(
        id: SubuserId,
        server_id: ServerId,
        user_id: UserId,
        permissions: ServerPermissionSet,
    ) -> Self {
        Self {
            id,
            server_id,
            user_id,
            permissions,
        }
    }

    /// The assignment identifier.
    #[must_use]
    pub fn id(&self) -> SubuserId {
        self.id
    }

    /// The server the subuser may access.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.server_id
    }

    /// The account granted access.
    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }

    /// The permissions the subuser holds.
    #[must_use]
    pub fn permissions(&self) -> &ServerPermissionSet {
        &self.permissions
    }

    /// Replace the permission set.
    pub fn set_permissions(&mut self, permissions: ServerPermissionSet) {
        self.permissions = permissions;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server_permission::ServerPermission;

    #[test]
    fn a_new_subuser_always_includes_websocket_connect() {
        let subuser = Subuser::new(
            SubuserId::new(),
            ServerId::new(),
            UserId::new(),
            ServerPermissionSet::from_names(["file.read"]),
        );

        assert!(
            subuser
                .permissions()
                .contains(ServerPermission::WebsocketConnect)
        );
        assert!(subuser.permissions().contains(ServerPermission::FileRead));
    }

    #[test]
    fn replacing_permissions_updates_the_grant() {
        let mut subuser = Subuser::new(
            SubuserId::new(),
            ServerId::new(),
            UserId::new(),
            ServerPermissionSet::websocket_only(),
        );

        subuser.set_permissions(ServerPermissionSet::from_names(["control.restart"]));

        assert!(
            subuser
                .permissions()
                .contains(ServerPermission::ControlRestart)
        );
    }

    #[test]
    fn subuser_id_round_trips_through_text() {
        let id = SubuserId::new();

        assert_eq!(id.to_string().parse::<SubuserId>().expect("valid"), id);
        assert!("not-a-uuid".parse::<SubuserId>().is_err());
    }
}
