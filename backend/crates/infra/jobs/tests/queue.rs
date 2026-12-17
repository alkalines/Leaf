//! Database-backed contract tests for `JobQueue`.
//!
//! Runs against the dev Postgres from `just dev-db`, under the same advisory lock
//! the repository suites take, so nothing interleaves.

#![cfg(feature = "db-tests")]

use std::sync::Arc;

use apalis_postgres::PgPool;
use domain_servers::job::{Job, JobQueue, run_contract};
use jobs::ApalisJobQueue;

/// The same lock the repository suites use: all database tests share one database.
const CONTRACT_LOCK: i64 = 8_412_119;

async fn connect_locked() -> PgPool {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL is set by `just test-db`");

    let pool = PgPool::connect(&url)
        .await
        .expect("the dev database accepts connections");

    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(CONTRACT_LOCK)
        .execute(&pool)
        .await
        .expect("taking the contract lock");

    pool
}

async fn clear(pool: &PgPool) {
    sqlx::query("DELETE FROM apalis.jobs")
        .execute(pool)
        .await
        .expect("clearing the job table");
}

#[tokio::test]
async fn apalis_queue_honours_the_contract() {
    let pool = connect_locked().await;
    let queue: Arc<dyn JobQueue> = Arc::new(
        ApalisJobQueue::new(pool.clone())
            .await
            .expect("the queue installs its schema"),
    );

    run_contract(move || Arc::clone(&queue)).await;
}

#[tokio::test]
async fn an_enqueued_job_is_stored_in_the_database() {
    let pool = connect_locked().await;
    clear(&pool).await;

    let queue = ApalisJobQueue::new(pool.clone())
        .await
        .expect("the queue installs its schema");
    queue
        .enqueue(Job::Delete {
            server_id: leaf_kernel::id::ServerId::new(),
        })
        .await
        .expect("the queue accepts a job");

    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM apalis.jobs")
        .fetch_one(&pool)
        .await
        .expect("counting the jobs");

    assert_eq!(stored, 1);
}

#[tokio::test]
async fn every_job_shape_survives_the_round_trip_through_postgres() {
    let pool = connect_locked().await;
    clear(&pool).await;

    let queue = ApalisJobQueue::new(pool.clone())
        .await
        .expect("the queue installs its schema");

    let server = {
        let spec = domain_servers::ServerSpec::builder()
            .cores(2)
            .memory_mb(1024)
            .disk_gb(10)
            .image("images:alpine/3.22")
            .build()
            .expect("a valid spec");

        domain_servers::Server::new(
            leaf_kernel::id::ServerId::new(),
            domain_servers::ServerOwner::User(leaf_kernel::id::UserId::new()),
            leaf_kernel::id::NodeId::new(),
            "round-trip".to_owned(),
            domain_servers::ServerKind::Container,
            spec,
        )
        .expect("a valid server")
    };

    queue
        .enqueue(Job::Provision { server })
        .await
        .expect("the queue accepts a provision job");
    queue
        .enqueue(Job::Power {
            server_id: leaf_kernel::id::ServerId::new(),
            action: domain_servers::PowerAction::Restart,
        })
        .await
        .expect("the queue accepts a power job");

    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM apalis.jobs")
        .fetch_one(&pool)
        .await
        .expect("counting the jobs");

    assert_eq!(stored, 2);
}
