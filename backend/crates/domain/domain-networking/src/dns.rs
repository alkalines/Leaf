//! `PowerDNS` servers, DNS zones and records, reverse zones, and domain
//! forwarding.

use std::collections::BTreeSet;
use std::fmt;
use std::net::{IpAddr, Ipv4Addr};
use std::str::FromStr;

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use serde::{Deserialize, Serialize};

use crate::ids::{DnsRecordId, DnsServerId, DnsZoneId, DomainForwardingId};
use crate::pool::IpPool;

/// Whether a `PowerDNS` server is a primary or a secondary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DnsRole {
    /// Writable primary.
    Primary,
    /// Read-only secondary.
    Secondary,
}

impl DnsRole {
    /// The wire form of the role.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Secondary => "secondary",
        }
    }
}

impl FromStr for DnsRole {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "primary" => Ok(Self::Primary),
            "secondary" => Ok(Self::Secondary),
            other => Err(DomainError::validation(
                "role",
                format!("unknown dns role `{other}`"),
            )),
        }
    }
}

/// A registered `PowerDNS` server.
///
/// The password ciphertext is stored as the adapter produced it and is never
/// returned by reads, so the type exposes only whether credentials are set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DnsServer {
    id: DnsServerId,
    name: String,
    address: IpAddr,
    port: u16,
    database: String,
    username: String,
    password_ciphertext: String,
    role: DnsRole,
}

impl DnsServer {
    /// Register a `PowerDNS` server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name, address, port,
    /// database, username, or password is missing or the address is not an IP.
    pub fn new(
        id: DnsServerId,
        name: String,
        address: &str,
        port: u16,
        database: String,
        username: String,
        password_ciphertext: String,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        if address.trim().is_empty() {
            return Err(DomainError::validation("address", "blank"));
        }
        let parsed: IpAddr = address
            .trim()
            .parse()
            .map_err(|_| DomainError::validation("address", "not an ip address"))?;
        if port == 0 {
            return Err(DomainError::validation(
                "port",
                "must be between 1 and 65535",
            ));
        }
        if database.trim().is_empty() {
            return Err(DomainError::validation("database", "blank"));
        }
        if username.trim().is_empty() {
            return Err(DomainError::validation("username", "blank"));
        }
        if password_ciphertext.trim().is_empty() {
            return Err(DomainError::validation("password", "blank"));
        }

        Ok(Self {
            id,
            name,
            address: parsed,
            port,
            database,
            username,
            password_ciphertext,
            role: DnsRole::Primary,
        })
    }

    /// The server identifier.
    #[must_use]
    pub fn id(&self) -> DnsServerId {
        self.id
    }

    /// The display name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The address.
    #[must_use]
    pub fn address(&self) -> IpAddr {
        self.address
    }

    /// The database port.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The database name.
    #[must_use]
    pub fn database(&self) -> &str {
        &self.database
    }

    /// The database username.
    #[must_use]
    pub fn username(&self) -> &str {
        &self.username
    }

    /// The encrypted password, for the adapter that decrypts it.
    #[must_use]
    pub fn password_ciphertext(&self) -> &str {
        &self.password_ciphertext
    }

    /// Whether credentials are stored.
    #[must_use]
    pub fn has_credentials(&self) -> bool {
        !self.password_ciphertext.is_empty()
    }

    /// The role.
    #[must_use]
    pub fn role(&self) -> DnsRole {
        self.role
    }

    /// Change the role.
    pub fn set_role(&mut self, role: DnsRole) {
        self.role = role;
    }
}

/// What a connectivity test reported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectivityResult {
    /// Whether the server answered.
    pub reachable: bool,
    /// Whether the credentials authenticated.
    pub authenticated: bool,
    /// A short detail for the operator.
    pub detail: String,
}

/// Encrypts and decrypts secrets stored at rest, such as DNS passwords.
pub use leaf_kernel::cipher::SecretCipher;

/// The `PowerDNS` backend the panel pushes zones and records to.
#[async_trait]
pub trait DnsBackend: Send + Sync {
    /// Test whether a server is reachable and authenticates.
    ///
    /// # Errors
    ///
    /// Returns the adapter's own failure.
    async fn probe(
        &self,
        server: &DnsServer,
        password: &str,
    ) -> Result<ConnectivityResult, DomainError>;

