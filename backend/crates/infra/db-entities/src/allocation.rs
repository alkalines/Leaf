//! The `allocations` table.

use sea_orm::entity::prelude::*;

/// One ip and port on a node, optionally bound to a server.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "allocations")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    pub node_id: Uuid,
    pub ip: String,
    pub port: i32,
    pub server_id: Option<Uuid>,
    pub alias: Option<String>,
    pub notes: String,
    pub primary: bool,
    pub locked: bool,
    pub show_port: bool,
}

/// The repository filters by `node_id`, so no relation is declared.
#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
