//! `ApiKeyService`: creation, listing, revocation, and authentication.

use std::collections::BTreeSet;
use std::net::IpAddr;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use domain_access::{Permission, PermissionSet, Role, RoleRepository};
use domain_api_keys::{ApiKey, ApiKeyRepository, KeyOwner};
use domain_audit::{
    Actor, AuditContext, AuditEvent, AuditOutcome, AuditSink, AuditSubject, SubjectType,
};
use domain_organizations::{MemberRole, OrganizationRepository};
use domain_users::UserRepository;
use jiff::Timestamp;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ApiKeyId, RoleId, UserId};
use serde_json::json;

use crate::error::AuthError;
use crate::hasher::SecretHasher;

/// The visible prefix every secret carries.
pub const SECRET_PREFIX: &str = "leaf_";
/// Random bytes behind every secret.
pub const SECRET_BYTES: usize = 32;
/// Leading characters of a secret that identify the stored key.
pub const PREFIX_LEN: usize = 8;

/// A key as reads present it: every field except the stored secret hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiKeyMetadata {
    /// The key identifier.
    pub id: ApiKeyId,
    /// The owner.
    pub owner: KeyOwner,
    /// Who created the key.
    pub created_by: UserId,
    /// The operator-facing name.
    pub name: String,
    /// The visible prefix.
    pub prefix: String,
    /// The permission scope.
    pub scope: BTreeSet<Permission>,
    /// The expiry, when one is set.
    pub expires_at: Option<Timestamp>,
    /// The IP allowlist; empty means any address.
    pub allowed_ips: Vec<String>,
    /// When the key last authenticated a request.
    pub last_used_at: Option<Timestamp>,
    /// When the key was revoked.
    pub revoked_at: Option<Timestamp>,
    /// When the key was created.
    pub created_at: Timestamp,
}

impl From<&ApiKey> for ApiKeyMetadata {
    fn from(key: &ApiKey) -> Self {
        Self {
            id: key.id(),
            owner: key.owner(),
            created_by: key.created_by(),
            name: key.name().to_string(),
            prefix: key.prefix().to_string(),
            scope: key.scope().clone(),
            expires_at: key.expires_at(),
            allowed_ips: key.allowed_ips().to_vec(),
            last_used_at: key.last_used_at(),
            revoked_at: key.revoked_at(),
            created_at: key.created_at(),
        }
    }
}

/// A key that just authenticated a bearer request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthenticatedKey {
    /// The (touched) key record.
    pub key: ApiKey,
    /// The owner the request runs as.
    pub owner: KeyOwner,
    /// The key scope intersected with the owner's current permissions.
    pub effective_scope: PermissionSet,
}

/// API-key creation, management, and bearer authentication.
#[derive(Clone)]
pub struct ApiKeyService {
    keys: Arc<dyn ApiKeyRepository>,
    users: Arc<dyn UserRepository>,
    roles: Arc<dyn RoleRepository>,
    organizations: Arc<dyn OrganizationRepository>,
    clock: Arc<dyn Clock>,
    hasher: Arc<dyn SecretHasher>,
    audit: Arc<dyn AuditSink>,
}

