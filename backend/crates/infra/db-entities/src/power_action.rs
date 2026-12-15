//! The `power_actions` table.

use sea_orm::entity::prelude::*;

/// One power request and its outcome.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "power_actions")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub server_id: Uuid,
    pub requested_by: Uuid,
    pub action: String,
    pub status: String,
    pub error: Option<String>,
    pub created_at: DateTimeWithTimeZone,
}

/// The repository filters by `server_id`, so no relation is declared.
#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
