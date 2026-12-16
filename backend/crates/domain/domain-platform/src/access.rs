//! Administrator ACLs and API credential pairs.

use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;
use serde::{Deserialize, Serialize};

use crate::ids::{AclId, ApiCredentialId};

/// The resource areas an administrator ACL can grant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AclResource {
    /// Server management.
    Servers,
    /// User management.
    Users,
    /// Node management.
    Nodes,
    /// Plan management.
    Plans,
    /// Template and ISO management.
    Media,
    /// IP pool management.
    IpPools,
    /// DNS management.
    Dns,
    /// VPC management.
    Vpc,
    /// Firewall management.
    Firewall,
    /// Backup management.
    Backups,
    /// Monitoring and alerts.
    Monitoring,
    /// Audit and activity logs.
    Logs,
    /// Panel settings.
    Settings,
}

impl AclResource {
    /// Every resource, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 13] {
        [
            Self::Servers,
            Self::Users,
            Self::Nodes,
            Self::Plans,
            Self::Media,
            Self::IpPools,
            Self::Dns,
            Self::Vpc,
            Self::Firewall,
            Self::Backups,
            Self::Monitoring,
            Self::Logs,
            Self::Settings,
        ]
    }

    /// The wire form of the resource.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Servers => "servers",
            Self::Users => "users",
            Self::Nodes => "nodes",
            Self::Plans => "plans",
            Self::Media => "media",
            Self::IpPools => "ip_pools",
            Self::Dns => "dns",
            Self::Vpc => "vpc",
            Self::Firewall => "firewall",
            Self::Backups => "backups",
            Self::Monitoring => "monitoring",
            Self::Logs => "logs",
            Self::Settings => "settings",
        }
    }
}

impl fmt::Display for AclResource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for AclResource {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        for resource in Self::all() {
            if resource.as_str() == text {
                return Ok(resource);
            }
        }

        Err(DomainError::validation(
            "resource",
            format!("unknown acl resource `{text}`"),
        ))
    }
}

/// A named permission set assignable to administrator accounts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminAcl {
    id: AclId,
    name: String,
    resources: BTreeSet<AclResource>,
    assigned_accounts: BTreeSet<UserId>,
}

impl AdminAcl {
    /// Create an ACL with a resource set.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn new(
        id: AclId,
        name: String,
        resources: impl IntoIterator<Item = AclResource>,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }

        Ok(Self {
            id,
            name,
            resources: resources.into_iter().collect(),
            assigned_accounts: BTreeSet::new(),
        })
    }

    /// The ACL identifier.
    #[must_use]
    pub fn id(&self) -> AclId {
        self.id
    }

    /// The ACL name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The granted resources.
    #[must_use]
    pub fn resources(&self) -> &BTreeSet<AclResource> {
        &self.resources
    }

    /// Replace the granted resources.
    pub fn set_resources(&mut self, resources: impl IntoIterator<Item = AclResource>) {
        self.resources = resources.into_iter().collect();
    }

    /// Assign the ACL to an account.
    pub fn assign(&mut self, account: UserId) {
        self.assigned_accounts.insert(account);
    }

    /// Unassign the ACL from an account.
    pub fn unassign(&mut self, account: UserId) -> bool {
        self.assigned_accounts.remove(&account)
    }

    /// Whether the ACL is assigned to an account.
    #[must_use]
    pub fn is_assigned_to(&self, account: UserId) -> bool {
        self.assigned_accounts.contains(&account)
    }

    /// Whether the ACL grants a resource.
    #[must_use]
    pub fn grants(&self, resource: AclResource) -> bool {
        self.resources.contains(&resource)
    }

    /// Authorize an administrative operation.
    ///
    /// The root administrator bypasses ACLs; any other administrator needs the
    /// resource granted.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the resource is not granted.
    pub fn authorize(&self, resource: AclResource, actor_is_root: bool) -> Result<(), DomainError> {
        if actor_is_root || self.grants(resource) {
            return Ok(());
        }

        Err(DomainError::Forbidden)
    }

    /// Refuse deleting the ACL while assigned to an account.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when assigned.
    pub fn ensure_deletable(&self) -> Result<(), DomainError> {
        if !self.assigned_accounts.is_empty() {
            return Err(DomainError::conflict("the acl is assigned to an account"));
        }

        Ok(())
    }

    /// Rename the ACL.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn rename(&mut self, name: String) -> Result<(), DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        self.name = name;
        Ok(())
    }
}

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
    revoked: bool,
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

    /// Whether the pair is revoked.
    #[must_use]
    pub fn is_revoked(&self) -> bool {
        self.revoked
    }

    /// Set the memo.
    pub fn set_memo(&mut self, memo: String) {
        self.memo = memo;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acl_grants_only_its_resources() {
        let acl = AdminAcl::new(
            AclId::new(),
            "media-admin".to_owned(),
            [AclResource::Servers, AclResource::Monitoring],
        )
        .expect("valid acl");

        assert!(acl.grants(AclResource::Servers));
        assert!(acl.grants(AclResource::Monitoring));
        assert!(!acl.grants(AclResource::Media));
        acl.authorize(AclResource::Servers, false).expect("granted");
        assert_eq!(
            acl.authorize(AclResource::Media, false),
            Err(DomainError::Forbidden)
        );
    }

    #[test]
    fn root_admin_bypasses_acl() {
        let acl = AdminAcl::new(AclId::new(), "empty".to_owned(), []).expect("valid acl");
        acl.authorize(AclResource::Media, true)
            .expect("root bypasses");
    }

    #[test]
    fn assigned_acl_cannot_be_deleted() {
        let mut acl =
            AdminAcl::new(AclId::new(), "ops".to_owned(), [AclResource::Nodes]).expect("valid acl");
        let account = UserId::new();
        acl.ensure_deletable().expect("unassigned");
        acl.assign(account);
        assert!(acl.is_assigned_to(account));
        let error = acl.ensure_deletable().expect_err("assigned");
        assert!(matches!(error, DomainError::Conflict(_)));
        assert!(acl.unassign(account));
    }

    #[test]
    fn resources_round_trip() {
        for resource in AclResource::all() {
            assert_eq!(
                AclResource::from_str(resource.as_str()).expect("known"),
                resource
            );
        }
        assert!(AclResource::from_str("billing").is_err());
    }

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
