//! Backups: destinations, plans, backup records, rotation, and history.

pub mod backup;
pub mod destination;
pub mod ports;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use backup::{
    Backup, BackupHistoryEntry, BackupStatus, ChainMember, PanelDatabaseBackup, plan_rotation,
};
pub use destination::{
    BackupCredentials, BackupId, BackupPlan, BackupPlanId, BackupServer, BackupServerId,
    BackupServerKind, BackupType, ConnectivityResult,
};
pub use ports::{BackupPlanRepository, BackupRepository, BackupServerRepository};

#[cfg(feature = "fakes")]
#[cfg(test)]
mod contract_tests {
    use std::sync::Arc;

    use super::fakes::{
        InMemoryBackupPlanRepository, InMemoryBackupRepository, InMemoryBackupServerRepository,
    };
    use super::ports::{
        BackupPlanRepository, BackupRepository, BackupServerRepository, run_backup_contract,
        run_backup_plan_contract, run_backup_server_contract,
    };

    #[tokio::test]
    async fn in_memory_backup_server_repository_honours_the_contract() {
        run_backup_server_contract(|| {
            Arc::new(InMemoryBackupServerRepository::default()) as Arc<dyn BackupServerRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_backup_plan_repository_honours_the_contract() {
        run_backup_plan_contract(|| {
            Arc::new(InMemoryBackupPlanRepository::default()) as Arc<dyn BackupPlanRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_backup_repository_honours_the_contract() {
        run_backup_contract(|| {
            Arc::new(InMemoryBackupRepository::default()) as Arc<dyn BackupRepository>
        })
        .await;
    }
}
