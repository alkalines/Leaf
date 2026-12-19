//! Typed identifiers shared by every layer.
//!
//! Each id is a newtype over [`Uuid`] v7, so passing a `UserId` where a
//! `ServerId` belongs is a compile error. Values are generated with `new` and
//! parsed at the boundaries (HTTP path, database rows) with [`FromStr`].

use std::fmt;
use std::str::FromStr;

use uuid::Uuid;

use crate::error::DomainError;

/// Declares a newtype identifier over a UUID v7.
macro_rules! identifier {
    ($($(#[$meta:meta])* $name:ident),* $(,)?) => {
        $(
            $(#[$meta])*
            #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
            pub struct $name(Uuid);

            impl $name {
                /// Generate a fresh, time-ordered identifier.
                #[must_use]
                pub fn new() -> Self {
                    Self(Uuid::now_v7())
                }

                /// Wrap an existing UUID, which is how a database row becomes an
                /// id without a string round trip.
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

            impl Default for $name {
                fn default() -> Self {
                    Self::new()
                }
            }

            impl fmt::Display for $name {
                fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                    self.0.fmt(formatter)
                }
            }

            impl FromStr for $name {
                type Err = DomainError;

                fn from_str(text: &str) -> Result<Self, Self::Err> {
                    Uuid::parse_str(text).map(Self).map_err(|_| {
                        DomainError::validation(stringify!($name), "not a UUID")
                    })
                }
            }

            impl serde::Serialize for $name {
                fn serialize<S: serde::Serializer>(
                    &self,
                    serializer: S,
                ) -> Result<S::Ok, S::Error> {
                    serializer.collect_str(&self.0)
                }
            }

            impl<'de> serde::Deserialize<'de> for $name {
                fn deserialize<D: serde::Deserializer<'de>>(
                    deserializer: D,
                ) -> Result<Self, D::Error> {
                    let text = String::deserialize(deserializer)?;
                    Self::from_str(&text).map_err(serde::de::Error::custom)
                }
            }
        )*
    };
}

identifier! {
    /// Identifier of a panel user.
    UserId,
    /// Identifier of a compute node.
    NodeId,
    /// Identifier of a server instance.
    ServerId,
    /// Identifier of a server-to-node port allocation.
    AllocationId,
    /// Identifier of a tracked device session.
    SessionId,
    /// Identifier of an organization.
    OrganizationId,
    /// Identifier of an organization invitation.
    InvitationId,
    /// Identifier of an access-control role.
    RoleId,
    /// Identifier of an API key.
    ApiKeyId,
    /// Identifier of a single-use auth token.
    TokenId,
    /// Identifier of an external identity provider configuration.
    IdentityProviderId,
    /// Identifier of a registered passkey.
    PasskeyId,
    /// Identifier of a server node transfer.
    TransferId,
    /// Identifier of a batch transfer.
    TransferBatchId,
    /// Identifier of an egg template.
    EggId,
    /// Identifier of an egg variable.
    EggVariableId,
    /// Identifier of a server schedule.
    ScheduleId,
    /// Identifier of one task in a server schedule.
    ScheduleTaskId,
    /// Identifier of an audit ledger entry.
    AuditEntryId,
    /// Identifier of the idempotency key of an audit entry.
    AuditEventId,
    /// Identifier grouping related audit entries.
    CorrelationId,
    /// Identifier linking an audit intent to its outcome.
    IntentId,
    /// Identifier of an operational activity entry.
    ActivityEntryId,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_ids_are_distinct() {
        assert_ne!(UserId::new(), UserId::new());
    }

    #[test]
    fn id_round_trips_through_text() {
        let id = ServerId::new();
        let parsed = ServerId::from_str(&id.to_string()).expect("a generated id parses back");

        assert_eq!(id, parsed);
    }

    #[test]
    fn malformed_id_is_rejected() {
        let error = NodeId::from_str("not-a-uuid").expect_err("garbage is not an id");

        assert!(
            matches!(error, DomainError::Validation { .. }),
            "unexpected error: {error}"
        );
    }
}
