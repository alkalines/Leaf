//! Database-backed contract tests for the parity repositories.
//!
//! Each test runs against the dev Postgres from `just dev-db`, behind the
//! `db-tests` feature, and holds the same advisory lock as the core contract
//! suite so the suites never interleave.

#![cfg(feature = "db-tests")]

use std::sync::Arc;

use sea_orm::{ConnectionTrait, Database, DatabaseConnection};

const CONTRACT_LOCK: i64 = 8_412_119;

async fn connect_locked() -> DatabaseConnection {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL is set by `just test-db`");
    let connection = Database::connect(&url)
        .await
        .expect("the dev database accepts connections");
    connection
        .execute_unprepared(&format!("SELECT pg_advisory_lock({CONTRACT_LOCK})"))
        .await
        .expect("taking the contract lock");
    connection
}

/// Empty the parity tables, in foreign-key-free order.
async fn clear(connection: &DatabaseConnection) {
    for table in [
        "transfer_batch_items",
        "transfer_batches",
        "egg_variables",
        "eggs",
        "mounts",
        "domain_forwardings",
        "dns_zones",
        "dns_servers",
        "settings",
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
        "dns_plans",
        "user_plans",
        "vps_plans",
        "alerts",
        "monitoring_samples",
        "audit_logs",
        "tasks",
        "restore_records",
        "pending_uploads",
        "backup_settings",
        "backup_hosts",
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
    ] {
        connection
            .execute_unprepared(&format!("DELETE FROM {table}"))
            .await
            .unwrap_or_else(|error| panic!("clearing {table}: {error}"));
    }
}

#[tokio::test]
async fn pg_media_repositories_honour_the_contract() {
    use persistence::{
        PgDistributionRepository, PgIsoRepository, PgMediaGroupRepository, PgTemplateRepository,
    };

    let connection = connect_locked().await;

    clear(&connection).await;
    domain_media::ports::run_template_contract(|| {
        let connection = connection.clone();
        Arc::new(PgTemplateRepository::new(connection)) as Arc<dyn domain_media::TemplateRepository>
    })
    .await;
    clear(&connection).await;
    domain_media::ports::run_iso_contract(|| {
        let connection = connection.clone();
        Arc::new(PgIsoRepository::new(connection)) as Arc<dyn domain_media::IsoRepository>
    })
    .await;
    clear(&connection).await;
    domain_media::ports::run_media_group_contract(|| {
        let connection = connection.clone();
        Arc::new(PgMediaGroupRepository::new(connection))
            as Arc<dyn domain_media::MediaGroupRepository>
    })
    .await;
    clear(&connection).await;
    domain_media::ports::run_distribution_contract(|| {
        let connection = connection.clone();
        Arc::new(PgDistributionRepository::new(connection))
            as Arc<dyn domain_media::DistributionRepository>
    })
    .await;
}

#[tokio::test]
async fn pg_egg_repositories_honour_the_contract() {
    use domain_eggs::EggUsage;
    use persistence::{PgEggRepository, PgEggUsage, PgEggVariableRepository};

    let connection = connect_locked().await;

    clear(&connection).await;
    domain_eggs::ports::run_egg_contract(|| {
        let connection = connection.clone();
        Arc::new(PgEggRepository::new(connection)) as Arc<dyn domain_eggs::EggRepository>
    })
    .await;
    clear(&connection).await;
    domain_eggs::ports::run_egg_variable_contract(|| {
        let connection = connection.clone();
        Arc::new(PgEggVariableRepository::new(connection))
            as Arc<dyn domain_eggs::EggVariableRepository>
    })
    .await;

    let usage = PgEggUsage::new(connection);
    assert_eq!(
        usage
            .servers_using(leaf_kernel::id::EggId::new())
            .await
            .expect("counts"),
        0
    );
}