    /// Push a whole zone to its server.
    ///
    /// # Errors
    ///
    /// Returns the adapter's own failure.
    async fn push_zone(
        &self,
        server: &DnsServer,
        password: &str,
        zone: &DnsZone,
    ) -> Result<(), DomainError>;

    /// Remove a zone from its server.
    ///
    /// # Errors
    ///
    /// Returns the adapter's own failure.
    async fn delete_zone(
        &self,
        server: &DnsServer,
        password: &str,
        zone: &DnsZone,
    ) -> Result<(), DomainError>;
}
/// The record types a zone carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum RecordType {
    /// IPv4 address.
    A,
    /// IPv6 address.
    Aaaa,
    /// Canonical name alias.
    Cname,
    /// Mail exchange.
    Mx,
    /// Free-form text.
    Txt,
    /// Nameserver.
    Ns,
    /// Service record.
    Srv,
    /// Start of authority, created with the zone.
    Soa,
    /// Reverse pointer, created by reverse DNS.
    Ptr,
}

impl RecordType {
    /// Every record type a user may create.
    #[must_use]
    pub fn all() -> [Self; 7] {
        [
            Self::A,
            Self::Aaaa,
            Self::Cname,
            Self::Mx,
            Self::Txt,
            Self::Ns,
            Self::Srv,
        ]
    }

    /// The wire form of the type.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::A => "A",
            Self::Aaaa => "AAAA",
            Self::Cname => "CNAME",
            Self::Mx => "MX",
            Self::Txt => "TXT",
            Self::Ns => "NS",
            Self::Srv => "SRV",
            Self::Soa => "SOA",
            Self::Ptr => "PTR",
        }
    }

    /// Whether a user may create records of this type.
    #[must_use]
    pub fn is_user_creatable(&self) -> bool {
        !matches!(self, Self::Soa | Self::Ptr)
    }
}

impl fmt::Display for RecordType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for RecordType {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        for kind in Self::all() {
            if kind.as_str().eq_ignore_ascii_case(text) {
                return Ok(kind);
            }
        }
        match text.to_ascii_uppercase().as_str() {
            "SOA" => Ok(Self::Soa),
            "PTR" => Ok(Self::Ptr),
            _ => Err(DomainError::validation(
                "type",
                format!("unsupported record type `{text}`"),
            )),
        }
    }
}

/// One record inside a zone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DnsRecord {
    id: DnsRecordId,
    name: String,
    kind: RecordType,
    value: String,
    ttl: u32,
}

impl DnsRecord {
    /// Build a record, validating the value against its type.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank, the TTL is
    /// zero, or the value is invalid for the type.
    pub fn new(
        id: DnsRecordId,
        name: String,
        kind: RecordType,
        value: String,
        ttl: u32,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        if ttl == 0 {
            return Err(DomainError::validation("ttl", "must be positive"));
        }
        validate_value(kind, &value)?;

        Ok(Self {
            id,
            name,
            kind,
            value,
            ttl,
        })
    }

    /// The record identifier.
    #[must_use]
    pub fn id(&self) -> DnsRecordId {
        self.id
    }

    /// The record name, relative to the zone, or `@` for the apex.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The record type.
    #[must_use]
    pub fn kind(&self) -> RecordType {
        self.kind
    }

    /// The record value.
    #[must_use]
    pub fn value(&self) -> &str {
        &self.value
    }

    /// The record TTL.
    #[must_use]
    pub fn ttl(&self) -> u32 {
        self.ttl
    }
}

fn validate_value(kind: RecordType, value: &str) -> Result<(), DomainError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(DomainError::validation("value", "blank"));
    }
    match kind {
        RecordType::A => {
            trimmed
                .parse::<Ipv4Addr>()
                .map_err(|_| DomainError::validation("value", "not an ipv4 address"))?;
        }
        RecordType::Aaaa => {
            trimmed
                .parse::<std::net::Ipv6Addr>()
                .map_err(|_| DomainError::validation("value", "not an ipv6 address"))?;
        }
        RecordType::Mx => {
            let mut parts = trimmed.split_whitespace();
            let priority = parts
                .next()
                .ok_or_else(|| DomainError::validation("value", "missing mx priority"))?;
            priority
                .parse::<u16>()
                .map_err(|_| DomainError::validation("value", "invalid mx priority"))?;
            let host = parts
                .next()
                .ok_or_else(|| DomainError::validation("value", "missing mx host"))?;
            if parts.next().is_some() || host.is_empty() {
                return Err(DomainError::validation("value", "invalid mx record"));
            }
        }
        RecordType::Srv => {
            let parts: Vec<&str> = trimmed.split_whitespace().collect();
            if parts.len() != 4 {
                return Err(DomainError::validation(
                    "value",
                    "srv needs priority, weight, port, and target",
                ));
            }
            for field in &parts[..3] {
                field
                    .parse::<u16>()
                    .map_err(|_| DomainError::validation("value", "invalid srv number"))?;
            }
        }
        RecordType::Cname | RecordType::Ns | RecordType::Ptr => {
            if trimmed.split_whitespace().count() != 1 {
                return Err(DomainError::validation("value", "invalid hostname"));
            }
        }
        RecordType::Txt | RecordType::Soa => {}
    }
    Ok(())
}

