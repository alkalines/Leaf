//! In-memory doubles for the operations repository ports, behind the `fakes` feature.

use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};

use crate::activity::{ActivityFilter, ActivityRecord, ActivityRepository};
use crate::monitoring::{Alert, AuditLogEntry, AuditLogFilter, MonitoringSample};
use crate::ports::{AuditLogRepository, MonitoringRepository, TaskRepository};
use crate::task::WebhookId;
use crate::task::{AlertId, Task, TaskFilter, TaskId, TaskSubject};
use crate::webhook::{Webhook, WebhookDelivery, WebhookRepository};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A [`TaskRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryTaskRepository {
    tasks: Mutex<Vec<Task>>,
}

#[async_trait]
impl TaskRepository for InMemoryTaskRepository {
    async fn create(&self, task: &Task) -> Result<(), DomainError> {
        let mut tasks = lock(&self.tasks);
        if tasks.iter().any(|stored| stored.id() == task.id()) {
            return Err(DomainError::conflict("task already exists"));
        }
        tasks.push(task.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: TaskId) -> Result<Option<Task>, DomainError> {
        Ok(lock(&self.tasks)
            .iter()
            .find(|task| task.id() == id)
            .cloned())
    }

    async fn update(&self, task: &Task) -> Result<(), DomainError> {
        let mut tasks = lock(&self.tasks);
        let stored = tasks
            .iter_mut()
            .find(|stored| stored.id() == task.id())
            .ok_or_else(|| DomainError::not_found("task"))?;
        *stored = task.clone();
        Ok(())
    }

    async fn list(&self, filter: &TaskFilter) -> Result<Vec<Task>, DomainError> {
        let mut tasks: Vec<Task> = lock(&self.tasks)
            .iter()
            .filter(|task| filter.matches(task))
            .cloned()
            .collect();
        tasks.sort_by_key(Task::created_at);
        Ok(tasks)
    }

    async fn next_queued_for(&self, subject: TaskSubject) -> Result<Option<Task>, DomainError> {
        let mut queued: Vec<Task> = lock(&self.tasks)
            .iter()
            .filter(|task| {
                task.subject() == subject && task.status() == crate::task::TaskStatus::Queued
            })
            .cloned()
            .collect();
        queued.sort_by_key(Task::created_at);
        Ok(queued.into_iter().next())
    }
}

/// An [`AuditLogRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryAuditLogRepository {
    entries: Mutex<Vec<AuditLogEntry>>,
}

#[async_trait]
impl AuditLogRepository for InMemoryAuditLogRepository {
    async fn append(&self, entry: &AuditLogEntry) -> Result<(), DomainError> {
        lock(&self.entries).push(entry.clone());
        Ok(())
    }

    async fn list(&self, filter: &AuditLogFilter) -> Result<Vec<AuditLogEntry>, DomainError> {
        let mut entries: Vec<AuditLogEntry> = lock(&self.entries)
            .iter()
            .filter(|entry| filter.matches(entry))
            .cloned()
            .collect();
        entries.sort_by_key(AuditLogEntry::at);
        Ok(entries)
    }

    async fn prune_before(&self, cutoff: jiff::Timestamp) -> Result<u64, DomainError> {
        let mut entries = lock(&self.entries);
        let before = entries.len();
        entries.retain(|entry| entry.at() >= cutoff);
        Ok((before - entries.len()) as u64)
    }
}

/// The in-memory state behind [`InMemoryMonitoringRepository`].
#[derive(Debug, Default)]
struct MonitoringStore {
    samples: Vec<MonitoringSample>,
    alerts: Vec<Alert>,
}

/// A [`MonitoringRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryMonitoringRepository {
    store: Mutex<MonitoringStore>,
}

#[async_trait]
impl MonitoringRepository for InMemoryMonitoringRepository {
    async fn append_sample(&self, sample: &MonitoringSample) -> Result<(), DomainError> {
        lock(&self.store).samples.push(sample.clone());
        Ok(())
    }

    async fn list_node_samples(
        &self,
        node_id: NodeId,
        metric: &str,
        from: jiff::Timestamp,
        to: jiff::Timestamp,
    ) -> Result<Vec<MonitoringSample>, DomainError> {
        let mut samples: Vec<MonitoringSample> = lock(&self.store)
            .samples
            .iter()
            .filter(|sample| {
                sample.node_id() == Some(node_id)
                    && sample.metric() == metric
                    && sample.at() >= from
                    && sample.at() <= to
            })
            .cloned()
            .collect();
        samples.sort_by_key(MonitoringSample::at);
        Ok(samples)
    }

