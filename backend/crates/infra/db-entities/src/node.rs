//! The `nodes` table.

use sea_orm::entity::prelude::*;

/// One compute node.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "nodes")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    #[sea_orm(unique)]
    pub name: String,
    pub hostname: String,
    pub port: i32,
    pub location: String,
    pub status: String,
    pub last_seen: Option<DateTimeWithTimeZone>,
    pub certificate_fingerprint: Option<String>,
}

/// A node hosts servers; the panel reads them through `servers.node_id`, so no
/// `SeaORM` relation is declared here.
#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
