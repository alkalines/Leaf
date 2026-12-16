//! Operations: tasks, bulk operations, audit logs, monitoring samples, and alerts.

pub mod monitoring;
pub mod ports;
pub mod task;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use monitoring::{
    Alert, AlertKind, AlertSeverity, AuditLogEntry, AuditLogFilter, AuditLogKind,
    AutoSuspendOutcome, CpuAutoSuspendPolicy, MonitoringSample,
};
pub use ports::{AuditLogRepository, MonitoringRepository, TaskRepository};
pub use task::{
    AlertId, AuditLogId, BulkAction, BulkOperationReport, MonitoringSampleId, Task, TaskFilter,
    TaskId, TaskStatus, TaskSubject, TaskType,
};

#[cfg(feature = "fakes")]
#[cfg(test)]
mod contract_tests {
    use std::sync::Arc;

    use super::fakes::{
        InMemoryAuditLogRepository, InMemoryMonitoringRepository, InMemoryTaskRepository,
    };
    use super::ports::{
        AuditLogRepository, MonitoringRepository, TaskRepository, run_audit_log_contract,
        run_monitoring_contract, run_task_contract,
    };

    #[tokio::test]
    async fn in_memory_task_repository_honours_the_contract() {
        run_task_contract(|| {
            Arc::new(InMemoryTaskRepository::default()) as Arc<dyn TaskRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_audit_log_repository_honours_the_contract() {
        run_audit_log_contract(|| {
            Arc::new(InMemoryAuditLogRepository::default()) as Arc<dyn AuditLogRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_monitoring_repository_honours_the_contract() {
        run_monitoring_contract(|| {
            Arc::new(InMemoryMonitoringRepository::default()) as Arc<dyn MonitoringRepository>
        })
        .await;
    }
}
