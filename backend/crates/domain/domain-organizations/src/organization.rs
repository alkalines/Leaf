//! An organization, its members, and its invitations.

use std::fmt;
use std::str::FromStr;

use jiff::Timestamp;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{InvitationId, OrganizationId, UserId};
use serde::{Deserialize, Serialize};

/// The role a member holds inside an organization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MemberRole {
    /// Full control over the organization, its members and its settings.
    Owner,
    /// Manages members and resources.
    Admin,
    /// Acts only on resources the organization grants.
    Member,
}

impl MemberRole {
    /// The wire form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Admin => "admin",
            Self::Member => "member",
        }
    }

    /// Whether this role may grant `other`.
    ///
    /// A member cannot grant a role above their own: only an owner grants an
    /// owner, and an admin grants admin or member.
    #[must_use]
    pub fn may_grant(self, other: Self) -> bool {
        self.rank() >= other.rank()
    }

    fn rank(self) -> u8 {
        match self {
            Self::Owner => 2,
            Self::Admin => 1,
            Self::Member => 0,
        }
    }
}

impl FromStr for MemberRole {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text.trim() {
            "owner" => Ok(Self::Owner),
            "admin" => Ok(Self::Admin),
            "member" => Ok(Self::Member),
            other => Err(DomainError::validation(
                "role",
                format!("unknown organization role `{other}`"),
            )),
        }
    }
}

impl fmt::Display for MemberRole {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// An organization that owns servers and volumes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Organization {
    id: OrganizationId,
    slug: String,
    name: String,
    logo: Option<String>,
}

impl Organization {
    /// Build an organization with a canonical lowercase slug.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank name or a malformed
    /// slug.
    pub fn new(
        id: OrganizationId,
        slug: impl Into<String>,
        name: impl Into<String>,
        logo: Option<String>,
    ) -> Result<Self, DomainError> {
        let slug = slug.into().trim().to_lowercase();
        validate_slug(&slug)?;

        let name = name.into();
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }

        Ok(Self {
            id,
            slug,
            name,
            logo,
        })
    }

    /// The organization identifier.
    #[must_use]
    pub fn id(&self) -> OrganizationId {
        self.id
    }

    /// The canonical slug.
    #[must_use]
    pub fn slug(&self) -> &str {
        &self.slug
    }

    /// The display name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The logo URL or asset id, when set.
    #[must_use]
    pub fn logo(&self) -> Option<&str> {
        self.logo.as_deref()
    }

    /// Rename the organization.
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

    /// Change the slug.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a malformed slug.
    pub fn set_slug(&mut self, slug: impl Into<String>) -> Result<(), DomainError> {
        let slug = slug.into().trim().to_lowercase();
        validate_slug(&slug)?;
        self.slug = slug;
        Ok(())
    }

    /// Set or clear the logo.
    pub fn set_logo(&mut self, logo: Option<String>) {
        self.logo = logo;
    }
}

fn validate_slug(slug: &str) -> Result<(), DomainError> {
    if slug.is_empty() {
        return Err(DomainError::validation("slug", "blank"));
    }

    if !slug
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err(DomainError::validation(
            "slug",
            "only lowercase letters, digits and hyphens",
        ));
    }

    Ok(())
}

/// A user's membership in an organization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Membership {
    organization_id: OrganizationId,
    user_id: UserId,
    role: MemberRole,
    joined_at: Timestamp,
}

impl Membership {
    /// Build a membership.
    #[must_use]
    pub fn new(
        organization_id: OrganizationId,
        user_id: UserId,
        role: MemberRole,
        joined_at: Timestamp,
    ) -> Self {
        Self {
            organization_id,
            user_id,
            role,
            joined_at,
        }
    }

    /// The organization.
    #[must_use]
    pub fn organization_id(&self) -> OrganizationId {
        self.organization_id
    }

    /// The member.
    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }

    /// The member's role.
    #[must_use]
    pub fn role(&self) -> MemberRole {
        self.role
    }

    /// When the member joined.
    #[must_use]
    pub fn joined_at(&self) -> Timestamp {
        self.joined_at
    }

    /// Change the member's role, refusing a grant above the actor's role.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when `actor` cannot grant `role`.
    pub fn set_role(&mut self, actor: MemberRole, role: MemberRole) -> Result<(), DomainError> {
        if !actor.may_grant(role) {
            return Err(DomainError::Forbidden);
        }

        self.role = role;
        Ok(())
    }
}

