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
    pub certificate_not_after: Option<DateTimeWithTimeZone>,
    /// The CA-signed X.509 object carrying the node's static PQ public key.
    pub pq_key_object: Option<String>,
    /// When the signed PQ public key object expires.
    pub pq_key_expires_at: Option<DateTimeWithTimeZone>,
    pub credential_ciphertext: Option<String>,
    pub credential_expires_at: Option<DateTimeWithTimeZone>,
    pub enrollment_token_ciphertext: Option<String>,
    pub enrollment_token_expires_at: Option<DateTimeWithTimeZone>,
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
    pub scheme: String,
    pub behind_proxy: bool,
    pub daemon_listen_port: i32,
    pub daemon_connect_port: i32,
    pub daemon_sftp_port: i32,
    pub sftp_alias: Option<String>,
    pub base_directory: String,
    pub upload_size_bytes: i64,
    pub public: bool,
    pub description: Option<String>,
    /// Deployment tags, as jsonb.
    pub tags: Json,
    /// CPU load, as hundredths of a percent.
    pub cpu_load_centi: i32,
    /// Memory in use, in megabytes.
    pub memory_used_mb: i64,
    /// Disk in use, in gigabytes.
    pub disk_used_gb: i64,
    /// Storage pool capacities, as jsonb.
    pub storage_pools: Json,
    /// Bytes received by the node's network interfaces.
    pub bandwidth_rx_bytes: i64,
    /// Bytes transmitted by the node's network interfaces.
    pub bandwidth_tx_bytes: i64,
    /// The latest observed-state snapshot, as jsonb.
    pub observed_state: Option<Json>,
    /// When the observed state was observed.
    pub observed_at: Option<DateTimeWithTimeZone>,
    /// The boot id of the observed snapshot.
    pub observed_boot_id: Option<String>,
    /// The revision of the observed snapshot.
    pub observed_revision: Option<i64>,
    /// The latest capability snapshot, as jsonb.
    pub observed_capabilities: Option<Json>,
}

/// A node hosts servers; the panel reads them through `servers.node_id`, so no
/// `SeaORM` relation is declared here.
#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
