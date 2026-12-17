//! API credential pairs.

use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;
use serde::{Deserialize, Serialize};

use crate::ids::ApiCredentialId;

/// Whether an API credential pair belongs to an administrator or a user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CredentialScope {
    /// An administrator pair acting on administrative routes.
    Admin,
    /// An end-user pair acting as its owner.
    EndUser,
}

/// An API credential pair whose secret is shown once and stored hashed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiCredential {
    id: ApiCredentialId,
    key_id: String,
    owner: UserId,
    scope: CredentialScope,
    secret_hash: String,
    memo: String,
    #[serde(default)]
    allowed_ips: Vec<String>,
    #[serde(default = "default_logging")]
    logging: bool,
    revoked: bool,
}

const fn default_logging() -> bool {
    true
}

impl ApiCredential {
    /// Create a pair from its key id and hashed secret.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the key id or hash is blank.
    pub fn new(
        id: ApiCredentialId,
        key_id: String,
        owner: UserId,
        scope: CredentialScope,
        secret_hash: String,
    ) -> Result<Self, DomainError> {
        if key_id.trim().is_empty() {
            return Err(DomainError::validation("key_id", "blank"));
        }
        if secret_hash.trim().is_empty() {
            return Err(DomainError::validation("secret_hash", "blank"));
        }

        Ok(Self {
            id,
            key_id,
            owner,
            scope,
            secret_hash,
            memo: String::new(),
            allowed_ips: Vec::new(),
            logging: true,
            revoked: false,
        })
    }

    /// The pair identifier.
    #[must_use]
    pub fn id(&self) -> ApiCredentialId {
        self.id
    }

    /// The public key id.
    #[must_use]
    pub fn key_id(&self) -> &str {
        &self.key_id
    }

    /// The owner the pair acts as.
    #[must_use]
    pub fn owner(&self) -> UserId {
        self.owner
    }

    /// Whether the pair is administrative or end-user.
    #[must_use]
    pub fn scope(&self) -> CredentialScope {
        self.scope
    }

    /// The hashed secret, for verification only.
    #[must_use]
    pub fn secret_hash(&self) -> &str {
        &self.secret_hash
    }

    /// The memo.
    #[must_use]
    pub fn memo(&self) -> &str {
        &self.memo
    }

    /// The allowed source addresses, as IPs or CIDRs; empty allows any.
    #[must_use]
    pub fn allowed_ips(&self) -> &[String] {
        &self.allowed_ips
    }

    /// Whether calls made with the pair are written to the API log.
    #[must_use]
    pub fn is_logging(&self) -> bool {
        self.logging
    }

    /// Whether the pair is revoked.
    #[must_use]
    pub fn is_revoked(&self) -> bool {
        self.revoked
    }

    /// Set the memo.
    pub fn set_memo(&mut self, memo: String) {
        self.memo = memo;
    }

    /// Replace the source address allowlist.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an entry that is neither an IP
    /// address nor a CIDR block.
    pub fn set_allowed_ips(&mut self, allowed_ips: Vec<String>) -> Result<(), DomainError> {
        for entry in &allowed_ips {
            if !is_valid_allowlist_entry(entry) {
                return Err(DomainError::validation(
                    "allowed_ips",
                    format!("`{entry}` is not an IP address or CIDR block"),
                ));
            }
        }
        self.allowed_ips = allowed_ips;
        Ok(())
    }

    /// Enable or disable writing calls made with the pair to the API log.
    pub fn set_logging(&mut self, logging: bool) {
        self.logging = logging;
    }

    /// Whether a call from `address` passes the allowlist.
    #[must_use]
    pub fn allows_address(&self, address: std::net::IpAddr) -> bool {
        self.allowed_ips.is_empty()
            || self
                .allowed_ips
                .iter()
                .any(|entry| allowlist_entry_allows(entry, address))
    }

    /// Revoke the pair.
    pub fn revoke(&mut self) {
        self.revoked = true;
    }

    /// Whether the pair may act as `actor`.
    #[must_use]
    pub fn acts_as(&self, actor: UserId) -> bool {
        !self.revoked && self.owner == actor
    }
}

fn is_valid_allowlist_entry(entry: &str) -> bool {
    if entry.parse::<std::net::IpAddr>().is_ok() {
        return true;
    }
    let Some((base, prefix)) = entry.split_once('/') else {
        return false;
    };
    match (base.parse::<std::net::IpAddr>(), prefix.parse::<u8>()) {
        (Ok(std::net::IpAddr::V4(_)), Ok(bits)) => bits <= 32,
        (Ok(std::net::IpAddr::V6(_)), Ok(bits)) => bits <= 128,
        _ => false,
    }
}

fn allowlist_entry_allows(entry: &str, address: std::net::IpAddr) -> bool {
    if let Ok(ip) = entry.parse::<std::net::IpAddr>() {
        return ip == address;
    }
    let Some((base, prefix)) = entry.split_once('/') else {
        return false;
    };
    let Ok(bits) = prefix.parse::<u8>() else {
        return false;
    };
    match (base.parse::<std::net::IpAddr>(), address) {
        (Ok(std::net::IpAddr::V4(net)), std::net::IpAddr::V4(ip)) if bits <= 32 => {
            let mask = if bits == 0 {
                0
            } else {
                u32::MAX << (32 - u32::from(bits))
            };
            (u32::from(net) & mask) == (u32::from(ip) & mask)
        }
        (Ok(std::net::IpAddr::V6(net)), std::net::IpAddr::V6(ip)) if bits <= 128 => {
            let mask = if bits == 0 {
                0
            } else {
                u128::MAX << (128 - u32::from(bits))
            };
            (u128::from(net) & mask) == (u128::from(ip) & mask)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credential_never_exposes_a_plaintext_secret_and_revokes() {
        let owner = UserId::new();
        let mut credential = ApiCredential::new(
            ApiCredentialId::new(),
            "key-1".to_owned(),
            owner,
            CredentialScope::EndUser,
            "$argon2id$hash".to_owned(),
        )
        .expect("valid credential");

        assert_eq!(credential.secret_hash(), "$argon2id$hash");
        assert!(credential.acts_as(owner));
        assert!(!credential.acts_as(UserId::new()));

        credential.revoke();
        assert!(credential.is_revoked());
        assert!(!credential.acts_as(owner));
    }

    #[test]
    fn credential_rejects_blank_key_or_hash() {
        assert!(
            ApiCredential::new(
                ApiCredentialId::new(),
                " ".to_owned(),
                UserId::new(),
                CredentialScope::Admin,
                "hash".to_owned(),
            )
            .is_err()
        );
        assert!(
            ApiCredential::new(
                ApiCredentialId::new(),
                "key".to_owned(),
                UserId::new(),
                CredentialScope::Admin,
                " ".to_owned(),
            )
            .is_err()
        );
    }
}
