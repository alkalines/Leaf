//! Identifier newtypes and IP value objects owned by the networking domain.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};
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
    /// Identifier of an IPv4 IP pool.
    IpPoolId,
    /// Identifier of an address inside a pool.
    IpAddressId,
    /// Identifier of an IPv6 subnet.
    Ipv6SubnetId,
    /// Identifier of a VPC.
    VpcId,
    /// Identifier of a VPC subnet.
    VpcSubnetId,
    /// Identifier of a security group.
    SecurityGroupId,
    /// Identifier of a NAT gateway.
    NatGatewayId,
    /// Identifier of a VPC peering.
    PeeringId,
    /// Identifier of an IP log entry.
    IpLogId,
    /// Identifier of a node group.
    NodeGroupId,
    /// Identifier of a server group.
    ServerGroupId,
    /// Identifier of a `PowerDNS` server.
    DnsServerId,
    /// Identifier of a DNS zone.
    DnsZoneId,
    /// Identifier of a record inside a DNS zone.
    DnsRecordId,
    /// Identifier of a domain forwarding entry.
    DomainForwardingId,
}

/// A validated IPv4 subnet in CIDR notation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Ipv4Cidr {
    network: Ipv4Addr,
    prefix: u8,
}

impl Ipv4Cidr {
    /// Build a CIDR, masking the network address.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the prefix is above 32.
    pub fn new(network: Ipv4Addr, prefix: u8) -> Result<Self, DomainError> {
        if prefix > 32 {
            return Err(DomainError::validation("cidr", "prefix out of range"));
        }

        let mask = mask_v4(prefix);
        Ok(Self {
            network: Ipv4Addr::from(u32::from(network) & u32::from(mask)),
            prefix,
        })
    }

    /// Parse `a.b.c.d/n`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the text is not a valid CIDR.
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        let (address, prefix) = text
            .split_once('/')
            .ok_or_else(|| DomainError::validation("cidr", "missing prefix"))?;
        let network: Ipv4Addr = address
            .parse()
            .map_err(|_| DomainError::validation("cidr", "not an ipv4 address"))?;
        let prefix: u8 = prefix
            .parse()
            .map_err(|_| DomainError::validation("cidr", "invalid prefix"))?;

        Self::new(network, prefix)
    }

    /// The network address.
    #[must_use]
    pub fn network(&self) -> Ipv4Addr {
        self.network
    }

    /// The prefix length.
    #[must_use]
    pub fn prefix(&self) -> u8 {
        self.prefix
    }

    /// The netmask.
    #[must_use]
    pub fn netmask(&self) -> Ipv4Addr {
        mask_v4(self.prefix)
    }

    /// The broadcast address.
    #[must_use]
    pub fn broadcast(&self) -> Ipv4Addr {
        let mask = u32::from(mask_v4(self.prefix));
        Ipv4Addr::from(u32::from(self.network) | !mask)
    }

    /// Whether an address lies inside the CIDR.
    #[must_use]
    pub fn contains(&self, address: Ipv4Addr) -> bool {
        let mask = u32::from(self.netmask());
        (u32::from(address) & mask) == u32::from(self.network)
    }

    /// Whether two CIDRs share any address.
    #[must_use]
    pub fn overlaps(&self, other: &Self) -> bool {
        let mask = u32::from(mask_v4(self.prefix.min(other.prefix)));
        (u32::from(self.network) & mask) == (u32::from(other.network) & mask)
    }
}

fn mask_v4(prefix: u8) -> Ipv4Addr {
    if prefix == 0 {
        return Ipv4Addr::UNSPECIFIED;
    }
    Ipv4Addr::from(u32::MAX << (32 - u32::from(prefix)))
}

/// A validated IPv6 subnet in CIDR notation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Ipv6Cidr {
    network: Ipv6Addr,
    prefix: u8,
}

impl Ipv6Cidr {
    /// Build a CIDR, masking the network address.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the prefix is above 128.
    pub fn new(network: Ipv6Addr, prefix: u8) -> Result<Self, DomainError> {
        if prefix > 128 {
            return Err(DomainError::validation("cidr", "prefix out of range"));
        }

        let mask = mask_v6(prefix);
        Ok(Self {
            network: Ipv6Addr::from(u128::from(network) & u128::from(mask)),
            prefix,
        })
    }

    /// Parse `xxxx::/n`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the text is not a valid CIDR.
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        let (address, prefix) = text
            .split_once('/')
            .ok_or_else(|| DomainError::validation("cidr", "missing prefix"))?;
        let network: Ipv6Addr = address
            .parse()
            .map_err(|_| DomainError::validation("cidr", "not an ipv6 address"))?;
        let prefix: u8 = prefix
            .parse()
            .map_err(|_| DomainError::validation("cidr", "invalid prefix"))?;

