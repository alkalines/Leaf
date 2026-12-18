//! The `transfers` table.

use sea_orm::entity::prelude::*;

/// One server transfer record.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "transfers")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    pub server_id: Uuid,
    pub source_node: Uuid,
    pub target_node: Uuid,
    #[sea_orm(column_type = "JsonBinary")]
    pub allocations: Json,
    #[sea_orm(column_type = "JsonBinary")]
    pub backups: Json,
    pub status: String,
    pub error: Option<String>,
    pub created_at: DateTimeWithTimeZone,
    pub finished_at: Option<DateTimeWithTimeZone>,
    pub dispatched_at: Option<DateTimeWithTimeZone>,
}

/// The repository queries by id columns directly, so no relation is declared.
#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
