//! An API key record and its owner.

use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use domain_access::Permission;
use jiff::Timestamp;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ApiKeyId, OrganizationId, UserId};
use serde::{Deserialize, Serialize};

/// The owner of an API key: a user or an organization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "id", rename_all = "kebab-case")]
pub enum KeyOwner {
    /// A personal key.
    User(UserId),
    /// An organization-owned key.
    Organization(OrganizationId),
}

impl KeyOwner {
    /// The identifier as text.
    #[must_use]
    pub fn id_text(self) -> String {
        match self {
            Self::User(id) => id.to_string(),
            Self::Organization(id) => id.to_string(),
        }
    }

    /// The owner kind as the API renders it.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::User(_) => "user",
            Self::Organization(_) => "organization",
        }
    }
}

impl fmt::Display for KeyOwner {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}:{}", self.kind(), self.id_text())
    }
}

impl FromStr for KeyOwner {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let Some((kind, id)) = text.split_once(':') else {
            return Err(DomainError::validation("owner", "malformed owner"));
        };

        match kind {
            "user" => id
                .parse()
                .map(Self::User)
                .map_err(|_| DomainError::validation("owner", "malformed owner id")),
            "organization" => id
                .parse()
                .map(Self::Organization)
                .map_err(|_| DomainError::validation("owner", "malformed owner id")),
            other => Err(DomainError::validation(
                "owner",
                format!("unknown owner kind `{other}`"),
            )),
        }
    }
}

/// A scoped API key.
///
/// The secret is stored hashed and is never exposed after creation; only its
/// prefix is kept so a key can be recognized in the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiKey {
    id: ApiKeyId,
    owner: KeyOwner,
    created_by: UserId,
    name: String,
    prefix: String,
    secret_hash: String,
    scope: BTreeSet<Permission>,
    expires_at: Option<Timestamp>,
    allowed_ips: Vec<String>,
    last_used_at: Option<Timestamp>,
    revoked_at: Option<Timestamp>,
    created_at: Timestamp,
}