    async fn list_server_samples(
        &self,
        server_id: ServerId,
        metric: &str,
        from: jiff::Timestamp,
        to: jiff::Timestamp,
    ) -> Result<Vec<MonitoringSample>, DomainError> {
        let mut samples: Vec<MonitoringSample> = lock(&self.store)
            .samples
            .iter()
            .filter(|sample| {
                sample.server_id() == Some(server_id)
                    && sample.metric() == metric
                    && sample.at() >= from
                    && sample.at() <= to
            })
            .cloned()
            .collect();
        samples.sort_by_key(MonitoringSample::at);
        Ok(samples)
    }

    async fn save_alert(&self, alert: &Alert) -> Result<(), DomainError> {
        let mut store = lock(&self.store);
        store.alerts.retain(|stored| stored.id() != alert.id());
        store.alerts.push(alert.clone());
        Ok(())
    }

    async fn find_alert(&self, id: AlertId) -> Result<Option<Alert>, DomainError> {
        Ok(lock(&self.store)
            .alerts
            .iter()
            .find(|alert| alert.id() == id)
            .cloned())
    }

    async fn list_alerts(&self, since: Option<jiff::Timestamp>) -> Result<Vec<Alert>, DomainError> {
        let mut alerts: Vec<Alert> = lock(&self.store)
            .alerts
            .iter()
            .filter(|alert| since.is_none_or(|cutoff| alert.raised_at() >= cutoff))
            .cloned()
            .collect();
        alerts.sort_by_key(Alert::raised_at);
        Ok(alerts)
    }
}

/// An [`ActivityRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryActivityRepository {
    records: Mutex<Vec<ActivityRecord>>,
}

#[async_trait]
impl ActivityRepository for InMemoryActivityRepository {
    async fn append(&self, record: &ActivityRecord) -> Result<(), DomainError> {
        lock(&self.records).push(record.clone());
        Ok(())
    }

    async fn list(&self, filter: &ActivityFilter) -> Result<Vec<ActivityRecord>, DomainError> {
        let mut records: Vec<ActivityRecord> = lock(&self.records)
            .iter()
            .filter(|record| filter.matches(record))
            .cloned()
            .collect();
        records.sort_by_key(ActivityRecord::at);
        Ok(records)
    }

    async fn prune_before(&self, cutoff: jiff::Timestamp) -> Result<u64, DomainError> {
        let mut records = lock(&self.records);
        let before = records.len();
        records.retain(|record| record.at() >= cutoff);
        Ok((before - records.len()) as u64)
    }
}

/// A [`WebhookRepository`] that keeps configurations and deliveries in memory.
#[derive(Debug, Default)]
pub struct InMemoryWebhookRepository {
    webhooks: Mutex<Vec<Webhook>>,
    deliveries: Mutex<Vec<WebhookDelivery>>,
}

#[async_trait]
impl WebhookRepository for InMemoryWebhookRepository {
    async fn create(&self, webhook: &Webhook) -> Result<(), DomainError> {
        lock(&self.webhooks).push(webhook.clone());
        Ok(())
    }

    async fn update(&self, webhook: &Webhook) -> Result<(), DomainError> {
        let mut webhooks = lock(&self.webhooks);
        let Some(existing) = webhooks.iter_mut().find(|item| item.id() == webhook.id()) else {
            return Err(DomainError::not_found("webhook"));
        };
        *existing = webhook.clone();
        Ok(())
    }

    async fn find(&self, id: WebhookId) -> Result<Option<Webhook>, DomainError> {
        Ok(lock(&self.webhooks)
            .iter()
            .find(|item| item.id() == id)
            .cloned())
    }

    async fn list(&self, include_deleted: bool) -> Result<Vec<Webhook>, DomainError> {
        Ok(lock(&self.webhooks)
            .iter()
            .filter(|item| include_deleted || item.deleted_at().is_none())
            .cloned()
            .collect())
    }

    async fn record_delivery(&self, delivery: &WebhookDelivery) -> Result<(), DomainError> {
        lock(&self.deliveries).push(delivery.clone());
        Ok(())
    }

    async fn list_deliveries(
        &self,
        webhook_id: WebhookId,
    ) -> Result<Vec<WebhookDelivery>, DomainError> {
        Ok(lock(&self.deliveries)
            .iter()
            .filter(|delivery| delivery.webhook_id == webhook_id)
            .cloned()
            .collect())
    }

    async fn prune_deliveries(&self, cutoff: jiff::Timestamp) -> Result<u64, DomainError> {
        let mut deliveries = lock(&self.deliveries);
        let before = deliveries.len();
        deliveries.retain(|delivery| delivery.attempted_at >= cutoff);
        Ok((before - deliveries.len()) as u64)
    }
}