/// A DNS zone and the records it carries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DnsZone {
    id: DnsZoneId,
    server_id: DnsServerId,
    domain: String,
    owner: Option<UserId>,
    ttl: u32,
    reverse: bool,
    records: Vec<DnsRecord>,
}

impl DnsZone {
    /// Create a forward zone with its SOA and NS records.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the domain is blank or the TTL
    /// is zero.
    pub fn new(
        id: DnsZoneId,
        server_id: DnsServerId,
        domain: &str,
        owner: Option<UserId>,
        ttl: u32,
    ) -> Result<Self, DomainError> {
        let domain = normalized_domain(domain)?;
        if ttl == 0 {
            return Err(DomainError::validation("ttl", "must be positive"));
        }
        let mut zone = Self {
            id,
            server_id,
            domain: domain.clone(),
            owner,
            ttl,
            reverse: false,
            records: Vec::new(),
        };
        zone.records.push(DnsRecord::new(
            DnsRecordId::new(),
            "@".to_owned(),
            RecordType::Soa,
            format!("ns1.{domain}. hostmaster.{domain}. 1 3600 600 86400 300"),
            ttl,
        )?);
        zone.records.push(DnsRecord::new(
            DnsRecordId::new(),
            "@".to_owned(),
            RecordType::Ns,
            format!("ns1.{domain}."),
            ttl,
        )?);
        Ok(zone)
    }

    /// Create the reverse zone covering an IPv4 pool.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the TTL is zero.
    pub fn reverse_for_pool(
        id: DnsZoneId,
        server_id: DnsServerId,
        pool: &IpPool,
        ttl: u32,
    ) -> Result<Self, DomainError> {
        if ttl == 0 {
            return Err(DomainError::validation("ttl", "must be positive"));
        }
        let domain = reverse_zone_name(pool.cidr().network(), pool.cidr().prefix());
        let mut zone = Self {
            id,
            server_id,
            domain: domain.clone(),
            owner: None,
            ttl,
            reverse: true,
            records: Vec::new(),
        };
        zone.records.push(DnsRecord::new(
            DnsRecordId::new(),
            "@".to_owned(),
            RecordType::Soa,
            format!("ns1.{domain}. hostmaster.{domain}. 1 3600 600 86400 300"),
            ttl,
        )?);
        zone.records.push(DnsRecord::new(
            DnsRecordId::new(),
            "@".to_owned(),
            RecordType::Ns,
            format!("ns1.{domain}."),
            ttl,
        )?);
        Ok(zone)
    }

    /// The zone identifier.
    #[must_use]
    pub fn id(&self) -> DnsZoneId {
        self.id
    }

    /// The server the zone lives on.
    #[must_use]
    pub fn server_id(&self) -> DnsServerId {
        self.server_id
    }

    /// The zone's domain name.
    #[must_use]
    pub fn domain(&self) -> &str {
        &self.domain
    }

    /// The owner, when user-owned.
    #[must_use]
    pub fn owner(&self) -> Option<UserId> {
        self.owner
    }

    /// The default TTL.
    #[must_use]
    pub fn ttl(&self) -> u32 {
        self.ttl
    }

    /// Whether this is a reverse zone.
    #[must_use]
    pub fn is_reverse(&self) -> bool {
        self.reverse
    }

    /// The records.
    #[must_use]
    pub fn records(&self) -> &[DnsRecord] {
        &self.records
    }

