//! Backups: destinations, plans, backup records, rotation, and history.

pub mod backup;
pub mod cron;
pub mod destination;
#[cfg(feature = "fakes")]
pub mod fakes;
pub mod host;
pub mod ports;
pub mod restore;
pub mod source;
pub mod upload;

pub use backup::{
    Backup, BackupHistoryEntry, BackupStatus, ChainMember, PanelDatabaseBackup, plan_rotation,
    plan_rotation_with_chains,
};
pub use destination::{
    BackupCredentials, BackupHostId, BackupId, BackupPlan, BackupPlanId, BackupPriority,
    BackupScheme, BackupServer, BackupServerId, BackupServerKind, BackupType, ConnectivityResult,
    RestoreId,
};
pub use host::{
    BackupHost, BackupHostSchema, BackupSettings, BackupThrottle, DEFAULT_PRUNE_AGE_SECONDS,
    eligible_hosts, is_secret_configuration_key, redact_configuration,
};
pub use ports::{
    BackupArchiveTransport, BackupHostRepository, BackupPlanRepository, BackupRepository,
    BackupServerRepository, BackupSettingsRepository, PendingUploadRepository, RestoreRepository,
    ScheduledBackup,
};
pub use restore::{RestoreRecord, RestoreStatus};
pub use source::{ArchiveUrl, HostResolver, is_public_address};
pub use upload::PendingUpload;

#[cfg(feature = "fakes")]
#[cfg(test)]
mod contract_tests {
    use std::sync::Arc;

    use super::fakes::{
        InMemoryBackupHostRepository, InMemoryBackupPlanRepository, InMemoryBackupRepository,
        InMemoryBackupServerRepository, InMemoryBackupSettingsRepository,
        InMemoryPendingUploadRepository, InMemoryRestoreRepository,
    };
    use super::ports::{
        BackupHostRepository, BackupPlanRepository, BackupRepository, BackupServerRepository,
        BackupSettingsRepository, PendingUploadRepository, RestoreRepository, run_backup_contract,
        run_backup_host_contract, run_backup_plan_contract, run_backup_server_contract,
        run_backup_settings_contract, run_pending_upload_contract, run_restore_contract,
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

    #[tokio::test]
    async fn in_memory_backup_host_repository_honours_the_contract() {
        run_backup_host_contract(|| {
            Arc::new(InMemoryBackupHostRepository::default()) as Arc<dyn BackupHostRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_backup_settings_repository_honours_the_contract() {
        run_backup_settings_contract(|| {
            Arc::new(InMemoryBackupSettingsRepository::default())
                as Arc<dyn BackupSettingsRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_restore_repository_honours_the_contract() {
        run_restore_contract(|| {
            Arc::new(InMemoryRestoreRepository::default()) as Arc<dyn RestoreRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_pending_upload_repository_honours_the_contract() {
        run_pending_upload_contract(|| {
            Arc::new(InMemoryPendingUploadRepository::default()) as Arc<dyn PendingUploadRepository>
        })
        .await;
    }
}
