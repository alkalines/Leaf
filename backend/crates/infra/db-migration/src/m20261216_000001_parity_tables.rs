//! Parity tables and the extended `servers` columns.
//!
//! The migration is additive: new tables for media, storage, networking,
//! firewall, backups, operations, and platform records, and nullable or
//! defaulted columns on `servers` so existing rows remain valid. Rollback drops
//! the new tables and columns without rewriting existing data.
//!
//! Tables the panel filters or sorts by carry explicit columns for those keys;
//! aggregate roots with nested collections store the collection as jsonb beside
//! the scalar columns the domain validates on load.

use sea_orm_migration::prelude::*;

/// Adds the parity schema.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        extend_servers(manager).await?;

        create_media(manager).await?;
        create_storage(manager).await?;
        create_networking(manager).await?;
        create_firewall(manager).await?;
        create_backups(manager).await?;
        create_operations(manager).await?;
        create_platform(manager).await?;
        create_dns(manager).await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for table in DROPPED_TABLES {
            manager
                .drop_table(Table::drop().table(Alias::new(*table)).to_owned())
                .await?;
        }

        for column in SERVER_COLUMNS {
            manager
                .alter_table(
                    Table::alter()
                        .table(Servers::Table)
                        .drop_column(Alias::new(*column))
                        .to_owned(),
                )
                .await?;
        }

        Ok(())
    }
}

/// The new tables, in reverse dependency order for rollback.
const DROPPED_TABLES: &[&str] = &[
    "domain_forwardings",
    "dns_zones",
    "dns_servers",
    "console_sessions",
    "panel_settings",
    "hooks",
    "recipes",
    "email_templates",
    "notices",
    "passthrough_devices",
    "load_balancers",
    "baremetal_servers",
    "datacenters",
    "import_sources",
    "ha_records",
    "server_groups",
    "node_groups",
    "api_credentials",
    "acls",
    "dns_plans",
    "user_plans",
    "vps_plans",
    "alerts",
    "monitoring_samples",
    "audit_logs",
    "tasks",
    "panel_database_backups",
    "backups",
    "backup_plans",
    "backup_servers",
    "node_firewalls",
    "server_firewalls",
    "firewall_plans",
    "bandwidth_samples",
    "bandwidth_records",
    "ip_logs",
    "peerings",
    "nat_gateways",
    "security_groups",
    "vpcs",
    "ipv6_subnets",
    "ip_pools",
    "storage_raid_arrays",
    "storage_smart_reports",
    "server_disks",
    "orphaned_disks",
    "volumes",
    "storage_servers",
    "storage_pools",
    "isos",
    "templates",
    "media_groups",
    "distributions",
];

/// The columns added to `servers`.
const SERVER_COLUMNS: &[&str] = &[
    "hostname",
    "template_id",
    "iso_id",
    "notes",
    "tags",
    "locked",
    "rescue_enabled",
    "rescue_password",
    "suspended",
    "bandwidth_limit_gb",
    "bandwidth_used_bytes",
    "bandwidth_suspended",
    "speed_caps",
    "plan_id",
    "reinstall_limit",
    "reinstall_count",
    "advanced",
    "self_shutdown",
    "previous_status",
    "pending_node",
    "vnc_keymap",
    "vnc_password_ciphertext",
];

#[expect(
    clippy::too_many_lines,
    reason = "the server column list is one additive alter table statement"
)]
async fn extend_servers(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .alter_table(
            Table::alter()
                .table(Servers::Table)
                .add_column(ColumnDef::new(Alias::new("hostname")).text().null())
                .add_column(ColumnDef::new(Alias::new("template_id")).uuid().null())
                .add_column(ColumnDef::new(Alias::new("iso_id")).uuid().null())
                .add_column(
                    ColumnDef::new(Alias::new("notes"))
                        .text()
                        .not_null()
                        .default(""),
                )
                .add_column(
                    ColumnDef::new(Alias::new("tags"))
                        .json_binary()
                        .not_null()
                        .default(Expr::val("[]")),
                )
                .add_column(
                    ColumnDef::new(Alias::new("locked"))
                        .boolean()
                        .not_null()
                        .default(false),
                )
                .add_column(
                    ColumnDef::new(Alias::new("rescue_enabled"))
                        .boolean()
                        .not_null()
                        .default(false),
                )
                .add_column(ColumnDef::new(Alias::new("rescue_password")).text().null())
                .add_column(
                    ColumnDef::new(Alias::new("suspended"))
                        .boolean()
                        .not_null()
                        .default(false),
                )
                .add_column(
                    ColumnDef::new(Alias::new("bandwidth_limit_gb"))
                        .big_integer()
                        .not_null()
                        .default(0),
                )
                .add_column(
                    ColumnDef::new(Alias::new("bandwidth_used_bytes"))
                        .big_integer()
                        .not_null()
                        .default(0),
                )
                .add_column(
                    ColumnDef::new(Alias::new("bandwidth_suspended"))
                        .boolean()
                        .not_null()
                        .default(false),
                )
                .add_column(
                    ColumnDef::new(Alias::new("speed_caps"))
                        .json_binary()
                        .not_null()
                        .default(Expr::val("{}")),
                )
                .add_column(ColumnDef::new(Alias::new("plan_id")).uuid().null())
                .add_column(
                    ColumnDef::new(Alias::new("reinstall_limit"))
                        .integer()
                        .not_null()
                        .default(0),
                )
                .add_column(
                    ColumnDef::new(Alias::new("reinstall_count"))
                        .integer()
                        .not_null()
                        .default(0),
                )
                .add_column(
                    ColumnDef::new(Alias::new("advanced"))
                        .json_binary()
                        .not_null()
                        .default(Expr::val("{}")),
                )
                .add_column(
                    ColumnDef::new(Alias::new("self_shutdown"))
                        .json_binary()
                        .null(),
                )
                .add_column(ColumnDef::new(Alias::new("previous_status")).text().null())
                .add_column(ColumnDef::new(Alias::new("pending_node")).uuid().null())
                .add_column(
                    ColumnDef::new(Alias::new("vnc_keymap"))
                        .text()
                        .not_null()
                        .default("en-us"),
                )
                .add_column(
                    ColumnDef::new(Alias::new("vnc_password_ciphertext"))
                        .text()
                        .null(),
                )
                .to_owned(),
        )
        .await
}

