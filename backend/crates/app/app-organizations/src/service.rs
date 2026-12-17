//! `OrganizationService`: what a member may do inside an organization.

use std::sync::Arc;

use async_trait::async_trait;
use domain_organizations::{
    Invitation, MemberRole, Membership, Organization, OrganizationRepository,
};
use domain_users::{Email, UserRepository};
use jiff::SignedDuration;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{InvitationId, OrganizationId, UserId};

/// How long an invitation stays acceptable.
const INVITATION_TTL: SignedDuration = SignedDuration::from_secs(7 * 24 * 60 * 60);

/// Whether an organization still owns resources, checked before deletion.
///
/// The composition root backs this with the server (and volume) repositories,
/// so the service never needs to know how resources are stored.
#[async_trait]
pub trait OrganizationResources: Send + Sync {
    /// Whether the organization owns at least one server.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    async fn owns_servers(&self, organization_id: OrganizationId) -> Result<bool, DomainError>;
}

/// Where each user's active-organization choice persists.
///
/// The choice scopes resource creation and listing in the interface and must
/// survive across sessions, so the production adapter is database-backed.
#[async_trait]
pub trait ActiveOrganizationStore: Send + Sync {
    /// The user's active organization, when one was chosen.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    async fn get_active(&self, user_id: UserId) -> Result<Option<OrganizationId>, DomainError>;

    /// Store the user's active organization, or clear the choice with None.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    async fn set_active(
        &self,
        user_id: UserId,
        organization_id: Option<OrganizationId>,
    ) -> Result<(), DomainError>;
}

/// Organization use cases: lifecycle, members, invitations, and the active
/// organization preference.
pub struct OrganizationService {
    organizations: Arc<dyn OrganizationRepository>,
    users: Arc<dyn UserRepository>,
    clock: Arc<dyn Clock>,
    resources: Arc<dyn OrganizationResources>,
    active: Arc<dyn ActiveOrganizationStore>,
}