#[tokio::test]
async fn pg_storage_repositories_honour_the_contract() {
    use persistence::{
        PgDiskRepository, PgPoolRepository, PgStorageServerRepository, PgVolumeRepository,
    };

    let connection = connect_locked().await;

    clear(&connection).await;
    domain_storage::ports::run_pool_contract(|| {
        let connection = connection.clone();
        Arc::new(PgPoolRepository::new(connection)) as Arc<dyn domain_storage::PoolRepository>
    })
    .await;
    clear(&connection).await;
    domain_storage::ports::run_storage_server_contract(|| {
        let connection = connection.clone();
        Arc::new(PgStorageServerRepository::new(connection))
            as Arc<dyn domain_storage::StorageServerRepository>
    })
    .await;
    clear(&connection).await;
    domain_storage::ports::run_volume_contract(|| {
        let connection = connection.clone();
        Arc::new(PgVolumeRepository::new(connection)) as Arc<dyn domain_storage::VolumeRepository>
    })
    .await;
    clear(&connection).await;
    domain_storage::ports::run_disk_contract(|| {
        let connection = connection.clone();
        Arc::new(PgDiskRepository::new(connection)) as Arc<dyn domain_storage::DiskRepository>
    })
    .await;
}

#[tokio::test]
async fn pg_networking_repositories_honour_the_contract() {
    use persistence::{
        PgIpPoolRepository, PgIpv6SubnetRepository, PgNetworkOperationsRepository,
        PgSecurityGroupRepository, PgVpcRepository,
    };

    let connection = connect_locked().await;

    clear(&connection).await;
    domain_networking::ports::run_ip_pool_contract(|| {
        let connection = connection.clone();
        Arc::new(PgIpPoolRepository::new(connection))
            as Arc<dyn domain_networking::IpPoolRepository>
    })
    .await;
    clear(&connection).await;
    domain_networking::ports::run_ipv6_subnet_contract(|| {
        let connection = connection.clone();
        Arc::new(PgIpv6SubnetRepository::new(connection))
            as Arc<dyn domain_networking::Ipv6SubnetRepository>
    })
    .await;
    clear(&connection).await;
    domain_networking::ports::run_vpc_contract(|| {
        let connection = connection.clone();
        Arc::new(PgVpcRepository::new(connection)) as Arc<dyn domain_networking::VpcRepository>
    })
    .await;
    clear(&connection).await;
    domain_networking::ports::run_security_group_contract(|| {
        let connection = connection.clone();
        Arc::new(PgSecurityGroupRepository::new(connection))
            as Arc<dyn domain_networking::SecurityGroupRepository>
    })
    .await;
    clear(&connection).await;
    domain_networking::ports::run_network_operations_contract(|| {
        let connection = connection.clone();
        Arc::new(PgNetworkOperationsRepository::new(connection))
            as Arc<dyn domain_networking::NetworkOperationsRepository>
    })
    .await;
}

#[tokio::test]
async fn pg_firewall_backup_operation_repositories_honour_the_contract() {
    use persistence::{
        PgAuditLogRepository, PgBackupHostRepository, PgBackupPlanRepository, PgBackupRepository,
        PgBackupServerRepository, PgBackupSettingsRepository, PgFirewallPlanRepository,
        PgMonitoringRepository, PgPendingUploadRepository, PgRestoreRepository,
        PgServerFirewallRepository, PgTaskRepository,
    };

    let connection = connect_locked().await;

    clear(&connection).await;
    domain_firewall::ports::run_plan_contract(|| {
        let connection = connection.clone();
        Arc::new(PgFirewallPlanRepository::new(connection))
            as Arc<dyn domain_firewall::FirewallPlanRepository>
    })
    .await;
    clear(&connection).await;
    domain_firewall::ports::run_server_firewall_contract(|| {
        let connection = connection.clone();
        Arc::new(PgServerFirewallRepository::new(connection))
            as Arc<dyn domain_firewall::ServerFirewallRepository>
    })
    .await;
    clear(&connection).await;
    domain_backups::ports::run_backup_server_contract(|| {
        let connection = connection.clone();
        Arc::new(PgBackupServerRepository::new(connection))
            as Arc<dyn domain_backups::BackupServerRepository>
    })
    .await;
    clear(&connection).await;
    domain_backups::ports::run_backup_plan_contract(|| {
        let connection = connection.clone();
        Arc::new(PgBackupPlanRepository::new(connection))
            as Arc<dyn domain_backups::BackupPlanRepository>
    })
    .await;
    clear(&connection).await;
    domain_backups::ports::run_backup_contract(|| {
        let connection = connection.clone();
        Arc::new(PgBackupRepository::new(connection)) as Arc<dyn domain_backups::BackupRepository>
    })
    .await;
    clear(&connection).await;
    domain_backups::ports::run_backup_host_contract(|| {
        let connection = connection.clone();
        Arc::new(PgBackupHostRepository::new(connection))
            as Arc<dyn domain_backups::BackupHostRepository>
    })
    .await;
    clear(&connection).await;
    domain_backups::ports::run_backup_settings_contract(|| {
        let connection = connection.clone();
        Arc::new(PgBackupSettingsRepository::new(connection))
            as Arc<dyn domain_backups::BackupSettingsRepository>
    })
    .await;
    clear(&connection).await;
    domain_backups::ports::run_restore_contract(|| {
        let connection = connection.clone();
        Arc::new(PgRestoreRepository::new(connection)) as Arc<dyn domain_backups::RestoreRepository>
    })
    .await;
    clear(&connection).await;
    domain_backups::ports::run_pending_upload_contract(|| {
        let connection = connection.clone();
        Arc::new(PgPendingUploadRepository::new(connection))
            as Arc<dyn domain_backups::PendingUploadRepository>
    })
    .await;
    domain_operations::ports::run_task_contract(|| {
        let connection = connection.clone();
        Arc::new(PgTaskRepository::new(connection)) as Arc<dyn domain_operations::TaskRepository>
    })
    .await;
    clear(&connection).await;
    domain_operations::ports::run_audit_log_contract(|| {
        let connection = connection.clone();
        Arc::new(PgAuditLogRepository::new(connection))
            as Arc<dyn domain_operations::AuditLogRepository>
    })
    .await;
    clear(&connection).await;
    domain_operations::ports::run_monitoring_contract(|| {
        let connection = connection.clone();
        Arc::new(PgMonitoringRepository::new(connection))
            as Arc<dyn domain_operations::MonitoringRepository>
    })
    .await;
}

