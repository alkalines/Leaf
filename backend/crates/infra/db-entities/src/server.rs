//! The `servers` table.

use sea_orm::entity::prelude::*;

/// One server instance.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "servers")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is its own nullable/defaulted column on the servers table"
)]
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
    pub description: Option<String>,
    pub error_reason: Option<String>,
    pub short_id: String,
    pub external_id: Option<String>,
    pub icon: Option<String>,
    pub skip_install_scripts: bool,
    pub installed: bool,
    pub install_time: Option<DateTimeWithTimeZone>,
    #[sea_orm(column_type = "JsonBinary")]
    pub docker_labels: Json,
    pub provider_id: Option<String>,
    #[sea_orm(column_type = "JsonBinary")]
    pub extras: Json,
    pub hostname: Option<String>,
    pub template_id: Option<Uuid>,
    pub iso_id: Option<Uuid>,
    pub notes: String,
    #[sea_orm(column_type = "JsonBinary")]
    pub tags: Json,
    pub locked: bool,
    pub rescue_enabled: bool,
    pub rescue_password: Option<String>,
    pub suspended: bool,
    pub bandwidth_limit_gb: i64,
    pub bandwidth_used_bytes: i64,
    pub bandwidth_suspended: bool,
    #[sea_orm(column_type = "JsonBinary")]
    pub speed_caps: Json,
    pub plan_id: Option<Uuid>,
    pub reinstall_limit: i32,
    pub reinstall_count: i32,
    pub swap_mb: i64,
    pub io_weight: i32,
    pub cpu_percent: i32,
    pub cpu_threads: Option<String>,
    pub oom_killer: bool,
    pub database_limit: i32,
    pub allocation_limit: i32,
    pub backup_limit: i32,
    #[sea_orm(column_type = "JsonBinary")]
    pub advanced: Json,
    #[sea_orm(column_type = "JsonBinary")]
    pub self_shutdown: Option<Json>,
    pub previous_status: Option<String>,
    pub pending_node: Option<Uuid>,
    pub vnc_keymap: String,
    pub vnc_password_ciphertext: Option<String>,
    pub egg_id: Option<Uuid>,
    pub startup: Option<String>,
    #[sea_orm(column_type = "JsonBinary")]
    pub egg_variables: Json,
    #[sea_orm(column_type = "JsonBinary")]
    pub observed_instance: Option<Json>,
    #[sea_orm(column_type = "JsonBinary")]
    pub drift: Option<Json>,
}

/// A server points at its owner and node; the repository filters by the id
/// columns directly, so no relation is declared.
#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
