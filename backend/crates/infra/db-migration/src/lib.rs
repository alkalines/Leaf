//! `SeaORM` migrations for every panel table.

use sea_orm_migration::prelude::*;
pub mod m20261215_000001_panel_tables;
pub mod m20261216_000001_web_interface;
pub mod m20261216_000002_repair_web_interface;
pub mod m20261216_000003_parity_tables;
pub mod m20261217_000001_access_tables;
pub mod m20261218_000001_security_tables;
pub mod m20261219_000001_node_capacity;
pub mod m20261220_000001_audit_ledger;
pub mod m20261220_000002_activity_logs;
pub mod m20261220_000002_webhooks;
pub mod m20261220_000003_server_limits;
pub mod m20261220_000004_server_description;
pub mod m20261220_000005_allocation_attributes;
pub mod m20261220_000006_server_metadata;
pub mod m20261220_000007_node_capacity;
pub mod m20261220_000008_allocation_alias;
pub mod m20261220_000009_transfers;
pub mod m20261220_000010_eggs;
pub mod m20261220_000011_mounts;
pub mod m20261220_000012_database_hosts;
pub mod m20261220_000013_schedules;
pub mod m20261220_000014_notifications;
pub mod m20261220_000017_backups;
pub mod m20261220_000018_node_connection;
pub mod m20261220_000019_node_credentials;
pub mod m20261220_000021_egg_catalog;
pub mod m20261220_000022_server_startup;
pub mod m20261220_000023_restore_lifecycle;
pub mod m20261221_000001_schedule_processing;
pub mod m20261221_000002_transfer_batches;
pub mod m20261221_000003_server_suspended_status;
pub mod m20261221_000003_transfer_dispatch_and_batch_selection;
pub mod m20261222_000001_pending_uploads;
pub mod m20261223_000001_backup_plan_fields;
pub mod m20261224_000001_node_readings;
pub mod m20261225_000001_unify_audit_logs;
pub mod m20261226_000001_drop_distributions;
pub mod m20261227_000001_node_snapshot_inventory;
pub mod m20261227_000002_node_desired_config;
pub mod m20261228_000001_server_placement;
pub mod m20261228_000002_node_firewall_state;
pub mod m20261229_000001_node_identities;

/// Every migration, in the order they apply.
pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m20261215_000001_panel_tables::Migration),
            Box::new(m20261216_000001_web_interface::Migration),
            Box::new(m20261216_000002_repair_web_interface::Migration),
            Box::new(m20261216_000003_parity_tables::Migration),
            Box::new(m20261217_000001_access_tables::Migration),
            Box::new(m20261218_000001_security_tables::Migration),
            Box::new(m20261219_000001_node_capacity::Migration),
            Box::new(m20261220_000001_audit_ledger::Migration),
            Box::new(m20261220_000002_activity_logs::Migration),
            Box::new(m20261220_000002_webhooks::Migration),
            Box::new(m20261220_000003_server_limits::Migration),
            Box::new(m20261220_000004_server_description::Migration),
            Box::new(m20261220_000005_allocation_attributes::Migration),
            Box::new(m20261220_000006_server_metadata::Migration),
            Box::new(m20261220_000007_node_capacity::Migration),
            Box::new(m20261220_000008_allocation_alias::Migration),
            Box::new(m20261220_000009_transfers::Migration),
            Box::new(m20261220_000010_eggs::Migration),
            Box::new(m20261220_000011_mounts::Migration),
            Box::new(m20261220_000012_database_hosts::Migration),
            Box::new(m20261220_000013_schedules::Migration),
            Box::new(m20261220_000014_notifications::Migration),
            Box::new(m20261220_000017_backups::Migration),
            Box::new(m20261220_000018_node_connection::Migration),
            Box::new(m20261220_000019_node_credentials::Migration),
            Box::new(m20261220_000021_egg_catalog::Migration),
            Box::new(m20261220_000022_server_startup::Migration),
            Box::new(m20261220_000023_restore_lifecycle::Migration),
            Box::new(m20261221_000001_schedule_processing::Migration),
            Box::new(m20261221_000002_transfer_batches::Migration),
            Box::new(m20261221_000003_server_suspended_status::Migration),
            Box::new(m20261221_000003_transfer_dispatch_and_batch_selection::Migration),
            Box::new(m20261222_000001_pending_uploads::Migration),
            Box::new(m20261223_000001_backup_plan_fields::Migration),
            Box::new(m20261224_000001_node_readings::Migration),
            Box::new(m20261225_000001_unify_audit_logs::Migration),
            Box::new(m20261226_000001_drop_distributions::Migration),
            Box::new(m20261227_000001_node_snapshot_inventory::Migration),
            Box::new(m20261227_000002_node_desired_config::Migration),
            Box::new(m20261228_000001_server_placement::Migration),
            Box::new(m20261228_000002_node_firewall_state::Migration),
            Box::new(m20261229_000001_node_identities::Migration),
        ]
    }
}
