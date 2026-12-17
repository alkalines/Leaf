//! The parity tables: one entity per new table.
//!
//! Each table stores the aggregate as jsonb in `payload` beside the lookup
//! columns the domain queries by; the persistence adapter maps the payload to
//! and from the domain entity.

/// Generates one entity for an aggregate table.
macro_rules! parity_entity {
    (
        $(#[$meta:meta])*
        $module:ident,
        $table:literal,
        { $($(#[$fmeta:meta])* pub $field:ident: $ty:ty),* $(,)? }
    ) => {
        /// One parity aggregate row.
        pub mod $module {
            use sea_orm::entity::prelude::*;

            /// The stored row.
            #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
            #[sea_orm(table_name = $table)]
            pub struct Model {
                #[sea_orm(primary_key, auto_increment = false)]
                pub id: Uuid,
                #[sea_orm(column_type = "JsonBinary")]
                pub payload: Json,
                $($(#[$fmeta])* pub $field: $ty,)*
            }

            /// No relation is declared; adapters filter by the id columns.
            #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
            pub enum Relation {}

            impl ActiveModelBehavior for ActiveModel {}
        }
    };
}

parity_entity!(
    /// `distributions`.
    distribution,
    "distributions",
    {}
);

parity_entity!(
    /// `media_groups`.
    media_group,
    "media_groups",
    {}
);

parity_entity!(
    /// `templates`.
    template,
    "templates",
    {
        pub name: String,
        pub distribution: String,
    }
);

parity_entity!(
    /// `isos`.
    iso,
    "isos",
    {}
);

parity_entity!(
    /// `storage_pools`.
    storage_pool,
    "storage_pools",
    {}
);

parity_entity!(
    /// `storage_servers`.
    storage_server,
    "storage_servers",
    {}
);

parity_entity!(
    /// `volumes`.
    volume,
    "volumes",
    {
        pub pool_id: Uuid,
        pub server_id: Option<Uuid>,
    }
);

parity_entity!(
    /// `orphaned_disks`.
    orphaned_disk,
    "orphaned_disks",
    {}
);

parity_entity!(
    /// `server_disks`.
    server_disk,
    "server_disks",
    {
        pub server_id: Uuid,
        pub node_id: Uuid,
    }
);

parity_entity!(
    /// `storage_smart_reports`.
    smart_report,
    "storage_smart_reports",
    {
        pub node_id: Uuid,
    }
);

parity_entity!(
    /// `storage_raid_arrays`.
    raid_array,
    "storage_raid_arrays",
    {
        pub node_id: Uuid,
    }
);

parity_entity!(
    /// `ip_pools`.
    ip_pool,
    "ip_pools",
    {}
);

parity_entity!(
    /// `ipv6_subnets`.
    ipv6_subnet,
    "ipv6_subnets",
    {}
);

parity_entity!(
    /// `vpcs`.
    vpc,
    "vpcs",
    {
        pub owner: Uuid,
        pub server_group: Uuid,
    }
);

parity_entity!(
    /// `security_groups`.
    security_group,
    "security_groups",
    {}
);

parity_entity!(
    /// `nat_gateways`.
    nat_gateway,
    "nat_gateways",
    {}
);

parity_entity!(
    /// `peerings`.
    peering,
    "peerings",
    {}
);

parity_entity!(
    /// `ip_logs`.
    ip_log,
    "ip_logs",
    {
        pub server_id: Option<Uuid>,
    }
);

parity_entity!(
    /// `bandwidth_records`.
    bandwidth_record,
    "bandwidth_records",
    {
        pub server_id: Uuid,
        pub month: String,
    }
);

parity_entity!(
    /// `bandwidth_samples`.
    bandwidth_sample,
    "bandwidth_samples",
    {
        pub server_id: Uuid,
    }
);

parity_entity!(
    /// `firewall_plans`.
    firewall_plan,
    "firewall_plans",
    {}
);

parity_entity!(
    /// `server_firewalls`.
    server_firewall,
    "server_firewalls",
    {}
);

parity_entity!(
    /// `node_firewalls`.
    node_firewall,
    "node_firewalls",
    {}
);

parity_entity!(
    /// `backup_servers`.
    backup_server,
    "backup_servers",
    {}
);

parity_entity!(
    /// `backup_plans`.
    backup_plan,
    "backup_plans",
    {}
);

parity_entity!(
    /// `backups`.
    backup,
    "backups",
    {
        pub server_id: Uuid,
    }
);

parity_entity!(
    /// `panel_database_backups`.
    panel_database_backup,
    "panel_database_backups",
    {}
);

parity_entity!(
    /// `tasks`.
    task,
    "tasks",
    {
        pub actor: Option<Uuid>,
        pub status: String,
    }
);

parity_entity!(
    /// `audit_logs`.
    audit_log,
    "audit_logs",
    {
        pub kind: String,
        pub actor: Option<Uuid>,
        pub at: DateTimeWithTimeZone,
    }
);

parity_entity!(
    /// `monitoring_samples`.
    monitoring_sample,
    "monitoring_samples",
    {
        pub node_id: Option<Uuid>,
        pub server_id: Option<Uuid>,
        pub metric: String,
    }
);

parity_entity!(
    /// `alerts`.
    alert,
    "alerts",
    {}
);

parity_entity!(
    /// `vps_plans`.
    vps_plan,
    "vps_plans",
    {
        pub name: String,
    }
);

parity_entity!(
    /// `user_plans`.
    user_plan,
    "user_plans",
    {}
);

parity_entity!(
    /// `dns_plans`.
    dns_plan,
    "dns_plans",
    {}
);

parity_entity!(
    /// `acls`.
    acl,
    "acls",
    {}
);

parity_entity!(
    /// `api_credentials`.
    api_credential,
    "api_credentials",
    {}
);

parity_entity!(
    /// `node_groups`.
    node_group,
    "node_groups",
    {}
);

parity_entity!(
    /// `server_groups`.
    server_group,
    "server_groups",
    {}
);

parity_entity!(
    /// `ha_records`.
    ha_record,
    "ha_records",
    {}
);

parity_entity!(
    /// `import_sources`.
    import_source,
    "import_sources",
    {}
);

parity_entity!(
    /// `datacenters`.
    datacenter,
    "datacenters",
    {}
);

parity_entity!(
    /// `baremetal_servers`.
    baremetal_server,
    "baremetal_servers",
    {}
);

parity_entity!(
    /// `load_balancers`.
    load_balancer,
    "load_balancers",
    {}
);

parity_entity!(
    /// `passthrough_devices`.
    passthrough_device,
    "passthrough_devices",
    {}
);

parity_entity!(
    /// `notices`.
    notice,
    "notices",
    {}
);

parity_entity!(
    /// `email_templates`.
    email_template,
    "email_templates",
    {}
);

parity_entity!(
    /// `recipes`.
    recipe,
    "recipes",
    {}
);

parity_entity!(
    /// `hooks`.
    hook,
    "hooks",
    {}
);

parity_entity!(
    /// `panel_settings`.
    panel_setting,
    "panel_settings",
    {}
);

parity_entity!(
    /// `dns_servers`.
    dns_server,
    "dns_servers",
    {}
);

parity_entity!(
    /// `dns_zones`.
    dns_zone,
    "dns_zones",
    {
        pub server_id: Uuid,
    }
);

parity_entity!(
    /// `domain_forwardings`.
    domain_forwarding,
    "domain_forwardings",
    {
        pub node_id: Uuid,
    }
);

parity_entity!(
    /// `console_sessions`.
    console_session,
    "console_sessions",
    {
        pub server_id: Uuid,
        pub started_at: sea_orm::entity::prelude::DateTimeWithTimeZone,
    }
);

parity_entity!(
    /// `login_codes`.
    login_code,
    "login_codes",
    {}
);

parity_entity!(
    /// `user_sessions`.
    user_session,
    "user_sessions",
    {}
);

parity_entity!(
    /// `virtai_settings`.
    virtai_setting,
    "virtai_settings",
    {}
);

parity_entity!(
    /// `virtai_overrides`.
    virtai_override,
    "virtai_overrides",
    {}
);

parity_entity!(
    /// `server_containers`.
    server_container,
    "server_containers",
    {}
);

parity_entity!(
    /// `server_files`.
    server_file,
    "server_files",
    {}
);

parity_entity!(
    /// `sftp_credentials`.
    sftp_credential,
    "sftp_credentials",
    {}
);

parity_entity!(
    /// `installed_applications`.
    installed_application,
    "installed_applications",
    {}
);
