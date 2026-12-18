//! Database-backed contract tests for the database host and server database
//! repositories, behind the `db-tests` feature.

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

async fn clear(connection: &DatabaseConnection) {
    for table in ["server_databases", "database_hosts"] {
        connection
            .execute_unprepared(&format!("DELETE FROM {table}"))
            .await
            .unwrap_or_else(|error| panic!("clearing {table}: {error}"));
    }
}

#[tokio::test]
async fn pg_database_repositories_honour_the_contract() {
    use persistence::{PgDatabaseHostRepository, PgServerDatabaseRepository};

    let connection = connect_locked().await;

    clear(&connection).await;
    domain_databases::ports::run_database_host_contract(|| {
        let connection = connection.clone();
        Arc::new(PgDatabaseHostRepository::new(connection))
            as Arc<dyn domain_databases::DatabaseHostRepository>
    })
    .await;
    clear(&connection).await;
    domain_databases::ports::run_server_database_contract(|| {
        let connection = connection.clone();
        Arc::new(PgServerDatabaseRepository::new(connection))
            as Arc<dyn domain_databases::ServerDatabaseRepository>
    })
    .await;
    clear(&connection).await;
}
