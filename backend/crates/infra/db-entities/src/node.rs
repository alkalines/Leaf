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
    /// The instance kinds the node serves, as jsonb; null means every kind.
    pub kinds: Option<Json>,
    /// Total memory, in megabytes; zero means unknown.
    pub memory_total_mb: i64,
    /// Total disk, in gigabytes; zero means unknown.
    pub disk_total_gb: i64,
    pub cpu_cores: i32,
    pub cpu_overallocate_percent: i32,
    pub memory_overallocate_percent: i32,
    pub disk_overallocate_percent: i32,
}

/// A node hosts servers; the panel reads them through `servers.node_id`, so no
/// `SeaORM` relation is declared here.
#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
