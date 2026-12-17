//! `Pg` adapters for the media ports.

use async_trait::async_trait;
use db_entities::parity::{
    distribution as row_distribution, iso as row_iso, media_group as row_media_group,
};
use domain_media::{
    Distribution, DistributionId, DistributionRepository, Iso, IsoId, IsoRepository, MediaGroup,
    MediaGroupId, MediaGroupRepository, Template, TemplateId, TemplateRepository,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use sea_orm::{ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, Set};

use crate::aggregate::{decode, encode, pg_crud_repository};

pg_crud_repository!(
    /// `distributions` behind `DistributionRepository`.
    PgDistributionRepository,
    DistributionRepository,
    Distribution,
    row_distribution,
    DistributionId,
    "distribution"
);

pg_crud_repository!(
    /// `media_groups` behind `MediaGroupRepository`.
    PgMediaGroupRepository,
    MediaGroupRepository,
    MediaGroup,
    row_media_group,
    MediaGroupId,
    "media group"
);

pg_crud_repository!(
    /// `isos` behind `IsoRepository`.
    PgIsoRepository,
    IsoRepository,
    Iso,
    row_iso,
    IsoId,
    "iso"
);

/// `templates` behind `TemplateRepository`.
#[derive(Debug, Clone)]
pub struct PgTemplateRepository {
    connection: DatabaseConnection,
}

impl PgTemplateRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }

    async fn rows(&self) -> Result<Vec<db_entities::parity::template::Model>, DomainError> {
        db_entities::parity::template::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)
    }
}

#[async_trait]
impl TemplateRepository for PgTemplateRepository {
    async fn create(&self, template: &Template) -> Result<(), DomainError> {
        db_entities::parity::template::ActiveModel {
            id: Set(template.id().as_uuid()),
            name: Set(template.name().to_owned()),
            distribution: Set(template.distribution().to_owned()),
            payload: Set(encode(template)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(&self, id: TemplateId) -> Result<Option<Template>, DomainError> {
        let row = db_entities::parity::template::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn update(&self, template: &Template) -> Result<(), DomainError> {
        let existing = db_entities::parity::template::Entity::find_by_id(template.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("template"))?;
        let mut active: db_entities::parity::template::ActiveModel = existing.into();
        active.name = Set(template.name().to_owned());
        active.distribution = Set(template.distribution().to_owned());
        active.payload = Set(encode(template)?);
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn delete(&self, id: TemplateId) -> Result<(), DomainError> {
        db_entities::parity::template::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Template>, DomainError> {
        self.rows()
            .await?
            .into_iter()
            .map(|row| decode(&row.payload))
            .collect()
    }

    async fn find_by_name(&self, name: &str) -> Result<Option<Template>, DomainError> {
        let row = db_entities::parity::template::Entity::find()
            .filter(db_entities::parity::template::Column::Name.eq(name))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn list_by_distribution(&self, distribution: &str) -> Result<Vec<Template>, DomainError> {
        let rows = db_entities::parity::template::Entity::find()
            .filter(db_entities::parity::template::Column::Distribution.eq(distribution))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }

    async fn list_available_on(&self, node: NodeId) -> Result<Vec<Template>, DomainError> {
        let mut templates: Vec<Template> = self
            .rows()
            .await?
            .into_iter()
            .map(|row| decode(&row.payload))
            .collect::<Result<_, _>>()?;
        templates.retain(|template| template.is_available_on(node));
        Ok(templates)
    }
}