/// An aggregate table: a UUID primary key, the serialized aggregate as jsonb,
/// and the lookup columns the domain queries by.
async fn aggregate_table(
    manager: &SchemaManager<'_>,
    name: &str,
    extra: Vec<ColumnDef>,
) -> Result<(), DbErr> {
    let mut table = Table::create();
    table
        .table(Alias::new(name))
        .col(
            ColumnDef::new(Alias::new("id"))
                .uuid()
                .not_null()
                .primary_key(),
        )
        .col(
            ColumnDef::new(Alias::new("payload"))
                .json_binary()
                .not_null(),
        );

    for column in extra {
        table.col(column);
    }

    manager.create_table(table).await
}

async fn create_media(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    aggregate_table(manager, "distributions", Vec::new()).await?;
    aggregate_table(manager, "media_groups", Vec::new()).await?;
    aggregate_table(
        manager,
        "templates",
        vec![
            ColumnDef::new(Alias::new("name"))
                .text()
                .not_null()
                .to_owned(),
            ColumnDef::new(Alias::new("distribution"))
                .text()
                .not_null()
                .to_owned(),
        ],
    )
    .await?;
    aggregate_table(manager, "isos", Vec::new()).await?;
    Ok(())
}

async fn create_storage(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    aggregate_table(manager, "storage_pools", Vec::new()).await?;
    aggregate_table(manager, "storage_servers", Vec::new()).await?;
    aggregate_table(
        manager,
        "volumes",
        vec![
            ColumnDef::new(Alias::new("pool_id"))
                .uuid()
                .not_null()
                .to_owned(),
            ColumnDef::new(Alias::new("server_id"))
                .uuid()
                .null()
                .to_owned(),
        ],
    )
    .await?;
    aggregate_table(manager, "orphaned_disks", Vec::new()).await?;
    aggregate_table(
        manager,
        "server_disks",
        vec![
            ColumnDef::new(Alias::new("server_id"))
                .uuid()
                .not_null()
                .to_owned(),
            ColumnDef::new(Alias::new("node_id"))
                .uuid()
                .not_null()
                .to_owned(),
        ],
    )
    .await?;
    aggregate_table(
        manager,
        "storage_smart_reports",
        vec![
            ColumnDef::new(Alias::new("node_id"))
                .uuid()
                .not_null()
                .to_owned(),
        ],
    )
    .await?;
    aggregate_table(
        manager,
        "storage_raid_arrays",
        vec![
            ColumnDef::new(Alias::new("node_id"))
                .uuid()
                .not_null()
                .to_owned(),
        ],
    )
    .await?;
    Ok(())
}

async fn create_networking(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    aggregate_table(manager, "ip_pools", Vec::new()).await?;
    aggregate_table(manager, "ipv6_subnets", Vec::new()).await?;
    aggregate_table(
        manager,
        "vpcs",
        vec![
            ColumnDef::new(Alias::new("owner"))
                .uuid()
                .not_null()
                .to_owned(),
            ColumnDef::new(Alias::new("server_group"))
                .uuid()
                .not_null()
                .to_owned(),
        ],
    )
    .await?;
    aggregate_table(manager, "security_groups", Vec::new()).await?;
    aggregate_table(manager, "nat_gateways", Vec::new()).await?;
    aggregate_table(manager, "peerings", Vec::new()).await?;
    aggregate_table(
        manager,
        "ip_logs",
        vec![
            ColumnDef::new(Alias::new("server_id"))
                .uuid()
                .null()
                .to_owned(),
        ],
    )
    .await?;
    aggregate_table(
        manager,
        "bandwidth_records",
        vec![
            ColumnDef::new(Alias::new("server_id"))
                .uuid()
                .not_null()
                .to_owned(),
            ColumnDef::new(Alias::new("month"))
                .text()
                .not_null()
                .to_owned(),
        ],
    )
    .await?;
    aggregate_table(
        manager,
        "bandwidth_samples",
        vec![
            ColumnDef::new(Alias::new("server_id"))
                .uuid()
                .not_null()
                .to_owned(),
        ],
    )
    .await?;
    Ok(())
}