#[tokio::test]
async fn pg_transfer_batch_repository_honours_the_contract() {
    use persistence::PgTransferBatchRepository;

    let connection = connect_locked().await;

    clear(&connection).await;
    domain_servers::transfer::run_transfer_batch_contract(|| {
        let connection = connection.clone();
        Arc::new(PgTransferBatchRepository::new(connection))
            as Arc<dyn domain_servers::TransferBatchRepository>
    })
    .await;
    clear(&connection).await;
}

#[tokio::test]
async fn pg_platform_repositories_honour_the_contract() {
    use persistence::{
        PgApiCredentialRepository, PgBaremetalRepository, PgDatacenterRepository,
        PgDnsPlanRepository, PgEmailTemplateRepository, PgHighAvailabilityRepository,
        PgHookRepository, PgImportSourceRepository, PgLoadBalancerRepository,
        PgNodeGroupRepository, PgNoticeRepository, PgPanelSettingsRepository,
        PgPassthroughDeviceRepository, PgRecipeRepository, PgServerGroupRepository,
        PgUserPlanRepository, PgVpsPlanRepository,
    };

    let connection = connect_locked().await;

    clear(&connection).await;
    domain_platform::ports::run_vps_plan_contract(|| {
        let connection = connection.clone();
        Arc::new(PgVpsPlanRepository::new(connection))
            as Arc<dyn domain_platform::VpsPlanRepository>
    })
    .await;
    clear(&connection).await;
    domain_platform::ports::run_user_plan_contract(|| {
        let connection = connection.clone();
        Arc::new(PgUserPlanRepository::new(connection))
            as Arc<dyn domain_platform::UserPlanRepository>
    })
    .await;
    clear(&connection).await;
    domain_platform::ports::run_dns_plan_contract(|| {
        let connection = connection.clone();
        Arc::new(PgDnsPlanRepository::new(connection))
            as Arc<dyn domain_platform::DnsPlanRepository>
    })
    .await;
    clear(&connection).await;
    domain_platform::ports::run_api_credential_contract(|| {
        let connection = connection.clone();
        Arc::new(PgApiCredentialRepository::new(connection))
            as Arc<dyn domain_platform::ApiCredentialRepository>
    })
    .await;
    clear(&connection).await;
    domain_platform::ports::run_node_group_contract(|| {
        let connection = connection.clone();
        Arc::new(PgNodeGroupRepository::new(connection))
            as Arc<dyn domain_platform::NodeGroupRepository>
    })
    .await;
    clear(&connection).await;
    domain_platform::ports::run_server_group_contract(|| {
        let connection = connection.clone();
        Arc::new(PgServerGroupRepository::new(connection))
            as Arc<dyn domain_platform::ServerGroupRepository>
    })
    .await;
    clear(&connection).await;
    domain_platform::ports::run_import_source_contract(|| {
        let connection = connection.clone();
        Arc::new(PgImportSourceRepository::new(connection))
            as Arc<dyn domain_platform::ImportSourceRepository>
    })
    .await;
    clear(&connection).await;
    domain_platform::ports::run_datacenter_contract(|| {
        let connection = connection.clone();
        Arc::new(PgDatacenterRepository::new(connection))
            as Arc<dyn domain_platform::DatacenterRepository>
    })
    .await;
    clear(&connection).await;
    domain_platform::ports::run_baremetal_contract(|| {
        let connection = connection.clone();
        Arc::new(PgBaremetalRepository::new(connection))
            as Arc<dyn domain_platform::BaremetalRepository>
    })
    .await;
    clear(&connection).await;
    domain_platform::ports::run_load_balancer_contract(|| {
        let connection = connection.clone();
        Arc::new(PgLoadBalancerRepository::new(connection))
            as Arc<dyn domain_platform::LoadBalancerRepository>
    })
    .await;
    clear(&connection).await;
    domain_platform::ports::run_passthrough_device_contract(|| {
        let connection = connection.clone();
        Arc::new(PgPassthroughDeviceRepository::new(connection))
            as Arc<dyn domain_platform::PassthroughDeviceRepository>
    })
    .await;
    clear(&connection).await;
    domain_platform::ports::run_notice_contract(|| {
        let connection = connection.clone();
        Arc::new(PgNoticeRepository::new(connection)) as Arc<dyn domain_platform::NoticeRepository>
    })
    .await;
    clear(&connection).await;
    domain_platform::ports::run_email_template_contract(|| {
        let connection = connection.clone();
        Arc::new(PgEmailTemplateRepository::new(connection))
            as Arc<dyn domain_platform::EmailTemplateRepository>
    })
    .await;
    clear(&connection).await;
    domain_platform::ports::run_recipe_contract(|| {
        let connection = connection.clone();
        Arc::new(PgRecipeRepository::new(connection)) as Arc<dyn domain_platform::RecipeRepository>
    })
    .await;
    clear(&connection).await;
    domain_platform::ports::run_panel_settings_contract(|| {
        let connection = connection.clone();
        Arc::new(PgPanelSettingsRepository::new(connection))
            as Arc<dyn domain_platform::PanelSettingsRepository>
    })
    .await;
    clear(&connection).await;
    domain_platform::ports::run_hook_contract(|| {
        let connection = connection.clone();
        Arc::new(PgHookRepository::new(connection)) as Arc<dyn domain_platform::HookRepository>
    })
    .await;
    clear(&connection).await;
    domain_platform::ports::run_high_availability_contract(|| {
        let connection = connection.clone();
        Arc::new(PgHighAvailabilityRepository::new(connection))
            as Arc<dyn domain_platform::HighAvailabilityRepository>
    })
    .await;
}

