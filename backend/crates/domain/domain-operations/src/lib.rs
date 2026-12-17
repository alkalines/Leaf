//! Operations: tasks, bulk operations, audit logs, monitoring samples, and alerts.

pub mod activity;
pub mod monitoring;
pub mod ports;
pub mod task;
pub mod webhook;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use activity::{
    ActivityFilter, ActivityRecord, ActivityRepository, ActivitySubject, ActivitySubjectKind,
    run_activity_contract,
};
pub use monitoring::{
    Alert, AlertKind, AlertSeverity, AuditLogEntry, AuditLogFilter, AuditLogKind,
    AutoSuspendOutcome, CpuAutoSuspendPolicy, MonitoringSample,
};
pub use ports::{AuditLogRepository, MonitoringRepository, TaskRepository};
pub use task::{
    ActivityId, AlertId, AuditLogId, BulkAction, BulkOperationReport, MonitoringSampleId, Task,
    TaskFilter, TaskId, TaskStatus, TaskSubject, TaskType, WebhookDeliveryId, WebhookId,
};
pub use webhook::{
    GLOBAL_EVENTS, NewWebhook, SERVER_EVENTS, Webhook, WebhookDelivery, WebhookRepository,
    WebhookScope, endpoint_host,
};

#[cfg(feature = "fakes")]
#[cfg(test)]
mod contract_tests {
    use std::sync::Arc;

    use super::activity::run_activity_contract;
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

    #[tokio::test]
    async fn in_memory_activity_repository_honours_the_contract() {
        run_activity_contract(|| async {
            Arc::new(super::fakes::InMemoryActivityRepository::default())
                as Arc<dyn super::activity::ActivityRepository>
        })
        .await;
    }
}
