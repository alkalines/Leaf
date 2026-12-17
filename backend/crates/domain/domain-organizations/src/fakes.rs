//! In-memory doubles for the ports this crate owns, behind the `fakes` feature.

use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{InvitationId, OrganizationId, UserId};

use crate::organization::{Invitation, Membership, Organization};
use crate::repository::OrganizationRepository;

/// A [`OrganizationRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryOrganizationRepository {
    organizations: Mutex<Vec<Organization>>,
    members: Mutex<Vec<Membership>>,
    invitations: Mutex<Vec<Invitation>>,
}

impl InMemoryOrganizationRepository {
    fn lock_organizations(&self) -> MutexGuard<'_, Vec<Organization>> {
        self.organizations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_members(&self) -> MutexGuard<'_, Vec<Membership>> {
        self.members.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_invitations(&self) -> MutexGuard<'_, Vec<Invitation>> {
        self.invitations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl OrganizationRepository for InMemoryOrganizationRepository {
    async fn create(&self, organization: &Organization) -> Result<(), DomainError> {
        let mut organizations = self.lock_organizations();
        if organizations
            .iter()
            .any(|stored| stored.slug() == organization.slug())
        {
            return Err(DomainError::conflict("slug already in use"));
        }
        organizations.push(organization.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: OrganizationId) -> Result<Option<Organization>, DomainError> {
        Ok(self
            .lock_organizations()
            .iter()
            .find(|organization| organization.id() == id)
            .cloned())
    }

    async fn find_by_slug(&self, slug: &str) -> Result<Option<Organization>, DomainError> {
        Ok(self
            .lock_organizations()
            .iter()
            .find(|organization| organization.slug() == slug)
            .cloned())
    }

    async fn update(&self, organization: &Organization) -> Result<(), DomainError> {
        let mut organizations = self.lock_organizations();
        if organizations
            .iter()
            .any(|stored| stored.id() != organization.id() && stored.slug() == organization.slug())
        {
            return Err(DomainError::conflict("slug already in use"));
        }
        let stored = organizations
            .iter_mut()
            .find(|stored| stored.id() == organization.id())
            .ok_or_else(|| DomainError::not_found("organization"))?;
        *stored = organization.clone();
        Ok(())
    }

    async fn delete(&self, id: OrganizationId) -> Result<(), DomainError> {
        self.lock_organizations().retain(|o| o.id() != id);
        self.lock_members().retain(|m| m.organization_id() != id);
        self.lock_invitations()
            .retain(|i| i.organization_id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Organization>, DomainError> {
        Ok(self.lock_organizations().clone())
    }

    async fn add_member(&self, membership: &Membership) -> Result<(), DomainError> {
        let mut members = self.lock_members();
        if members.iter().any(|stored| {
            stored.organization_id() == membership.organization_id()
                && stored.user_id() == membership.user_id()
        }) {
            return Err(DomainError::conflict("already a member"));
        }
        members.push(membership.clone());
        Ok(())
    }

    async fn update_member(&self, membership: &Membership) -> Result<(), DomainError> {
        let mut members = self.lock_members();
        let stored = members
            .iter_mut()
            .find(|stored| {
                stored.organization_id() == membership.organization_id()
                    && stored.user_id() == membership.user_id()
            })
            .ok_or_else(|| DomainError::not_found("member"))?;
        *stored = membership.clone();
        Ok(())
    }

    async fn remove_member(
        &self,
        organization_id: OrganizationId,
        user_id: UserId,
    ) -> Result<bool, DomainError> {
        let mut members = self.lock_members();
        let before = members.len();
        members.retain(|member| {
            !(member.organization_id() == organization_id && member.user_id() == user_id)
        });
        Ok(members.len() != before)
    }

    async fn list_members(
        &self,
        organization_id: OrganizationId,
    ) -> Result<Vec<Membership>, DomainError> {
        Ok(self
            .lock_members()
            .iter()
            .filter(|member| member.organization_id() == organization_id)
            .cloned()
            .collect())
    }

    async fn find_member(
        &self,
        organization_id: OrganizationId,
        user_id: UserId,
    ) -> Result<Option<Membership>, DomainError> {
        Ok(self
            .lock_members()
            .iter()
            .find(|member| {
                member.organization_id() == organization_id && member.user_id() == user_id
            })
            .cloned())
    }

    async fn memberships_of_user(&self, user_id: UserId) -> Result<Vec<Membership>, DomainError> {
        Ok(self
            .lock_members()
            .iter()
            .filter(|member| member.user_id() == user_id)
            .cloned()
            .collect())
    }

    async fn create_invitation(&self, invitation: &Invitation) -> Result<(), DomainError> {
        let mut invitations = self.lock_invitations();
        if invitations.iter().any(|stored| {
            stored.organization_id() == invitation.organization_id()
                && stored.email() == invitation.email()
                && !stored.is_accepted()
                && !stored.is_rejected()
        }) {
            return Err(DomainError::conflict("invitation already pending"));
        }
        invitations.push(invitation.clone());
        Ok(())
    }

    async fn find_invitation(&self, id: InvitationId) -> Result<Option<Invitation>, DomainError> {
        Ok(self
            .lock_invitations()
            .iter()
            .find(|invitation| invitation.id() == id)
            .cloned())
    }

    async fn update_invitation(&self, invitation: &Invitation) -> Result<(), DomainError> {
        let mut invitations = self.lock_invitations();
        let stored = invitations
            .iter_mut()
            .find(|stored| stored.id() == invitation.id())
            .ok_or_else(|| DomainError::not_found("invitation"))?;
        *stored = invitation.clone();
        Ok(())
    }

    async fn list_invitations(
        &self,
        organization_id: OrganizationId,
    ) -> Result<Vec<Invitation>, DomainError> {
        Ok(self
            .lock_invitations()
            .iter()
            .filter(|invitation| invitation.organization_id() == organization_id)
            .cloned()
            .collect())
    }

    async fn invitations_for_email(&self, email: &str) -> Result<Vec<Invitation>, DomainError> {
        Ok(self
            .lock_invitations()
            .iter()
            .filter(|invitation| invitation.email() == email)
            .cloned()
            .collect())
    }
}
