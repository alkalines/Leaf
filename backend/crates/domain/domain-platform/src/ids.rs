//! Identifier newtypes owned by the platform domain.

use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use uuid::Uuid;

macro_rules! identifier {
    ($($(#[$meta:meta])* $name:ident),* $(,)?) => {
        $(
            $(#[$meta])*
            #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
            pub struct $name(Uuid);

            impl $name {
                /// Generate a fresh identifier.
                #[must_use]
                pub fn new() -> Self {
                    Self(Uuid::now_v7())
                }

                /// Wrap an existing UUID.
                #[must_use]
                pub fn from_uuid(value: Uuid) -> Self {
                    Self(value)
                }

                /// The underlying UUID.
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
                    write!(formatter, "{}", self.0)
                }
            }

            impl FromStr for $name {
                type Err = DomainError;

                fn from_str(text: &str) -> Result<Self, Self::Err> {
                    Uuid::parse_str(text).map(Self).map_err(|_| {
                        DomainError::validation(stringify!($name), "not a uuid")
                    })
                }
            }

            impl serde::Serialize for $name {
                fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                    self.0.serialize(serializer)
                }
            }

            impl<'de> serde::Deserialize<'de> for $name {
                fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                    Uuid::deserialize(deserializer).map(Self)
                }
            }
        )*
    };
}

identifier! {
    /// Identifier of a VPS plan.
    VpsPlanId,
    /// Identifier of a user plan.
    UserPlanId,
    /// Identifier of a DNS plan.
    DnsPlanId,
    /// Identifier of an administrator ACL.
    AclId,
    /// Identifier of an API credential pair.
    ApiCredentialId,
    /// Identifier of a node group.
    NodeGroupId,
    /// Identifier of a server group.
    ServerGroupId,
    /// Identifier of an import source.
    ImportSourceId,
    /// Identifier of a datacenter.
    DatacenterId,
    /// Identifier of a floor.
    FloorId,
    /// Identifier of a rack.
    RackId,
    /// Identifier of a rack position.
    RackPositionId,
    /// Identifier of a baremetal server.
    BaremetalId,
    /// Identifier of a load balancer.
    LoadBalancerId,
    /// Identifier of a passthrough device.
    PassthroughDeviceId,
    /// Identifier of a panel notice.
    NoticeId,
    /// Identifier of an email template.
    EmailTemplateId,
    /// Identifier of a recipe.
    RecipeId,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_ids_are_distinct_and_round_trip() {
        let id = VpsPlanId::new();
        assert_ne!(id, VpsPlanId::new());
        assert_eq!(
            VpsPlanId::from_str(&id.to_string()).expect("round trips"),
            id
        );
        assert!(VpsPlanId::from_str("bad").is_err());
    }
}