#[tokio::test]
async fn pg_dns_repositories_honour_the_contract() {
    use persistence::{PgDnsServerRepository, PgDnsZoneRepository, PgDomainForwardingRepository};

    let connection = connect_locked().await;

    clear(&connection).await;
    domain_networking::ports::run_dns_server_contract(|| {
        let connection = connection.clone();
        Arc::new(PgDnsServerRepository::new(connection))
            as Arc<dyn domain_networking::DnsServerRepository>
    })
    .await;
    clear(&connection).await;
    domain_networking::ports::run_dns_zone_contract(|| {
        let connection = connection.clone();
        Arc::new(PgDnsZoneRepository::new(connection))
            as Arc<dyn domain_networking::DnsZoneRepository>
    })
    .await;
    clear(&connection).await;
    domain_networking::ports::run_domain_forwarding_contract(|| {
        let connection = connection.clone();
        Arc::new(PgDomainForwardingRepository::new(connection))
            as Arc<dyn domain_networking::DomainForwardingRepository>
    })
    .await;
}

#[tokio::test]
async fn pg_mount_repository_honours_the_contract() {
    let connection = connect_locked().await;

    clear(&connection).await;
    domain_mounts::ports::run_mount_contract(|| {
        let connection = connection.clone();
        Arc::new(persistence::PgMountRepository::new(connection))
            as Arc<dyn domain_mounts::MountRepository>
    })
    .await;
}
