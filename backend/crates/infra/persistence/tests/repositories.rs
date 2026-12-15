//! Database-backed contract tests.
//!
//! Each test runs against the dev Postgres from `just dev-db`. The suites share
//! one database, so each test takes a Postgres advisory lock before touching it:
//! they then run one at a time, and the lock is released when the connection
//! closes, even on failure.

#![cfg(feature = "db-tests")]

use std::sync::Arc;

use sea_orm::{ConnectionTrait, Database, DatabaseConnection};

/// The advisory lock every database test holds, so the suites never interleave.
///
/// An arbitrary but stable number: the point is that all of them pick the same
/// one.
const CONTRACT_LOCK: i64 = 8_412_119;

/// Open the dev database, wait for the contract lock, and empty the tables.
///
/// `just test-db` points `DATABASE_URL` at the dev database.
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

/// Empty the panel tables, in foreign-key order.
async fn clear(connection: &DatabaseConnection) {
    for table in ["power_actions", "allocations", "servers", "nodes", "users"] {
        connection
            .execute_unprepared(&format!("DELETE FROM {table}"))
            .await
            .unwrap_or_else(|error| panic!("clearing {table}: {error}"));
    }
}

#[tokio::test]
async fn pg_user_repository_honours_the_contract() {
    use persistence::PgUserRepository;

    let connection = connect_locked().await;

    domain_users::repository::run_contract(|| {
        let connection = connection.clone();

        async move {
            clear(&connection).await;
            Arc::new(PgUserRepository::new(connection)) as Arc<dyn domain_users::UserRepository>
        }
    })
    .await;
}

#[tokio::test]
async fn pg_node_repository_honours_the_contract() {
    use persistence::PgNodeRepository;

    let connection = connect_locked().await;

    domain_nodes::repository::run_contract(|| {
        let connection = connection.clone();

        async move {
            clear(&connection).await;
            Arc::new(PgNodeRepository::new(connection)) as Arc<dyn domain_nodes::NodeRepository>
        }
    })
    .await;
}

#[tokio::test]
async fn pg_server_repository_honours_the_contract() {
    use domain_servers::repository::Seed;
    use leaf_kernel::id::{NodeId, UserId};
    use persistence::PgServerRepository;

    let connection = connect_locked().await;

    domain_servers::repository::run_contract(|| {
        let connection = connection.clone();

        async move {
            clear(&connection).await;

            let seed = Seed {
                owner: UserId::new(),
                other_owner: UserId::new(),
                node: NodeId::new(),
                other_node: NodeId::new(),
            };

            // `servers` has foreign keys to `users` and `nodes`, so the rows a
            // case points at must exist before its first insert.
            insert_owner_and_node(&connection, seed.owner, seed.node).await;
            insert_owner_and_node(&connection, seed.other_owner, seed.other_node).await;

            let repository: Arc<dyn domain_servers::ServerRepository> =
                Arc::new(PgServerRepository::new(connection));

            (repository, seed)
        }
    })
    .await;
}

/// Insert the user and node a server case references.
async fn insert_owner_and_node(
    connection: &DatabaseConnection,
    owner: leaf_kernel::id::UserId,
    node: leaf_kernel::id::NodeId,
) {
    connection
        .execute_unprepared(&format!(
            "INSERT INTO users (id, email, password_hash, is_admin) \
             VALUES ('{}', '{owner}@contract.test', '$argon2id$hash', false)",
            owner.as_uuid()
        ))
        .await
        .expect("inserting the contract owner");

    connection
        .execute_unprepared(&format!(
            "INSERT INTO nodes (id, name, hostname, port, location, status) \
             VALUES ('{}', 'contract-node-{}', '10.0.0.9', 9090, 'rack-a', 'offline')",
            node.as_uuid(),
            node.as_uuid()
        ))
        .await
        .expect("inserting the contract node");
}
