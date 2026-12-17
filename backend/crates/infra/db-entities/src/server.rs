//! The `servers` table.

use sea_orm::entity::prelude::*;

/// One server instance.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "servers")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    pub owner_type: String,
    pub owner_id: Uuid,
    pub node_id: Uuid,
    pub name: String,
    pub kind: String,
    pub cores: i32,
    pub memory_mb: i64,
    pub disk_gb: i64,
    pub image: String,
    pub status: String,
    pub error_reason: Option<String>,
    pub provider_id: Option<String>,
    #[sea_orm(column_type = "JsonBinary")]
    pub extras: Json,
}

/// A server points at its owner and node; the repository filters by the id
/// columns directly, so no relation is declared.
#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