impl ApiKey {
    /// Build a new key, rejecting a blank name.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank name or a malformed IP
    /// allowlist entry.
    #[expect(
        clippy::too_many_arguments,
        reason = "the record carries every creation field; a builder would only rename them"
    )]
    pub fn new(
        id: ApiKeyId,
        owner: KeyOwner,
        created_by: UserId,
        name: impl Into<String>,
        prefix: impl Into<String>,
        secret_hash: impl Into<String>,
        scope: BTreeSet<Permission>,
        expires_at: Option<Timestamp>,
        allowed_ips: Vec<String>,
        created_at: Timestamp,
    ) -> Result<Self, DomainError> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }

        for ip in &allowed_ips {
            ip.parse::<std::net::IpAddr>()
                .map_err(|_| DomainError::validation("allowed_ips", "malformed ip address"))?;
        }

        Ok(Self {
            id,
            owner,
            created_by,
            name,
            prefix: prefix.into(),
            secret_hash: secret_hash.into(),
            scope,
            expires_at,
            allowed_ips,
            last_used_at: None,
            revoked_at: None,
            created_at,
        })
    }

    /// The key identifier.
    #[must_use]
    pub fn id(&self) -> ApiKeyId {
        self.id
    }

    /// The owner.
    #[must_use]
    pub fn owner(&self) -> KeyOwner {
        self.owner
    }

    /// Who created the key.
    #[must_use]
    pub fn created_by(&self) -> UserId {
        self.created_by
    }

    /// The operator-facing name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The visible prefix that identifies the key in a list.
    #[must_use]
    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    /// The stored hash of the secret.
    #[must_use]
    pub fn secret_hash(&self) -> &str {
        &self.secret_hash
    }

    /// The permission scope.
    #[must_use]
    pub fn scope(&self) -> &BTreeSet<Permission> {
        &self.scope
    }

    /// The expiry, when one is set.
    #[must_use]
    pub fn expires_at(&self) -> Option<Timestamp> {
        self.expires_at
    }

    /// The IP allowlist; empty means any address.
    #[must_use]
    pub fn allowed_ips(&self) -> &[String] {
        &self.allowed_ips
    }

    /// When the key last authenticated a request.
    #[must_use]
    pub fn last_used_at(&self) -> Option<Timestamp> {
        self.last_used_at
    }

    /// When the key was revoked.
    #[must_use]
    pub fn revoked_at(&self) -> Option<Timestamp> {
        self.revoked_at
    }

    /// When the key was created.
    #[must_use]
    pub fn created_at(&self) -> Timestamp {
        self.created_at
    }

    /// Whether the key was revoked.
    #[must_use]
    pub fn is_revoked(&self) -> bool {
        self.revoked_at.is_some()
    }

    /// Whether the key has expired at `now`.
    #[must_use]
    pub fn is_expired(&self, now: Timestamp) -> bool {
        self.expires_at.is_some_and(|expiry| now >= expiry)
    }

    /// Whether `ip` is allowed by the allowlist.
    #[must_use]
    pub fn allows_ip(&self, ip: std::net::IpAddr) -> bool {
        self.allowed_ips.is_empty()
            || self
                .allowed_ips
                .iter()
                .filter_map(|entry| entry.parse::<std::net::IpAddr>().ok())
                .any(|allowed| allowed == ip)
    }

    /// Whether the key may authenticate at `now` from `ip`.
    #[must_use]
    pub fn is_usable(&self, now: Timestamp, ip: std::net::IpAddr) -> bool {
        !self.is_revoked() && !self.is_expired(now) && self.allows_ip(ip)
    }

    /// Revoke the key.
    pub fn revoke(&mut self, now: Timestamp) {
        if self.revoked_at.is_none() {
            self.revoked_at = Some(now);
        }
    }

    /// Record a successful use.
    pub fn touch(&mut self, now: Timestamp) {
        self.last_used_at = Some(now);
    }

    /// Replace the scope.
    pub fn set_scope(&mut self, scope: BTreeSet<Permission>) {
        self.scope = scope;
    }

    /// Rename the key.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank name.
    pub fn rename(&mut self, name: impl Into<String>) -> Result<(), DomainError> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        self.name = name;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().expect("valid instant")
    }

    fn key() -> ApiKey {
        ApiKey::new(
            ApiKeyId::new(),
            KeyOwner::User(UserId::new()),
            UserId::new(),
            "CI",
            "leaf_abc",
            "hash",
            BTreeSet::from([Permission::ServerList]),
            Some(at("2026-12-16T10:00:00Z")),
            vec!["10.0.0.1".to_owned()],
            at("2026-12-15T10:00:00Z"),
        )
        .expect("valid key")
    }

    #[test]
    fn an_expired_key_is_not_usable() {
        let key = key();
        assert!(key.is_usable(at("2026-12-15T11:00:00Z"), "10.0.0.1".parse().expect("ip")));
        assert!(!key.is_usable(at("2026-12-16T10:00:00Z"), "10.0.0.1".parse().expect("ip")));
    }

    #[test]
    fn an_address_outside_the_allowlist_is_refused() {
        let key = key();
        assert!(!key.is_usable(at("2026-12-15T11:00:00Z"), "10.0.0.2".parse().expect("ip")));
    }

    #[test]
    fn a_revoked_key_is_not_usable() {
        let mut key = key();
        key.revoke(at("2026-12-15T11:00:00Z"));
        assert!(key.is_revoked());
        assert!(!key.is_usable(at("2026-12-15T11:00:00Z"), "10.0.0.1".parse().expect("ip")));
    }

    #[test]
    fn a_blank_name_is_rejected() {
        assert!(
            ApiKey::new(
                ApiKeyId::new(),
                KeyOwner::User(UserId::new()),
                UserId::new(),
                " ",
                "prefix",
                "hash",
                BTreeSet::new(),
                None,
                Vec::new(),
                at("2026-12-15T10:00:00Z"),
            )
            .is_err()
        );
    }
}
