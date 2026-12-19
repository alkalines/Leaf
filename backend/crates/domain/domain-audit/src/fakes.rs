//! In-memory doubles for the audit ports, behind the `fakes` feature.

use std::cmp::Reverse;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{AuditEntryId, IntentId};

use crate::activity::{ActivityDraft, ActivityEntry, ActivityPage, ActivityQuery, ActivityScope};
use crate::entry::{AuditDraft, AuditEntry};
use crate::event::AuditOutcome;
use crate::hash::{AuditIntegrityReport, verify_entries};
use crate::ports::{AuditContract, AuditRepository, AuditSink, AuditTransaction, AuditUnitOfWork};
use crate::query::{AuditPage, AuditQuery, AuditScope, MAX_QUERY_LIMIT};

#[derive(Debug, Clone, Default)]
struct AuditStore {
    entries: Vec<AuditEntry>,
    activities: Vec<ActivityEntry>,
    next_sequence: u64,
}

impl AuditStore {
    fn append(&mut self, draft: &AuditDraft) -> AuditEntry {
        if let Some(existing) = self
            .entries
            .iter()
            .find(|entry| entry.event_id() == draft.event_id())
        {
            return existing.clone();
        }

        let sequence = self.next_sequence.saturating_add(1);
        let prev_hash = self.entries.last().map(|entry| entry.hash().to_vec());
        let entry = AuditEntry::new(draft.clone(), sequence, jiff::Timestamp::now(), prev_hash);
        self.next_sequence = sequence;
        self.entries.push(entry.clone());
        entry
    }

    fn append_activity(&mut self, activity: &ActivityDraft) -> ActivityEntry {
        let entry = ActivityEntry::new(activity.clone());
        self.activities.push(entry.clone());
        entry
    }

    fn query_activity(&self, query: &ActivityQuery, scope: &ActivityScope) -> ActivityPage {
        let limit = query
            .limit
            .clamp(1, crate::activity::DEFAULT_ACTIVITY_LIMIT);
        let mut matching: Vec<ActivityEntry> = self
            .activities
            .iter()
            .filter(|entry| scope.allows(entry) && query.matches(entry))
            .map(|entry| scope.visible_entry(entry))
            .collect();
        matching.sort_by_key(|entry| Reverse(entry.occurred_at()));
        matching.truncate(limit);
        ActivityPage::new(matching)
    }

    fn prune_activity(&mut self, older_than: jiff::Timestamp) -> u64 {
        let before = self.activities.len();
        self.activities
            .retain(|entry| entry.occurred_at() >= older_than);
        u64::try_from(before - self.activities.len()).unwrap_or(u64::MAX)
    }

    fn query(&self, query: &AuditQuery, scope: &AuditScope) -> Result<AuditPage, DomainError> {
        scope.validate_query(query)?;
        let limit = query.limit.clamp(1, MAX_QUERY_LIMIT);

        let mut matching: Vec<&AuditEntry> = self
            .entries
            .iter()
            .filter(|entry| scope.allows(entry) && query.matches(entry))
            .filter(|entry| query.cursor.is_none_or(|cursor| entry.sequence() < cursor))
            .collect();
        matching.sort_by_key(|entry| Reverse(entry.sequence()));

        let has_more = matching.len() > limit;
        let entries: Vec<AuditEntry> = matching.into_iter().take(limit).cloned().collect();
        let next_cursor = if has_more {
            entries.last().map(AuditEntry::sequence)
        } else {
            None
        };

        Ok(AuditPage::new(entries, next_cursor))
    }

    fn find_by_intent(&self, intent_id: IntentId) -> Vec<AuditEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.intent_id() == Some(intent_id))
            .cloned()
            .collect()
    }

    fn pending_intents(&self, older_than: jiff::Timestamp) -> Vec<AuditEntry> {
        self.entries
            .iter()
            .filter(|entry| {
                entry.outcome() == AuditOutcome::Pending
                    && entry.intent_id().is_some()
                    && entry.occurred_at() <= older_than
            })
            .filter(|entry| {
                let intent_id = entry.intent_id();
                !self.entries.iter().any(|other| {
                    other.intent_id() == intent_id && other.outcome() != AuditOutcome::Pending
                })
            })
            .cloned()
            .collect()
    }
}

/// An [`AuditRepository`] that keeps entries in memory.
#[derive(Debug, Clone, Default)]
pub struct InMemoryAuditRepository {
    store: Arc<Mutex<AuditStore>>,
}

impl InMemoryAuditRepository {
    /// Create an empty repository.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, AuditStore> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn store_handle(&self) -> Arc<Mutex<AuditStore>> {
        Arc::clone(&self.store)
    }
}

#[async_trait]
impl AuditRepository for InMemoryAuditRepository {
    async fn append(&self, draft: &AuditDraft) -> Result<AuditEntry, DomainError> {
        Ok(self.lock().append(draft))
    }

    async fn find_by_id(&self, id: AuditEntryId) -> Result<Option<AuditEntry>, DomainError> {
        Ok(self
            .lock()
            .entries
            .iter()
            .find(|entry| entry.id() == id)
            .cloned())
    }

