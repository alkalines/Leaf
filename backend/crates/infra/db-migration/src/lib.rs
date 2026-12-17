//! `SeaORM` migrations for every panel table.

use sea_orm_migration::prelude::*;
pub mod m20261215_000001_panel_tables;
pub mod m20261216_000001_web_interface;
pub mod m20261216_000002_repair_web_interface;

/// Every migration, in the order they apply.
pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m20261215_000001_panel_tables::Migration),
            Box::new(m20261216_000001_web_interface::Migration),
            Box::new(m20261216_000002_repair_web_interface::Migration),
        ]
    }
}