/// A pending invitation to join an organization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invitation {
    id: InvitationId,
    organization_id: OrganizationId,
    email: String,
    role: MemberRole,
    invited_by: UserId,
    expires_at: Timestamp,
    accepted_at: Option<Timestamp>,
    rejected_at: Option<Timestamp>,
}

impl Invitation {
    /// Build a pending invitation.
    #[must_use]
    pub fn new(
        id: InvitationId,
        organization_id: OrganizationId,
        email: impl Into<String>,
        role: MemberRole,
        invited_by: UserId,
        expires_at: Timestamp,
    ) -> Self {
        Self {
            id,
            organization_id,
            email: email.into(),
            role,
            invited_by,
            expires_at,
            accepted_at: None,
            rejected_at: None,
        }
    }

    /// The invitation identifier.
    #[must_use]
    pub fn id(&self) -> InvitationId {
        self.id
    }

    /// The organization.
    #[must_use]
    pub fn organization_id(&self) -> OrganizationId {
        self.organization_id
    }

    /// The invited address.
    #[must_use]
    pub fn email(&self) -> &str {
        &self.email
    }

    /// The role offered.
    #[must_use]
    pub fn role(&self) -> MemberRole {
        self.role
    }

    /// Who sent the invitation.
    #[must_use]
    pub fn invited_by(&self) -> UserId {
        self.invited_by
    }

    /// When the invitation expires.
    #[must_use]
    pub fn expires_at(&self) -> Timestamp {
        self.expires_at
    }

    /// Whether the invitation was accepted.
    #[must_use]
    pub fn is_accepted(&self) -> bool {
        self.accepted_at.is_some()
    }

    /// Whether the invitation was rejected.
    #[must_use]
    pub fn is_rejected(&self) -> bool {
        self.rejected_at.is_some()
    }

    /// Whether the invitation is pending at `now`.
    #[must_use]
    pub fn is_pending(&self, now: Timestamp) -> bool {
        self.accepted_at.is_none() && self.rejected_at.is_none() && now < self.expires_at
    }

    /// Accept the invitation.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the invitation is expired or no
    /// longer pending.
    pub fn accept(&mut self, now: Timestamp) -> Result<(), DomainError> {
        if !self.is_pending(now) {
            return Err(DomainError::conflict("invitation is expired or closed"));
        }

        self.accepted_at = Some(now);
        Ok(())
    }

    /// Reject the invitation.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the invitation is expired or no
    /// longer pending.
    pub fn reject(&mut self, now: Timestamp) -> Result<(), DomainError> {
        if !self.is_pending(now) {
            return Err(DomainError::conflict("invitation is expired or closed"));
        }

        self.rejected_at = Some(now);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().expect("valid instant")
    }

    #[test]
    fn a_slug_is_stored_lowercase() {
        let organization =
            Organization::new(OrganizationId::new(), "  Acme-Corp ", "Acme", None).expect("valid");
        assert_eq!(organization.slug(), "acme-corp");
    }

    #[test]
    fn a_malformed_slug_is_rejected() {
        assert!(Organization::new(OrganizationId::new(), "bad slug!", "Acme", None).is_err());
    }

    #[test]
    fn a_member_cannot_grant_the_owner_role() {
        assert!(!MemberRole::Member.may_grant(MemberRole::Owner));
        assert!(MemberRole::Owner.may_grant(MemberRole::Owner));
        assert!(MemberRole::Admin.may_grant(MemberRole::Member));
    }

    #[test]
    fn an_expired_invitation_cannot_be_accepted() {
        let mut invitation = Invitation::new(
            InvitationId::new(),
            OrganizationId::new(),
            "member@example.com",
            MemberRole::Member,
            UserId::new(),
            at("2026-12-15T10:00:00Z"),
        );

        let error = invitation
            .accept(at("2026-12-15T10:00:01Z"))
            .expect_err("expired");
        assert!(matches!(error, DomainError::Conflict(_)), "{error}");
    }
}
