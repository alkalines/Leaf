//! Shared helpers for the aggregate-table parity adapters.
//!
//! Each parity table stores its aggregate as jsonb in `payload` beside the
//! lookup columns the domain queries by. These helpers map one aggregate to
//! and from that payload and wrap the CRUD calls every adapter repeats.

use leaf_kernel::error::DomainError;
use sea_orm::entity::prelude::Json;

/// Encode one aggregate into its jsonb payload.
pub(crate) fn encode<T: serde::Serialize>(value: &T) -> Result<Json, DomainError> {
    serde_json::to_value(value)
        .map_err(|error| DomainError::validation("payload", error.to_string()))
}

/// Decode one aggregate from its jsonb payload.
pub(crate) fn decode<T: serde::de::DeserializeOwned>(value: &Json) -> Result<T, DomainError> {
    serde_json::from_value(value.clone())
        .map_err(|error| DomainError::validation("payload", error.to_string()))
}

/// Generates a `Pg` adapter for one payload table and one CRUD port.
///
/// The port must have the shape `create`, `find_by_id`, `update`, `delete`,
/// `list`, with `id()` on the entity returning a newtype carrying `as_uuid`.
macro_rules! pg_crud_repository {
    (
        $(#[$meta:meta])*
        $adapter:ident,
        $port:path,
        $entity:path,
        $row:ident,
        $id:ty,
        $name:literal
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone)]
        pub struct $adapter {
            connection: sea_orm::DatabaseConnection,
        }

        impl $adapter {
            /// Wrap an open connection.
            #[must_use]
            pub fn new(connection: sea_orm::DatabaseConnection) -> Self {
                Self { connection }
            }
        }

        #[async_trait::async_trait]
        impl $port for $adapter {
            async fn create(&self, record: &$entity) -> Result<(), leaf_kernel::error::DomainError> {
                use sea_orm::{ActiveModelTrait, Set};

                $row::ActiveModel {
                    id: Set(record.id().as_uuid()),
                    payload: Set($crate::aggregate::encode(record)?),
                }
                .insert(&self.connection)
                .await
                .map_err($crate::error::from_db_err)?;
                Ok(())
            }

            async fn find_by_id(
                &self,
                id: $id,
            ) -> Result<Option<$entity>, leaf_kernel::error::DomainError> {
                use sea_orm::EntityTrait;

                let row = $row::Entity::find_by_id(id.as_uuid())
                    .one(&self.connection)
                    .await
                    .map_err($crate::error::from_db_err)?;
                row.map(|row| $crate::aggregate::decode(&row.payload)).transpose()
            }

            async fn update(&self, record: &$entity) -> Result<(), leaf_kernel::error::DomainError> {
                use sea_orm::{ActiveModelTrait, EntityTrait, Set};

                let existing = $row::Entity::find_by_id(record.id().as_uuid())
                    .one(&self.connection)
                    .await
                    .map_err($crate::error::from_db_err)?
                    .ok_or_else(|| leaf_kernel::error::DomainError::not_found($name))?;
                let mut active: $row::ActiveModel = existing.into();
                active.payload = Set($crate::aggregate::encode(record)?);
                active
                    .update(&self.connection)
                    .await
                    .map_err($crate::error::from_db_err)?;
                Ok(())
            }

            async fn delete(&self, id: $id) -> Result<(), leaf_kernel::error::DomainError> {
                use sea_orm::EntityTrait;

                $row::Entity::delete_by_id(id.as_uuid())
                    .exec(&self.connection)
                    .await
                    .map_err($crate::error::from_db_err)?;
                Ok(())
            }

            async fn list(&self) -> Result<Vec<$entity>, leaf_kernel::error::DomainError> {
                use sea_orm::EntityTrait;

                let rows = $row::Entity::find()
                    .all(&self.connection)
                    .await
                    .map_err($crate::error::from_db_err)?;
                rows.into_iter()
                    .map(|row| $crate::aggregate::decode(&row.payload))
                    .collect()
            }
        }
    };
}

pub(crate) use pg_crud_repository;
