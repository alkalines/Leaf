//! Applies the panel migrations, then the job tables `apalis-postgres` owns.

use anyhow::Context;
use db_migration::Migrator;
use sea_orm::Database;
use sea_orm_migration::MigratorTrait;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    leaf_telemetry::init();

    let database_url = std::env::var("DATABASE_URL")
        .context("DATABASE_URL is not set; run this through `just migrate`")?;

    let connection = Database::connect(&database_url)
        .await
        .context("connecting to the database")?;

    Migrator::up(&connection, None)
        .await
        .context("applying the panel migrations")?;

    run_apalis_migrations(&database_url).await?;

    tracing::info!("migrations applied");
    Ok(())
}

/// Apply the apalis-postgres migrations through its own sqlx migrator.
///
/// Its schema (`apalis`), job table and functions belong to that crate, so this
/// reuses its migrator instead of copying the SQL into the panel migration set.
async fn run_apalis_migrations(database_url: &str) -> anyhow::Result<()> {
    let pool = sea_orm::sqlx::postgres::PgPoolOptions::new()
        .connect(database_url)
        .await
        .context("opening a sqlx pool for the apalis migrations")?;

    apalis_postgres::PostgresStorage::<()>::migrations()
        .run(&pool)
        .await
        .context("applying the apalis-postgres migrations")?;

    Ok(())
}