async fn create_firewall(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    aggregate_table(manager, "firewall_plans", Vec::new()).await?;
    aggregate_table(manager, "server_firewalls", Vec::new()).await?;
    aggregate_table(manager, "node_firewalls", Vec::new()).await?;
    Ok(())
}

async fn create_backups(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    aggregate_table(manager, "backup_servers", Vec::new()).await?;
    aggregate_table(manager, "backup_plans", Vec::new()).await?;
    aggregate_table(
        manager,
        "backups",
        vec![
            ColumnDef::new(Alias::new("server_id"))
                .uuid()
                .not_null()
                .to_owned(),
        ],
    )
    .await?;
    aggregate_table(manager, "panel_database_backups", Vec::new()).await?;
    Ok(())
}

async fn create_operations(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    aggregate_table(
        manager,
        "tasks",
        vec![
            ColumnDef::new(Alias::new("actor")).uuid().null().to_owned(),
            ColumnDef::new(Alias::new("status"))
                .text()
                .not_null()
                .to_owned(),
        ],
    )
    .await?;
    aggregate_table(
        manager,
        "audit_logs",
        vec![
            ColumnDef::new(Alias::new("kind"))
                .text()
                .not_null()
                .to_owned(),
            ColumnDef::new(Alias::new("actor")).uuid().null().to_owned(),
            ColumnDef::new(Alias::new("at"))
                .timestamp_with_time_zone()
                .not_null()
                .to_owned(),
        ],
    )
    .await?;
    aggregate_table(
        manager,
        "monitoring_samples",
        vec![
            ColumnDef::new(Alias::new("node_id"))
                .uuid()
                .null()
                .to_owned(),
            ColumnDef::new(Alias::new("server_id"))
                .uuid()
                .null()
                .to_owned(),
            ColumnDef::new(Alias::new("metric"))
                .text()
                .not_null()
                .to_owned(),
        ],
    )
    .await?;
    aggregate_table(manager, "alerts", Vec::new()).await?;
    Ok(())
}

async fn create_platform(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    aggregate_table(
        manager,
        "vps_plans",
        vec![
            ColumnDef::new(Alias::new("name"))
                .text()
                .not_null()
                .to_owned(),
        ],
    )
    .await?;
    aggregate_table(manager, "user_plans", Vec::new()).await?;
    aggregate_table(manager, "dns_plans", Vec::new()).await?;
    aggregate_table(manager, "acls", Vec::new()).await?;
    aggregate_table(manager, "api_credentials", Vec::new()).await?;
    aggregate_table(manager, "node_groups", Vec::new()).await?;
    aggregate_table(manager, "server_groups", Vec::new()).await?;
    aggregate_table(manager, "ha_records", Vec::new()).await?;
    aggregate_table(manager, "import_sources", Vec::new()).await?;
    aggregate_table(manager, "datacenters", Vec::new()).await?;
    aggregate_table(manager, "baremetal_servers", Vec::new()).await?;
    aggregate_table(manager, "load_balancers", Vec::new()).await?;
    aggregate_table(manager, "passthrough_devices", Vec::new()).await?;
    aggregate_table(manager, "notices", Vec::new()).await?;
    aggregate_table(manager, "email_templates", Vec::new()).await?;
    aggregate_table(manager, "recipes", Vec::new()).await?;
    aggregate_table(manager, "hooks", Vec::new()).await?;
    aggregate_table(manager, "panel_settings", Vec::new()).await?;
    aggregate_table(
        manager,
        "console_sessions",
        vec![
            ColumnDef::new(Alias::new("server_id"))
                .uuid()
                .not_null()
                .to_owned(),
            ColumnDef::new(Alias::new("started_at"))
                .timestamp_with_time_zone()
                .not_null()
                .to_owned(),
        ],
    )
    .await?;
    Ok(())
}

async fn create_dns(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    aggregate_table(manager, "dns_servers", Vec::new()).await?;
    aggregate_table(
        manager,
        "dns_zones",
        vec![
            ColumnDef::new(Alias::new("server_id"))
                .uuid()
                .not_null()
                .to_owned(),
        ],
    )
    .await?;
    aggregate_table(
        manager,
        "domain_forwardings",
        vec![
            ColumnDef::new(Alias::new("node_id"))
                .uuid()
                .not_null()
                .to_owned(),
        ],
    )
    .await?;
    Ok(())
}

#[derive(DeriveIden)]
enum Servers {
    Table,
}