        Self::new(network, prefix)
    }

    /// The network address.
    #[must_use]
    pub fn network(&self) -> Ipv6Addr {
        self.network
    }

    /// The prefix length.
    #[must_use]
    pub fn prefix(&self) -> u8 {
        self.prefix
    }

    /// The netmask for the prefix.
    #[must_use]
    pub fn netmask(&self) -> Ipv6Addr {
        mask_v6(self.prefix)
    }
    /// Whether an address lies inside the CIDR.
    #[must_use]
    pub fn contains(&self, address: Ipv6Addr) -> bool {
        let mask = u128::from(mask_v6(self.prefix));
        (u128::from(address) & mask) == u128::from(self.network)
    }

    /// Whether two CIDRs share any address.
    #[must_use]
    pub fn overlaps(&self, other: &Self) -> bool {
        let mask = u128::from(mask_v6(self.prefix.min(other.prefix)));
        (u128::from(self.network) & mask) == (u128::from(other.network) & mask)
    }

    /// The nth address in the subnet, starting at the network address.
    #[must_use]
    pub fn nth(&self, offset: u128) -> Ipv6Addr {
        Ipv6Addr::from(u128::from(self.network).wrapping_add(offset))
    }

    /// The number of addresses in the subnet, saturated at `u128::MAX`.
    #[must_use]
    pub fn size(&self) -> u128 {
        let host_bits = 128 - u32_from_prefix(self.prefix);
        if host_bits >= 128 {
            u128::MAX
        } else {
            1_u128 << host_bits
        }
    }
}

fn mask_v6(prefix: u8) -> Ipv6Addr {
    if prefix == 0 {
        return Ipv6Addr::UNSPECIFIED;
    }
    Ipv6Addr::from(u128::MAX << (128 - u32_from_prefix(prefix)))
}

fn u32_from_prefix(prefix: u8) -> u32 {
    u32::from(prefix.min(128))
}

/// A single address inside an IP pool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoolAddress {
    address: IpAddr,
}

impl PoolAddress {
    /// Build an address value.
    #[must_use]
    pub fn new(address: IpAddr) -> Self {
        Self { address }
    }

    /// The address.
    #[must_use]
    pub fn address(&self) -> IpAddr {
        self.address
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipv4_cidr_masks_and_contains() {
        let cidr = Ipv4Cidr::parse("10.0.1.5/24").expect("valid");
        assert_eq!(cidr.network(), Ipv4Addr::new(10, 0, 1, 0));
        assert_eq!(cidr.netmask(), Ipv4Addr::new(255, 255, 255, 0));
        assert_eq!(cidr.broadcast(), Ipv4Addr::new(10, 0, 1, 255));
        assert!(cidr.contains(Ipv4Addr::new(10, 0, 1, 42)));
        assert!(!cidr.contains(Ipv4Addr::new(10, 0, 2, 1)));
    }

    #[test]
    fn overlapping_cidrs_are_detected() {
        let a = Ipv4Cidr::parse("10.0.0.0/16").expect("valid");
        let b = Ipv4Cidr::parse("10.0.5.0/24").expect("valid");
        let c = Ipv4Cidr::parse("10.1.0.0/24").expect("valid");

        assert!(a.overlaps(&b));
        assert!(b.overlaps(&a));
        assert!(!a.overlaps(&c));
    }

    #[test]
    fn ipv6_cidr_masks_contains_and_overlaps() {
        let subnet = Ipv6Cidr::parse("2001:db8:1::/64").expect("valid");
        assert!(subnet.contains("2001:db8:1::42".parse().expect("valid")));
        assert!(!subnet.contains("2001:db8:2::42".parse().expect("valid")));
        assert_eq!(
            subnet.nth(2),
            "2001:db8:1::2".parse::<Ipv6Addr>().expect("valid")
        );
        assert!(subnet.overlaps(&Ipv6Cidr::parse("2001:db8:1::/80").expect("valid")));
        assert!(!subnet.overlaps(&Ipv6Cidr::parse("2001:db8:2::/64").expect("valid")));
    }

    #[test]
    fn invalid_cidrs_are_rejected() {
        assert!(Ipv4Cidr::parse("10.0.0.0").is_err());
        assert!(Ipv4Cidr::parse("10.0.0.0/33").is_err());
        assert!(Ipv6Cidr::parse("2001:db8::/129").is_err());
    }

    #[test]
    fn fresh_ids_round_trip() {
        let id = IpPoolId::new();
        assert_eq!(
            IpPoolId::from_str(&id.to_string()).expect("round trips"),
            id
        );
    }
}