    /// Add a record, refusing a duplicate name, type, and value.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] for a duplicate record and
    /// [`DomainError::Validation`] for a system-only record type.
    pub fn add_record(&mut self, record: DnsRecord) -> Result<(), DomainError> {
        if !record.kind().is_user_creatable() {
            return Err(DomainError::validation(
                "type",
                "system record types are managed by the panel",
            ));
        }
        if self.records.iter().any(|stored| {
            stored.name() == record.name()
                && stored.kind() == record.kind()
                && stored.value() == record.value()
        }) {
            return Err(DomainError::conflict("the record already exists"));
        }
        self.records.push(record);
        Ok(())
    }

    /// Remove a record.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when absent.
    pub fn remove_record(&mut self, id: DnsRecordId) -> Result<DnsRecord, DomainError> {
        let position = self
            .records
            .iter()
            .position(|record| record.id() == id)
            .ok_or_else(|| DomainError::not_found("dns record"))?;
        Ok(self.records.remove(position))
    }

    /// Create or replace the PTR record for an address in a reverse zone.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the target is blank or the zone
    /// is not a reverse zone.
    pub fn sync_ptr(&mut self, address: Ipv4Addr, target: &str) -> Result<(), DomainError> {
        if !self.reverse {
            return Err(DomainError::validation("zone", "not a reverse zone"));
        }
        if target.trim().is_empty() {
            return Err(DomainError::validation("ptr", "blank"));
        }
        let name = reverse_record_name(address);
        self.records
            .retain(|record| !(record.kind() == RecordType::Ptr && record.name() == name));
        let record = DnsRecord::new(
            DnsRecordId::new(),
            name,
            RecordType::Ptr,
            target.to_owned(),
            self.ttl,
        )?;
        self.records.push(record);
        Ok(())
    }

    /// Remove the PTR record for an address.
    pub fn remove_ptr(&mut self, address: Ipv4Addr) {
        let name = reverse_record_name(address);
        self.records
            .retain(|record| !(record.kind() == RecordType::Ptr && record.name() == name));
    }

    /// Whether this reverse zone covers an address.
    #[must_use]
    pub fn covers(&self, address: Ipv4Addr) -> bool {
        if !self.reverse {
            return false;
        }
        reverse_zone_name(address, 32).ends_with(&format!(".{}", self.domain))
            || reverse_record_name(address) == self.domain
    }
}

fn normalized_domain(domain: &str) -> Result<String, DomainError> {
    let trimmed = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    if trimmed.is_empty() {
        return Err(DomainError::validation("domain", "blank"));
    }
    if trimmed.contains(char::is_whitespace) || !trimmed.contains('.') {
        return Err(DomainError::validation("domain", "not a domain name"));
    }
    Ok(trimmed)
}

/// The reverse zone name covering a network and prefix.
#[must_use]
pub fn reverse_zone_name(network: Ipv4Addr, prefix: u8) -> String {
    let octets = network.octets();
    let labels = usize::from(prefix.div_ceil(8)).clamp(1, 4);
    let mut parts: Vec<String> = octets[..labels]
        .iter()
        .rev()
        .map(ToString::to_string)
        .collect();
    parts.push("in-addr.arpa".to_owned());
    parts.join(".")
}

/// The full PTR owner name for an address.
#[must_use]
pub fn reverse_record_name(address: Ipv4Addr) -> String {
    let octets = address.octets();
    format!(
        "{}.{}.{}.{}.in-addr.arpa.",
        octets[3], octets[2], octets[1], octets[0]
    )
}

/// The protocol a domain forwarding listens on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForwardProtocol {
    /// Plain HTTP.
    Http,
    /// TLS-terminated HTTPS.
    Https,
}

impl ForwardProtocol {
    /// The wire form of the protocol.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https => "https",
        }
    }
}

impl FromStr for ForwardProtocol {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "http" => Ok(Self::Http),
            "https" => Ok(Self::Https),
            other => Err(DomainError::validation(
                "protocol",
                format!("unknown forwarding protocol `{other}`"),
            )),
        }
    }
}

/// A domain forwarded to a server's address and port on one node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomainForwarding {
    id: DomainForwardingId,
    node_id: NodeId,
    server_id: ServerId,
    domain: String,
    protocol: ForwardProtocol,
    port: u16,
    target: IpAddr,
    created_at: jiff::Timestamp,
}