impl OrganizationService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        organizations: Arc<dyn OrganizationRepository>,
        users: Arc<dyn UserRepository>,
        clock: Arc<dyn Clock>,
        resources: Arc<dyn OrganizationResources>,
        active: Arc<dyn ActiveOrganizationStore>,
    ) -> Self {
        Self {
            organizations,
            users,
            clock,
            resources,
            active,
        }
    }

    /// Create an organization with creator as its owner.
    ///
    /// # Errors
    ///
    /// Returns Conflict when the slug is already in use and Validation for a
    /// blank name or a malformed slug.
    pub async fn create(
        &self,
        creator: UserId,
        slug: &str,
        name: &str,
        logo: Option<String>,
    ) -> Result<Organization, DomainError> {
        let organization = Organization::new(OrganizationId::new(), slug, name, logo)?;
        self.organizations.create(&organization).await?;

        let membership = Membership::new(
            organization.id(),
            creator,
            MemberRole::Owner,
            self.clock.now(),
        );
        if let Err(error) = self.organizations.add_member(&membership).await {
            // Do not leave an ownerless organization behind.
            let _ = self.organizations.delete(organization.id()).await;
            return Err(error);
        }

        Ok(organization)
    }

    /// Read one organization.
    ///
    /// # Errors
    ///
    /// Returns `NotFound` when it does not exist.
    pub async fn get(&self, id: OrganizationId) -> Result<Organization, DomainError> {
        self.require_organization(id).await
    }

    /// Every organization, for administration.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list(&self) -> Result<Vec<Organization>, DomainError> {
        self.organizations.list().await
    }

    /// The organizations a user belongs to.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn organizations_of_user(
        &self,
        user_id: UserId,
    ) -> Result<Vec<Organization>, DomainError> {
        let memberships = self.organizations.memberships_of_user(user_id).await?;
        let mut organizations = Vec::with_capacity(memberships.len());
        for membership in memberships {
            if let Some(organization) = self
                .organizations
                .find_by_id(membership.organization_id())
                .await?
            {
                organizations.push(organization);
            }
        }
        Ok(organizations)
    }

    /// The user's memberships across organizations, with their roles.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn memberships_of_user(
        &self,
        user_id: UserId,
    ) -> Result<Vec<Membership>, DomainError> {
        self.organizations.memberships_of_user(user_id).await
    }

    /// Replace an organization's name, slug, and logo.
    ///
    /// # Errors
    ///
    /// Returns `NotFound` when it does not exist and `Conflict` when the slug
    /// belongs to another organization.
    pub async fn update(&self, organization: &Organization) -> Result<(), DomainError> {
        self.require_organization(organization.id()).await?;
        self.organizations.update(organization).await
    }

    /// Delete an organization and its memberships and invitations.
    ///
    /// # Errors
    ///
    /// Returns `Conflict` while the organization still owns servers, and
    /// `NotFound` when it does not exist.
    pub async fn delete(&self, id: OrganizationId) -> Result<(), DomainError> {
        self.require_organization(id).await?;
        if self.resources.owns_servers(id).await? {
            return Err(DomainError::conflict("organization still owns servers"));
        }
        self.organizations.delete(id).await
    }

    /// The members of an organization, as seen by a fellow member.
    ///
    /// # Errors
    ///
    /// Returns Forbidden when the actor is not a member.
    pub async fn list_members(
        &self,
        actor: UserId,
        organization_id: OrganizationId,
    ) -> Result<Vec<Membership>, DomainError> {
        self.require_organization(organization_id).await?;
        self.actor_role(organization_id, actor).await?;
        self.organizations.list_members(organization_id).await
    }

    /// Add a member with a role the actor may grant.
    ///
    /// # Errors
    ///
    /// Returns Forbidden when the actor is not an owner or admin, or cannot
    /// grant the role, and Conflict when the user is already a member.
    pub async fn add_member(
        &self,
        actor: UserId,
        organization_id: OrganizationId,
        target: UserId,
        role: MemberRole,
    ) -> Result<(), DomainError> {
        self.require_organization(organization_id).await?;
        self.require_manager(organization_id, actor, role).await?;
        let membership = Membership::new(organization_id, target, role, self.clock.now());
        self.organizations.add_member(&membership).await
    }

    /// Change a member's role to one the actor may grant.
    ///
    /// # Errors
    ///
    /// Returns `Forbidden` when the actor cannot grant the role — a member
    /// cannot escalate anyone, themselves included — and `NotFound` when the
    /// target is not a member.
    pub async fn update_member_role(
        &self,
        actor: UserId,
        organization_id: OrganizationId,
        target: UserId,
        role: MemberRole,
    ) -> Result<(), DomainError> {
        self.require_organization(organization_id).await?;
        let actor_role = self.require_manager(organization_id, actor, role).await?;
        let mut membership = self
            .organizations
            .find_member(organization_id, target)
            .await?
            .ok_or_else(|| DomainError::not_found("member"))?;
        membership.set_role(actor_role, role)?;
        self.organizations.update_member(&membership).await
    }

    /// Remove a member, who then loses access to the organization.
    ///
    /// # Errors
    ///
    /// Returns `Forbidden` when the actor manages members but cannot act on
    /// the target's role, and `NotFound` when the target is not a member.
    pub async fn remove_member(
        &self,
        actor: UserId,
        organization_id: OrganizationId,
        target: UserId,
    ) -> Result<(), DomainError> {
        self.require_organization(organization_id).await?;
        let target_membership = self
            .organizations
            .find_member(organization_id, target)
            .await?
            .ok_or_else(|| DomainError::not_found("member"))?;
        let actor_role = self.actor_role(organization_id, actor).await?;
        if !is_manager(actor_role) || !actor_role.may_grant(target_membership.role()) {
            return Err(DomainError::Forbidden);
        }
        let removed = self
            .organizations
            .remove_member(organization_id, target)
            .await?;
        if removed {
            Ok(())
        } else {
            Err(DomainError::not_found("member"))
        }
    }

    /// Invite an email address to join with a role the actor may grant.
    ///
    /// # Errors
    ///
    /// Returns Conflict when the address already belongs to a member or
    /// already has a pending invitation, and Forbidden when the actor
    /// cannot grant the role.
    pub async fn invite(
        &self,
        actor: UserId,
        organization_id: OrganizationId,
        email: &Email,
        role: MemberRole,
    ) -> Result<Invitation, DomainError> {
        self.require_organization(organization_id).await?;
        self.require_manager(organization_id, actor, role).await?;
        let now = self.clock.now();

        if let Some(user) = self.users.find_by_email(email).await? {
            let existing = self
                .organizations
                .find_member(organization_id, user.id())
                .await?;
            if existing.is_some() {
                return Err(DomainError::conflict("user is already a member"));
            }
        }

        let pending = self
            .organizations
            .invitations_for_email(email.as_str())
            .await?;
        let duplicate = pending.iter().any(|invitation| {
            invitation.organization_id() == organization_id && invitation.is_pending(now)
        });
        if duplicate {
            return Err(DomainError::conflict("invitation already pending"));
        }

        let invitation = Invitation::new(
            InvitationId::new(),
            organization_id,
            email.as_str(),
            role,
            actor,
            now + INVITATION_TTL,
        );
        self.organizations.create_invitation(&invitation).await?;
        Ok(invitation)
    }

    /// Accept an invitation, joining with the invited role.
    ///
    /// # Errors
    ///
    /// Returns `Forbidden` when email is not the invited address, `Conflict`
    /// when the invitation is expired or closed or the user is already a
    /// member, and `NotFound` when the invitation does not exist.
    pub async fn accept_invitation(
        &self,
        user_id: UserId,
        email: &Email,
        invitation_id: InvitationId,
    ) -> Result<Membership, DomainError> {
        let mut invitation = self.require_invitation(invitation_id).await?;
        require_invited_address(&invitation, email)?;
        let now = self.clock.now();
        invitation.accept(now)?;

        let existing = self
            .organizations
            .find_member(invitation.organization_id(), user_id)
            .await?;
        if existing.is_some() {
            return Err(DomainError::conflict("user is already a member"));
        }

        let membership = Membership::new(
            invitation.organization_id(),
            user_id,
            invitation.role(),
            now,
        );
        self.organizations.add_member(&membership).await?;
        self.organizations.update_invitation(&invitation).await?;
        Ok(membership)
    }

    /// Reject an invitation.
    ///
    /// # Errors
    ///
    /// Returns `Forbidden` when email is not the invited address, `Conflict`
    /// when the invitation is expired or closed, and `NotFound` when the
    /// invitation does not exist.
    pub async fn reject_invitation(
        &self,
        user_id: UserId,
        email: &Email,
        invitation_id: InvitationId,
    ) -> Result<(), DomainError> {
        let _ = user_id;
        let mut invitation = self.require_invitation(invitation_id).await?;
        require_invited_address(&invitation, email)?;
        invitation.reject(self.clock.now())?;
        self.organizations.update_invitation(&invitation).await
    }

    /// The pending invitations addressed to an email address.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn invitations_for_email(
        &self,
        email: &Email,
    ) -> Result<Vec<Invitation>, DomainError> {
        let now = self.clock.now();
        let invitations = self
            .organizations
            .invitations_for_email(email.as_str())
            .await?;
        Ok(invitations
            .into_iter()
            .filter(|invitation| invitation.is_pending(now))
            .collect())
    }

    /// Every invitation of an organization, as seen by a fellow member.
    ///
    /// # Errors
    ///
    /// Returns Forbidden when the actor is not a member.
    pub async fn list_invitations(
        &self,
        actor: UserId,
        organization_id: OrganizationId,
    ) -> Result<Vec<Invitation>, DomainError> {
        self.require_organization(organization_id).await?;
        self.actor_role(organization_id, actor).await?;
        self.organizations.list_invitations(organization_id).await
    }

    /// Select the organization that scopes the user's new resources.
    ///
    /// # Errors
    ///
    /// Returns Forbidden when the user is not a member.
    pub async fn set_active_organization(
        &self,
        user_id: UserId,
        organization_id: OrganizationId,
    ) -> Result<(), DomainError> {
        let membership = self
            .organizations
            .find_member(organization_id, user_id)
            .await?;
        if membership.is_none() {
            return Err(DomainError::Forbidden);
        }
        self.active.set_active(user_id, Some(organization_id)).await
    }

    /// The user's persisted active organization, when still a member of it.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn active_organization(
        &self,
        user_id: UserId,
    ) -> Result<Option<OrganizationId>, DomainError> {
        let Some(organization_id) = self.active.get_active(user_id).await? else {
            return Ok(None);
        };
        let membership = self
            .organizations
            .find_member(organization_id, user_id)
            .await?;
        if membership.is_none() {
            // The choice must not outlive the membership it points at.
            self.active.set_active(user_id, None).await?;
            return Ok(None);
        }
        Ok(Some(organization_id))
    }

    /// Clear the user's active organization.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn clear_active_organization(&self, user_id: UserId) -> Result<(), DomainError> {
        self.active.set_active(user_id, None).await
    }

    async fn require_organization(&self, id: OrganizationId) -> Result<Organization, DomainError> {
        self.organizations
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("organization"))
    }

    async fn require_invitation(&self, id: InvitationId) -> Result<Invitation, DomainError> {
        self.organizations
            .find_invitation(id)
            .await?
            .ok_or_else(|| DomainError::not_found("invitation"))
    }

    /// The actor's role, or Forbidden for a non-member.
    async fn actor_role(
        &self,
        organization_id: OrganizationId,
        actor: UserId,
    ) -> Result<MemberRole, DomainError> {
        let membership = self
            .organizations
            .find_member(organization_id, actor)
            .await?;
        membership
            .map(|membership| membership.role())
            .ok_or(DomainError::Forbidden)
    }

    /// The actor's role when they manage members and may grant role.
    async fn require_manager(
        &self,
        organization_id: OrganizationId,
        actor: UserId,
        role: MemberRole,
    ) -> Result<MemberRole, DomainError> {
        let actor_role = self.actor_role(organization_id, actor).await?;
        if !is_manager(actor_role) || !actor_role.may_grant(role) {
            return Err(DomainError::Forbidden);
        }
        Ok(actor_role)
    }
}

/// Whether the role manages members and resources: owner or admin.
fn is_manager(role: MemberRole) -> bool {
    matches!(role, MemberRole::Owner | MemberRole::Admin)
}

fn require_invited_address(invitation: &Invitation, email: &Email) -> Result<(), DomainError> {
    if invitation.email() != email.as_str() {
        return Err(DomainError::Forbidden);
    }
    Ok(())
}
