//! Databases: administrator-defined hosts and server database provisioning.

pub mod database;
pub mod host;
pub mod ids;
pub mod naming;
pub mod ports;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use database::ServerDatabase;
pub use host::DatabaseHost;
pub use ids::{DatabaseHostId, ServerDatabaseId};
pub use ports::{DatabaseHostRepository, ServerDatabaseRepository};

#[cfg(feature = "fakes")]
#[cfg(test)]
mod contract_tests {
    use std::sync::Arc;

    use super::fakes::{InMemoryDatabaseHostRepository, InMemoryServerDatabaseRepository};
    use super::ports::{
        DatabaseHostRepository, ServerDatabaseRepository, run_database_host_contract,
        run_server_database_contract,
    };

    #[tokio::test]
    async fn in_memory_database_host_repository_honours_the_contract() {
        run_database_host_contract(|| {
            Arc::new(InMemoryDatabaseHostRepository::default()) as Arc<dyn DatabaseHostRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_server_database_repository_honours_the_contract() {
        run_server_database_contract(|| {
            Arc::new(InMemoryServerDatabaseRepository::default())
                as Arc<dyn ServerDatabaseRepository>
        })
        .await;
    }
}
