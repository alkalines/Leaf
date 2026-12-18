//! Operations: tasks, bulk operations, monitoring samples, and alerts.

pub mod monitoring;
pub mod ports;
pub mod task;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use monitoring::{
    Alert, AlertKind, AlertSeverity, AutoSuspendOutcome, CpuAutoSuspendPolicy, MonitoringSample,
};
pub use ports::{MonitoringRepository, TaskRepository};
pub use task::{
    AlertId, BulkAction, BulkOperationReport, MonitoringSampleId, Task, TaskFilter, TaskId,
    TaskStatus, TaskSubject, TaskType,
};

#[cfg(feature = "fakes")]
#[cfg(test)]
mod contract_tests {
    use std::sync::Arc;

    use super::fakes::{InMemoryMonitoringRepository, InMemoryTaskRepository};
    use super::ports::{
        MonitoringRepository, TaskRepository, run_monitoring_contract, run_task_contract,
    };

    #[tokio::test]
    async fn in_memory_task_repository_honours_the_contract() {
        run_task_contract(|| {
            Arc::new(InMemoryTaskRepository::default()) as Arc<dyn TaskRepository>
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