impl DomainForwarding {
    /// Create a forwarding entry.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank domain, a zero port, or
    /// an unspecified target address.
    #[expect(
        clippy::too_many_arguments,
        reason = "a forwarding entry carries its target and creation time"
    )]
    pub fn new(
        id: DomainForwardingId,
        node_id: NodeId,
        server_id: ServerId,
        domain: &str,
        protocol: ForwardProtocol,
        port: u16,
        target: IpAddr,
        created_at: jiff::Timestamp,
    ) -> Result<Self, DomainError> {
        let domain = normalized_domain(domain)?;
        if port == 0 {
            return Err(DomainError::validation(
                "port",
                "must be between 1 and 65535",
            ));
        }
        if target.is_unspecified() {
            return Err(DomainError::validation("target", "unspecified address"));
        }

        Ok(Self {
            id,
            node_id,
            server_id,
            domain,
            protocol,
            port,
            target,
            created_at,
        })
    }

    /// The entry identifier.
    #[must_use]
    pub fn id(&self) -> DomainForwardingId {
        self.id
    }

    /// The node serving the forwarding.
    #[must_use]
    pub fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// The server the domain forwards to.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.server_id
    }

    /// The forwarded domain.
    #[must_use]
    pub fn domain(&self) -> &str {
        &self.domain
    }

    /// The protocol.
    #[must_use]
    pub fn protocol(&self) -> ForwardProtocol {
        self.protocol
    }

    /// The target port.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The target address.
    #[must_use]
    pub fn target(&self) -> IpAddr {
        self.target
    }

    /// The target as a URL.
    #[must_use]
    pub fn target_url(&self) -> String {
        format!("{}://{}:{}", self.protocol.as_str(), self.target, self.port)
    }

    /// When the entry was created.
    #[must_use]
    pub fn created_at(&self) -> jiff::Timestamp {
        self.created_at
    }

    /// Whether two entries collide on node, domain, and port.
    #[must_use]
    pub fn collides_with(&self, node: NodeId, domain: &str, port: u16) -> bool {
        self.node_id == node && self.domain.eq_ignore_ascii_case(domain) && self.port == port
    }
}

/// Identifiers of the owners allowed to see a user's zones.
#[must_use]
pub fn visible_owners(owner: Option<UserId>, actor: UserId, admin: bool) -> bool {
    admin || owner == Some(actor)
}