    async fn query(
        &self,
        query: &AuditQuery,
        scope: &AuditScope,
    ) -> Result<AuditPage, DomainError> {
        self.lock().query(query, scope)
    }

    async fn verify_integrity(&self) -> Result<AuditIntegrityReport, DomainError> {
        Ok(verify_entries(&self.lock().entries))
    }

    async fn find_by_intent(&self, intent_id: IntentId) -> Result<Vec<AuditEntry>, DomainError> {
        Ok(self.lock().find_by_intent(intent_id))
    }

    async fn pending_intents(
        &self,
        older_than: jiff::Timestamp,
    ) -> Result<Vec<AuditEntry>, DomainError> {
        Ok(self.lock().pending_intents(older_than))
    }

    async fn query_activity(
        &self,
        query: &ActivityQuery,
        scope: &ActivityScope,
    ) -> Result<ActivityPage, DomainError> {
        Ok(self.lock().query_activity(query, scope))
    }

    async fn prune_activity(&self, older_than: jiff::Timestamp) -> Result<u64, DomainError> {
        Ok(self.lock().prune_activity(older_than))
    }
}

/// A transaction over an in-memory audit store.
#[derive(Debug)]
pub struct InMemoryAuditTransaction {
    source: Arc<Mutex<AuditStore>>,
    staged: AuditStore,
    finished: bool,
}

#[async_trait]
impl AuditTransaction for InMemoryAuditTransaction {
    async fn append(&mut self, draft: &AuditDraft) -> Result<AuditEntry, DomainError> {
        if self.finished {
            return Err(DomainError::conflict("transaction is finished"));
        }
        Ok(self.staged.append(draft))
    }

    async fn append_activity(
        &mut self,
        activity: &ActivityDraft,
    ) -> Result<ActivityEntry, DomainError> {
        if self.finished {
            return Err(DomainError::conflict("transaction is finished"));
        }
        Ok(self.staged.append_activity(activity))
    }

    async fn commit(&mut self) -> Result<(), DomainError> {
        if self.finished {
            return Err(DomainError::conflict("transaction is finished"));
        }
        let mut store = self.source.lock().unwrap_or_else(PoisonError::into_inner);
        *store = self.staged.clone();
        self.finished = true;
        Ok(())
    }

    async fn rollback(&mut self) -> Result<(), DomainError> {
        self.finished = true;
        Ok(())
    }
}

/// An [`AuditUnitOfWork`] over an in-memory audit store.
#[derive(Debug, Clone)]
pub struct InMemoryAuditUnitOfWork {
    store: Arc<Mutex<AuditStore>>,
}

#[async_trait]
impl AuditUnitOfWork for InMemoryAuditUnitOfWork {
    async fn begin(&self) -> Result<Box<dyn AuditTransaction>, DomainError> {
        let staged = self
            .store
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        Ok(Box::new(InMemoryAuditTransaction {
            source: Arc::clone(&self.store),
            staged,
            finished: false,
        }))
    }
}

/// An [`AuditSink`] backed by an in-memory repository.
#[derive(Debug, Clone)]
pub struct InMemoryAuditSink {
    repository: InMemoryAuditRepository,
}

#[async_trait]
impl AuditSink for InMemoryAuditSink {
    async fn append(&self, draft: &AuditDraft) -> Result<AuditEntry, DomainError> {
        self.repository.append(draft).await
    }

    async fn append_in(
        &self,
        transaction: &mut dyn AuditTransaction,
        draft: &AuditDraft,
    ) -> Result<AuditEntry, DomainError> {
        transaction.append(draft).await
    }

    async fn append_with_activity(
        &self,
        draft: &AuditDraft,
        activity: Option<&ActivityDraft>,
    ) -> Result<AuditEntry, DomainError> {
        let mut store = self.repository.lock();
        let mut staged = store.clone();
        let entry = staged.append(draft);
        if let Some(activity) = activity {
            staged.append_activity(activity);
        }
        *store = staged;
        Ok(entry)
    }

    async fn append_with_activity_in(
        &self,
        transaction: &mut dyn AuditTransaction,
        draft: &AuditDraft,
        activity: Option<&ActivityDraft>,
    ) -> Result<AuditEntry, DomainError> {
        let entry = transaction.append(draft).await?;
        if let Some(activity) = activity {
            transaction.append_activity(activity).await?;
        }
        Ok(entry)
    }

    async fn append_activity(
        &self,
        activity: &ActivityDraft,
    ) -> Result<ActivityEntry, DomainError> {
        Ok(self.repository.lock().append_activity(activity))
    }
}

/// Build a fresh in-memory implementation of every audit port.
#[must_use]
pub fn in_memory_contract() -> AuditContract {
    let repository = InMemoryAuditRepository::new();
    let sink = InMemoryAuditSink {
        repository: repository.clone(),
    };
    let unit_of_work = InMemoryAuditUnitOfWork {
        store: repository.store_handle(),
    };

    AuditContract {
        repository: Arc::new(repository),
        sink: Arc::new(sink),
        unit_of_work: Arc::new(unit_of_work),
    }
}
