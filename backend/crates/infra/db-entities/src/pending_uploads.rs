//! The `pending_uploads` table.

use sea_orm::entity::prelude::*;

/// One pending S3 multipart upload row.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "pending_uploads")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub backup_id: Uuid,
    #[sea_orm(column_type = "JsonBinary")]
    pub payload: Json,
}

/// No relation is declared; the adapter queries by primary key.
#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
