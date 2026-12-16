//! `PgOrganizationRepository`: the organization tables behind the
//! `OrganizationRepository` port.

use async_trait::async_trait;
use db_entities::organization::{invitation, member, organization};
use domain_organizations::{
    Invitation, MemberRole, Membership, Organization, OrganizationRepository,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{InvitationId, OrganizationId, UserId};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, Set,
};
use uuid::Uuid;

use crate::timestamp::{from_db, to_db};

/// Stores organizations, memberships and invitations in Postgres.
#[derive(Debug, Clone)]
pub struct PgOrganizationRepository {
    connection: DatabaseConnection,
}

impl PgOrganizationRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl OrganizationRepository for PgOrganizationRepository {
    async fn create(&self, record: &Organization) -> Result<(), DomainError> {
        organization::ActiveModel {
            id: Set(record.id().as_uuid()),
            slug: Set(record.slug().to_owned()),
            name: Set(record.name().to_owned()),
            logo: Set(record.logo().map(ToOwned::to_owned)),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn find_by_id(&self, id: OrganizationId) -> Result<Option<Organization>, DomainError> {
        let row = organization::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        row.map(to_domain).transpose()
    }

    async fn find_by_slug(&self, slug: &str) -> Result<Option<Organization>, DomainError> {
        let row = organization::Entity::find()
            .filter(organization::Column::Slug.eq(slug))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        row.map(to_domain).transpose()
    }

    async fn update(&self, record: &Organization) -> Result<(), DomainError> {
        let existing = organization::Entity::find_by_id(record.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("organization"))?;

        let mut active: organization::ActiveModel = existing.into();
        active.slug = Set(record.slug().to_owned());
        active.name = Set(record.name().to_owned());
        active.logo = Set(record.logo().map(ToOwned::to_owned));

        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn delete(&self, id: OrganizationId) -> Result<(), DomainError> {
        organization::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn list(&self) -> Result<Vec<Organization>, DomainError> {
        let rows = organization::Entity::find()
            .order_by_asc(organization::Column::Slug)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.into_iter().map(to_domain).collect()
    }

    async fn add_member(&self, record: &Membership) -> Result<(), DomainError> {
        member::ActiveModel {
            id: Set(Uuid::now_v7()),
            organization_id: Set(record.organization_id().as_uuid()),
            user_id: Set(record.user_id().as_uuid()),
            role: Set(record.role().as_str().to_owned()),
            joined_at: Set(to_db(record.joined_at())),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn update_member(&self, record: &Membership) -> Result<(), DomainError> {
        let existing = member::Entity::find()
            .filter(member::Column::OrganizationId.eq(record.organization_id().as_uuid()))
            .filter(member::Column::UserId.eq(record.user_id().as_uuid()))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("member"))?;

        let mut active: member::ActiveModel = existing.into();
        active.role = Set(record.role().as_str().to_owned());

        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn remove_member(
        &self,
        organization_id: OrganizationId,
        user_id: UserId,
    ) -> Result<bool, DomainError> {
        let affected = member::Entity::delete_many()
            .filter(member::Column::OrganizationId.eq(organization_id.as_uuid()))
            .filter(member::Column::UserId.eq(user_id.as_uuid()))
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(affected.rows_affected > 0)
    }

    async fn list_members(
        &self,
        organization_id: OrganizationId,
    ) -> Result<Vec<Membership>, DomainError> {
        let rows = member::Entity::find()
            .filter(member::Column::OrganizationId.eq(organization_id.as_uuid()))
            .order_by_asc(member::Column::JoinedAt)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.iter().map(member_to_domain).collect()
    }

    async fn find_member(
        &self,
        organization_id: OrganizationId,
        user_id: UserId,
    ) -> Result<Option<Membership>, DomainError> {
        let row = member::Entity::find()
            .filter(member::Column::OrganizationId.eq(organization_id.as_uuid()))
            .filter(member::Column::UserId.eq(user_id.as_uuid()))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        row.as_ref().map(member_to_domain).transpose()
    }

    async fn memberships_of_user(&self, user_id: UserId) -> Result<Vec<Membership>, DomainError> {
        let rows = member::Entity::find()
            .filter(member::Column::UserId.eq(user_id.as_uuid()))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.iter().map(member_to_domain).collect()
    }

    async fn create_invitation(&self, record: &Invitation) -> Result<(), DomainError> {
        invitation::ActiveModel {
            id: Set(record.id().as_uuid()),
            organization_id: Set(record.organization_id().as_uuid()),
            email: Set(record.email().to_owned()),
            role: Set(record.role().as_str().to_owned()),
            invited_by: Set(record.invited_by().as_uuid()),
            expires_at: Set(to_db(record.expires_at())),
            accepted_at: Set(None),
            rejected_at: Set(None),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn find_invitation(&self, id: InvitationId) -> Result<Option<Invitation>, DomainError> {
        let row = invitation::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        row.map(invitation_to_domain).transpose()
    }

    async fn update_invitation(&self, record: &Invitation) -> Result<(), DomainError> {
        let existing = invitation::Entity::find_by_id(record.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("invitation"))?;

        let mut active: invitation::ActiveModel = existing.into();
        active.accepted_at = Set(record.is_accepted().then(|| to_db(record.expires_at())));
        active.rejected_at = Set(record.is_rejected().then(|| to_db(record.expires_at())));

        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn list_invitations(
        &self,
        organization_id: OrganizationId,
    ) -> Result<Vec<Invitation>, DomainError> {
        let rows = invitation::Entity::find()
            .filter(invitation::Column::OrganizationId.eq(organization_id.as_uuid()))
            .order_by_asc(invitation::Column::Email)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.into_iter().map(invitation_to_domain).collect()
    }

    async fn invitations_for_email(&self, email: &str) -> Result<Vec<Invitation>, DomainError> {
        let rows = invitation::Entity::find()
            .filter(invitation::Column::Email.eq(email))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.into_iter().map(invitation_to_domain).collect()
    }
}

fn to_domain(row: organization::Model) -> Result<Organization, DomainError> {
    Organization::new(
        OrganizationId::from_uuid(row.id),
        row.slug,
        row.name,
        row.logo,
    )
}

fn member_to_domain(row: &member::Model) -> Result<Membership, DomainError> {
    Ok(Membership::new(
        OrganizationId::from_uuid(row.organization_id),
        UserId::from_uuid(row.user_id),
        row.role.parse::<MemberRole>()?,
        from_db(row.joined_at),
    ))
}

fn invitation_to_domain(row: invitation::Model) -> Result<Invitation, DomainError> {
    let mut record = Invitation::new(
        InvitationId::from_uuid(row.id),
        OrganizationId::from_uuid(row.organization_id),
        row.email,
        row.role.parse::<MemberRole>()?,
        UserId::from_uuid(row.invited_by),
        from_db(row.expires_at),
    );

    if let Some(accepted_at) = row.accepted_at {
        record.accept(from_db(accepted_at)).ok();
    } else if let Some(rejected_at) = row.rejected_at {
        record.reject(from_db(rejected_at)).ok();
    }

    Ok(record)
}