impl ApiKeyService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        keys: Arc<dyn ApiKeyRepository>,
        users: Arc<dyn UserRepository>,
        roles: Arc<dyn RoleRepository>,
        organizations: Arc<dyn OrganizationRepository>,
        clock: Arc<dyn Clock>,
        hasher: Arc<dyn SecretHasher>,
        audit: Arc<dyn AuditSink>,
    ) -> Self {
        Self {
            keys,
            users,
            roles,
            organizations,
            clock,
            hasher,
            audit,
        }
    }

    /// Create a key for `owner`, returning it with its one-time secret.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when `actor` lacks a granted
    /// permission, is not an owner/admin of an organization owner, or creates
    /// a personal key for someone else without `ApiKeyCreate`;
    /// [`DomainError::Validation`] for a blank name, a malformed allowlist
    /// entry, or a past expiry; [`DomainError::NotFound`] when the actor or a
    /// user owner does not exist.
    pub async fn create(
        &self,
        actor: impl Into<AuditContext>,
        owner: KeyOwner,
        name: impl Into<String>,
        scope: BTreeSet<Permission>,
        expires_at: Option<Timestamp>,
        allowed_ips: Vec<String>,
    ) -> Result<(ApiKey, String), DomainError> {
        let context: AuditContext = actor.into();
        let actor_id = context.user_id().ok_or(DomainError::Forbidden)?;
        let now = self.clock.now();
        if expires_at.is_some_and(|expiry| expiry <= now) {
            return Err(DomainError::validation(
                "expires_at",
                "must be in the future",
            ));
        }
        self.require_user(actor_id).await?;
        let actor_permissions = self.permissions_of(actor_id).await?;
        if scope
            .iter()
            .any(|permission| !actor_permissions.allows(*permission))
        {
            return Err(DomainError::Forbidden);
        }
        match owner {
            KeyOwner::User(owner_id) => {
                self.require_user(owner_id).await?;
                if owner_id != actor_id && !actor_permissions.allows(Permission::ApiKeyCreate) {
                    return Err(DomainError::Forbidden);
                }
            }
            KeyOwner::Organization(organization_id) => {
                if !self
                    .is_organization_manager(organization_id, actor_id)
                    .await?
                {
                    return Err(DomainError::Forbidden);
                }
            }
        }

        let secret = generate_secret();
        let prefix: String = secret.chars().take(PREFIX_LEN).collect();
        let key = ApiKey::new(
            ApiKeyId::new(),
            owner,
            actor_id,
            name,
            prefix,
            self.hasher.hash(&secret),
            scope,
            expires_at,
            allowed_ips,
            now,
        )?;
        self.keys.create(&key).await?;
        let event = match owner {
            KeyOwner::Organization(_) => AuditEvent::OrganizationApiKeyCreated,
            KeyOwner::User(_) => AuditEvent::UserApiKeyCreated,
        };
        let mut draft = context
            .draft(event, now)
            .with_outcome(AuditOutcome::Success);
        match owner {
            KeyOwner::Organization(organization_id) => {
                draft = draft
                    .with_organization(organization_id)
                    .with_subject(AuditSubject::organization(organization_id, None));
            }
            KeyOwner::User(owner_id) => {
                draft = draft.with_subject(AuditSubject::user(owner_id, None));
            }
        }
        let draft = draft
            .with_subject(AuditSubject::new(
                SubjectType::ApiKey,
                key.id().to_string(),
                Some(key.name().to_owned()),
            )?)
            .with_properties(json!({
                "name": key.name(),
                "prefix": key.prefix(),
                "owner_kind": owner.kind(),
                "owner_id": owner.id_text(),
                "scope": key.scope().iter().map(|permission| permission.as_str()).collect::<Vec<_>>(),
                "allowed_ips": key.allowed_ips(),
                "expires_at": key.expires_at().map(|expiry| expiry.to_string()),
            }));
        self.audit.append(&draft).await?;
        Ok((key, secret))
    }

    /// Every key owned by `owner`, as metadata without the secret or its hash.
    ///
    /// # Errors
    ///
    /// Propagates a storage failure from the repository.
    pub async fn list(&self, owner: KeyOwner) -> Result<Vec<ApiKeyMetadata>, DomainError> {
        let keys = self.keys.list_by_owner(owner).await?;
        Ok(keys.iter().map(ApiKeyMetadata::from).collect())
    }

    /// Every key, for the admin view. Requires `ApiKeyList`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] without the permission.
    pub async fn list_all(&self, actor: UserId) -> Result<Vec<ApiKeyMetadata>, DomainError> {
        let actor_permissions = self.permissions_of(actor).await?;
        if !actor_permissions.allows(Permission::ApiKeyList) {
            return Err(DomainError::Forbidden);
        }
        let keys = self.keys.list().await?;
        Ok(keys.iter().map(ApiKeyMetadata::from).collect())
    }

    /// Revoke a key: by its personal owner, by an organization owner/admin,
    /// or by anyone holding `ApiKeyDelete`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown key and
    /// [`DomainError::Forbidden`] when `actor` may not manage it.
    pub async fn revoke(
        &self,
        actor: impl Into<AuditContext>,
        id: ApiKeyId,
    ) -> Result<ApiKey, DomainError> {
        let context: AuditContext = actor.into();
        let actor_id = context.user_id().ok_or(DomainError::Forbidden)?;
        let mut key = self
            .keys
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("api key"))?;
        let actor_permissions = self.permissions_of(actor_id).await?;
        let allowed = actor_permissions.allows(Permission::ApiKeyDelete)
            || match key.owner() {
                KeyOwner::User(owner_id) => owner_id == actor_id,
                KeyOwner::Organization(organization_id) => {
                    self.is_organization_manager(organization_id, actor_id)
                        .await?
                }
            };
        if !allowed {
            return Err(DomainError::Forbidden);
        }
        let now = self.clock.now();
        key.revoke(now);
        self.keys.update(&key).await?;
        let event = match key.owner() {
            KeyOwner::Organization(_) => AuditEvent::OrganizationApiKeyRevoked,
            KeyOwner::User(_) => AuditEvent::UserApiKeyRevoked,
        };
        let mut draft = context
            .draft(event, now)
            .with_outcome(AuditOutcome::Success);
        match key.owner() {
            KeyOwner::Organization(organization_id) => {
                draft = draft
                    .with_organization(organization_id)
                    .with_subject(AuditSubject::organization(organization_id, None));
            }
            KeyOwner::User(owner_id) => {
                draft = draft.with_subject(AuditSubject::user(owner_id, None));
            }
        }
        let draft = draft
            .with_subject(AuditSubject::new(
                SubjectType::ApiKey,
                key.id().to_string(),
                Some(key.name().to_owned()),
            )?)
            .with_properties(json!({
                "name": key.name(),
                "prefix": key.prefix(),
                "owner_kind": key.owner().kind(),
                "owner_id": key.owner().id_text(),
                "revoked_at": now.to_string(),
            }));
        self.audit.append(&draft).await?;
        Ok(key)
    }

    /// Authenticate a bearer secret at the clock's current instant.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::Unauthenticated`] for a malformed, unknown,
    /// revoked, or expired secret, [`AuthError::Forbidden`] when the address
    /// is outside the key's allowlist, and [`AuthError::Store`] when a
    /// backing store fails.
    pub async fn authenticate(
        &self,
        secret: &str,
        ip: IpAddr,
    ) -> Result<AuthenticatedKey, AuthError> {
        self.authenticate_at(secret, self.clock.now(), ip).await
    }

    /// Authenticate a bearer secret as of `now`, touching its last-used time.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::Unauthenticated`] for a malformed, unknown,
    /// revoked, or expired secret, [`AuthError::Forbidden`] when the address
    /// is outside the key's allowlist, and [`AuthError::Store`] when a
    /// backing store fails.
    pub async fn authenticate_at(
        &self,
        secret: &str,
        now: Timestamp,
        ip: IpAddr,
    ) -> Result<AuthenticatedKey, AuthError> {
        if !secret.starts_with(SECRET_PREFIX) {
            return Err(AuthError::Unauthenticated);
        }
        let Some(prefix) = secret.get(..PREFIX_LEN) else {
            return Err(AuthError::Unauthenticated);
        };
        let Some(mut key) = self.keys.find_by_prefix(prefix).await? else {
            return Err(AuthError::Unauthenticated);
        };
        if !self.hasher.verify(secret, key.secret_hash()) {
            return Err(AuthError::Unauthenticated);
        }
        if key.is_revoked() || key.is_expired(now) {
            return Err(AuthError::Unauthenticated);
        }
        if !key.allows_ip(ip) {
            let acting_user = match key.owner() {
                KeyOwner::User(owner_id) => owner_id,
                KeyOwner::Organization(_) => key.created_by(),
            };
            let context = AuditContext::from_actor(Actor::user_with_token(
                acting_user,
                key.name(),
                None,
                key.id(),
            ))
            .with_client(Some(ip.to_string()), None);
            let mut draft = context
                .draft(AuditEvent::ApiAllowlistDenied, now)
                .with_outcome(AuditOutcome::Denied);
            match key.owner() {
                KeyOwner::Organization(organization_id) => {
                    draft = draft
                        .with_organization(organization_id)
                        .with_subject(AuditSubject::organization(organization_id, None));
                }
                KeyOwner::User(owner_id) => {
                    draft = draft.with_subject(AuditSubject::user(owner_id, None));
                }
            }
            let draft = draft
                .with_subject(AuditSubject::new(
                    SubjectType::ApiKey,
                    key.id().to_string(),
                    Some(key.name().to_owned()),
                )?)
                .with_properties(json!({
                    "ip": ip.to_string(),
                    "owner_kind": key.owner().kind(),
                    "owner_id": key.owner().id_text(),
                }));
            self.audit.append(&draft).await?;
            return Err(AuthError::Forbidden);
        }

        // A personal key is bounded by its owner; an organization key by
        // the user who created it, per the organization-key contract.
        let bounding_user = match key.owner() {
            KeyOwner::User(owner_id) => owner_id,
            KeyOwner::Organization(_) => key.created_by(),
        };
        let owner_permissions = self.permissions_of(bounding_user).await?;
        let effective_scope = intersect(key.scope(), &owner_permissions);
        let owner = key.owner();
        key.touch(now);
        self.keys.update(&key).await?;
        Ok(AuthenticatedKey {
            key,
            owner,
            effective_scope,
        })
    }

    /// The union of a user's roles, as one permission set.
    async fn permissions_of(&self, user: UserId) -> Result<PermissionSet, DomainError> {
        let roles = self.roles.roles_of(user).await?;
        Ok(PermissionSet::from_roles(&roles))
    }

    /// Whether `user` exists, refusing to act for an unknown account.
    async fn require_user(&self, user: UserId) -> Result<(), DomainError> {
        match self.users.find_by_id(user).await? {
            Some(_) => Ok(()),
            None => Err(DomainError::not_found("user")),
        }
    }

    /// Whether `user` is an owner or admin of the organization.
    async fn is_organization_manager(
        &self,
        organization_id: leaf_kernel::id::OrganizationId,
        user: UserId,
    ) -> Result<bool, DomainError> {
        let membership = self
            .organizations
            .find_member(organization_id, user)
            .await?;
        Ok(matches!(
            membership.map(|member| member.role()),
            Some(MemberRole::Owner | MemberRole::Admin)
        ))
    }
}

/// A fresh secret: the prefix plus 32 random bytes, base64url without padding.
fn generate_secret() -> String {
    let bytes: [u8; SECRET_BYTES] = rand::random();
    format!("{SECRET_PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes))
}

/// Intersect a key scope with an owner's current permissions.
///
/// The intersection is carried by a synthetic role so `PermissionSet`
/// semantics (including the Root Admin bypass when the scope itself holds
/// that grant) apply unchanged. The role name is a constant and non-blank,
/// so construction cannot fail; the empty fallback denies rather than grants.
fn intersect(scope: &BTreeSet<Permission>, allowed: &PermissionSet) -> PermissionSet {
    let kept: BTreeSet<Permission> = scope
        .iter()
        .copied()
        .filter(|permission| allowed.allows(*permission))
        .collect();
    Role::new(RoleId::new(), "api-key-effective-scope", kept, None).map_or_else(
        |_| PermissionSet::empty(),
        |role| PermissionSet::from_roles(&[role]),
    )
}