/// Keep the `BTreeSet` import used by the domain module's downstream users.
pub type ForwardingSet = BTreeSet<DomainForwardingId>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{IpPoolId, Ipv4Cidr};

    #[test]
    fn dns_server_validation_rejects_missing_fields_and_bad_address() {
        let id = DnsServerId::new();
        assert!(
            DnsServer::new(
                id,
                "dns".to_owned(),
                "10.0.0.1",
                0,
                "pdns".to_owned(),
                "u".to_owned(),
                "c".to_owned()
            )
            .is_err()
        );
        assert!(
            DnsServer::new(
                id,
                "dns".to_owned(),
                "not-an-ip",
                3306,
                "pdns".to_owned(),
                "u".to_owned(),
                "c".to_owned()
            )
            .is_err()
        );
        assert!(
            DnsServer::new(
                id,
                " ".to_owned(),
                "10.0.0.1",
                3306,
                "pdns".to_owned(),
                "u".to_owned(),
                "c".to_owned()
            )
            .is_err()
        );
        assert!(
            DnsServer::new(
                id,
                "dns".to_owned(),
                "10.0.0.1",
                3306,
                " ".to_owned(),
                "u".to_owned(),
                "c".to_owned()
            )
            .is_err()
        );
        assert!(
            DnsServer::new(
                id,
                "dns".to_owned(),
                "10.0.0.1",
                3306,
                "pdns".to_owned(),
                " ".to_owned(),
                "c".to_owned()
            )
            .is_err()
        );
        assert!(
            DnsServer::new(
                id,
                "dns".to_owned(),
                "10.0.0.1",
                3306,
                "pdns".to_owned(),
                "u".to_owned(),
                " ".to_owned()
            )
            .is_err()
        );
        let server = DnsServer::new(
            id,
            "dns".to_owned(),
            "10.0.0.1",
            3306,
            "pdns".to_owned(),
            "u".to_owned(),
            "cipher".to_owned(),
        )
        .expect("valid server");
        assert!(server.has_credentials());
    }

    #[test]
    fn zone_starts_with_soa_and_ns() {
        let zone = DnsZone::new(
            DnsZoneId::new(),
            DnsServerId::new(),
            "example.com",
            None,
            3600,
        )
        .expect("valid zone");
        let kinds: Vec<RecordType> = zone.records().iter().map(DnsRecord::kind).collect();
        assert_eq!(kinds, vec![RecordType::Soa, RecordType::Ns]);
    }

    #[test]
    fn record_values_are_validated_by_type() {
        let id = DnsRecordId::new();
        assert!(
            DnsRecord::new(
                id,
                "@".to_owned(),
                RecordType::A,
                "10.0.0.1".to_owned(),
                300
            )
            .is_ok()
        );
        assert!(
            DnsRecord::new(id, "@".to_owned(), RecordType::A, "not-ip".to_owned(), 300).is_err()
        );
        assert!(
            DnsRecord::new(
                id,
                "@".to_owned(),
                RecordType::Aaaa,
                "2001:db8::1".to_owned(),
                300
            )
            .is_ok()
        );
        assert!(
            DnsRecord::new(
                id,
                "@".to_owned(),
                RecordType::Mx,
                "abc mail.example.com".to_owned(),
                300
            )
            .is_err()
        );
        assert!(
            DnsRecord::new(
                id,
                "@".to_owned(),
                RecordType::Mx,
                "10 mail.example.com".to_owned(),
                300
            )
            .is_ok()
        );
        assert!(
            DnsRecord::new(
                id,
                "@".to_owned(),
                RecordType::Srv,
                "10 5 443 target.example.com".to_owned(),
                300
            )
            .is_ok()
        );
        assert!(
            DnsRecord::new(
                id,
                "@".to_owned(),
                RecordType::Srv,
                "10 5 443".to_owned(),
                300
            )
            .is_err()
        );
        assert!(
            DnsRecord::new(
                id,
                "@".to_owned(),
                RecordType::Txt,
                "v=spf1 -all".to_owned(),
                300
            )
            .is_ok()
        );
    }

    #[test]
    fn reverse_zone_names_cover_pool_networks() {
        let pool = IpPool::new(
            IpPoolId::new(),
            "public".to_owned(),
            Ipv4Cidr::parse("203.0.113.0/24").expect("valid"),
            "203.0.113.1".parse().expect("valid"),
        )
        .expect("valid pool");
        let zone = DnsZone::reverse_for_pool(DnsZoneId::new(), DnsServerId::new(), &pool, 300)
            .expect("valid reverse zone");
        assert_eq!(zone.domain(), "113.0.203.in-addr.arpa");
        assert!(zone.covers("203.0.113.10".parse().expect("valid")));
        assert_eq!(
            reverse_record_name("203.0.113.10".parse().expect("valid")),
            "10.113.0.203.in-addr.arpa."
        );
    }

    #[test]
    fn ptr_records_sync_on_reverse_zones() {
        let pool = IpPool::new(
            IpPoolId::new(),
            "public".to_owned(),
            Ipv4Cidr::parse("203.0.113.0/24").expect("valid"),
            "203.0.113.1".parse().expect("valid"),
        )
        .expect("valid pool");
        let mut zone = DnsZone::reverse_for_pool(DnsZoneId::new(), DnsServerId::new(), &pool, 300)
            .expect("valid reverse zone");
        zone.sync_ptr("203.0.113.10".parse().expect("valid"), "host.example.com.")
            .expect("syncs");
        let ptrs: Vec<&DnsRecord> = zone
            .records()
            .iter()
            .filter(|record| record.kind() == RecordType::Ptr)
            .collect();
        assert_eq!(ptrs.len(), 1);
        assert_eq!(ptrs[0].value(), "host.example.com.");
    }

    #[test]
    fn forwarding_entries_validate_and_collide() {
        let node = NodeId::new();
        let server = ServerId::new();
        let at: jiff::Timestamp = "2026-12-16T10:00:00Z".parse().expect("valid");
        let entry = DomainForwarding::new(
            DomainForwardingId::new(),
            node,
            server,
            "app.example.com",
            ForwardProtocol::Https,
            8443,
            "203.0.113.10".parse().expect("valid"),
            at,
        )
        .expect("valid forwarding");
        assert!(entry.collides_with(node, "APP.example.com", 8443));
        assert!(!entry.collides_with(node, "app.example.com", 8444));
        assert!(
            DomainForwarding::new(
                DomainForwardingId::new(),
                node,
                server,
                " ",
                ForwardProtocol::Http,
                80,
                "203.0.113.10".parse().expect("valid"),
                at,
            )
            .is_err()
        );
    }
}
