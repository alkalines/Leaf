//! `PgAuditRepository`: the immutable, hash-chained audit ledger.

use std::collections::{HashMap, HashSet};

use async_trait::async_trait;
use db_entities::activity::{
    activity_entry as activity_row, activity_subject as activity_subject_row,
};
use db_entities::audit::{audit_chain_head, audit_entry, audit_subject};
use domain_audit::{
    ActivityDraft, ActivityEntry, Actor, AuditDraft, AuditEntry, AuditEvent, AuditOutcome,
    AuditPage, AuditQuery, AuditRepository, AuditScope, AuditSink, AuditSource, AuditSubject,
    AuditTransaction, AuditUnitOfWork, AuthMethod, FieldChange, MAX_QUERY_LIMIT, SubjectType,
    verify_entries,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{
    ActivityEntryId, ApiKeyId, AuditEntryId, AuditEventId, CorrelationId, IntentId, NodeId,
    OrganizationId, ServerId, UserId,
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DatabaseConnection,
    DatabaseTransaction, EntityTrait, QueryFilter, QueryOrder, QuerySelect, Set, TransactionTrait,
};
use uuid::Uuid;

use crate::error::from_db_err;
use crate::timestamp::{from_db, to_db};

/// Stores audit entries in Postgres with a head-locked hash chain.
#[derive(Debug, Clone)]
pub struct PgAuditRepository {
    connection: DatabaseConnection,
}

impl PgAuditRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl AuditRepository for PgAuditRepository {
    async fn append(&self, draft: &AuditDraft) -> Result<AuditEntry, DomainError> {
        let transaction = self.connection.begin().await.map_err(from_db_err)?;
        match append_in(&transaction, draft).await {
            Ok(entry) => {
                transaction.commit().await.map_err(from_db_err)?;
                Ok(entry)
            }
            Err(error) => {
                let _ = transaction.rollback().await;
                Err(error)
            }
        }
    }

    async fn find_by_id(&self, id: AuditEntryId) -> Result<Option<AuditEntry>, DomainError> {
        let row = audit_entry::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(from_db_err)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let subjects = load_subjects(&self.connection, &[row.id]).await?;
        let entry = to_domain(row, &subjects)?;
        Ok(Some(entry))
    }

    #[expect(
        clippy::too_many_lines,
        reason = "the ledger query builds all filters and scope restrictions in one place"
    )]
    async fn query(
        &self,
        query: &AuditQuery,
        scope: &AuditScope,
    ) -> Result<AuditPage, DomainError> {
        scope.validate_query(query)?;

        let mut condition = Condition::all();
        if let Some(category) = query.category {
            condition = condition.add(audit_entry::Column::Category.eq(category.as_str()));
        }
        if let Some(event) = query.event {
            condition = condition.add(audit_entry::Column::Event.eq(event.as_str()));
        }
        if let Some(outcome) = query.outcome {
            condition = condition.add(audit_entry::Column::Outcome.eq(outcome.as_str()));
        }
        if let Some(actor_id) = query.actor_id {
            condition = condition.add(audit_entry::Column::ActorId.eq(actor_id.as_uuid()));
        }
        if let Some(token_id) = query.token_id {
            condition = condition.add(audit_entry::Column::TokenId.eq(token_id.as_uuid()));
        }
        if let Some(organization_id) = query.organization_id {
            condition =
                condition.add(audit_entry::Column::OrganizationId.eq(organization_id.as_uuid()));
        }
        if let Some(server_id) = query.server_id {
            condition = condition.add(audit_entry::Column::ServerId.eq(server_id.as_uuid()));
        }
        if let Some(ids) = &query.node_ids {
            if ids.is_empty() {
                return Ok(AuditPage::new(Vec::new(), None));
            }
            condition = condition.add(
                audit_entry::Column::NodeId.is_in(ids.iter().map(leaf_kernel::id::NodeId::as_uuid)),
            );
        }
        if query.subject_type.is_some() || query.subject_id.is_some() {
            let mut subject_condition = Condition::all();
            if let Some(subject_type) = query.subject_type {
                subject_condition = subject_condition
                    .add(audit_subject::Column::SubjectType.eq(subject_type.as_str()));
            }
            if let Some(subject_id) = &query.subject_id {
                subject_condition =
                    subject_condition.add(audit_subject::Column::SubjectId.eq(subject_id.clone()));
            }
            let subject_rows = audit_subject::Entity::find()
                .filter(subject_condition)
                .all(&self.connection)
                .await
                .map_err(from_db_err)?;
            let entry_ids: Vec<Uuid> = subject_rows.into_iter().map(|row| row.entry_id).collect();
            if entry_ids.is_empty() {
                return Ok(AuditPage::new(Vec::new(), None));
            }
            condition = condition.add(audit_entry::Column::Id.is_in(entry_ids));
        }
        if let Some(from) = query.from {
            condition = condition.add(audit_entry::Column::OccurredAt.gte(to_db(from)));
        }
        if let Some(to) = query.to {
            condition = condition.add(audit_entry::Column::OccurredAt.lte(to_db(to)));
        }
        if let Some(cursor) = query.cursor {
            condition = condition
                .add(audit_entry::Column::Sequence.lt(i64::try_from(cursor).unwrap_or(i64::MAX)));
        }

        match scope {
            AuditScope::Global { allowed_nodes } => {
                if let Some(nodes) = allowed_nodes {
                    if nodes.is_empty() {
                        return Ok(AuditPage::new(Vec::new(), None));
                    }
                    condition = condition.add(
                        audit_entry::Column::NodeId
                            .is_in(nodes.iter().map(leaf_kernel::id::NodeId::as_uuid)),
                    );
                }
            }
            AuditScope::Organization {
                organization_id,
                caller_id,
                role,
            } => {
                condition = condition
                    .add(audit_entry::Column::OrganizationId.eq(organization_id.as_uuid()));
                if !role.sees_full_log() {
                    condition = condition.add(audit_entry::Column::ActorId.eq(caller_id.as_uuid()));
                }
            }
            AuditScope::SelfOnly { user_id } => {
                condition = condition.add(audit_entry::Column::ActorId.eq(user_id.as_uuid()));
            }
            AuditScope::Server { server_id, .. } => {
                condition = condition.add(audit_entry::Column::ServerId.eq(server_id.as_uuid()));
            }
            AuditScope::Token {
                owner_id,
                organization_id,
                allowed_nodes,
            } => {
                if let Some(nodes) = allowed_nodes {
                    if nodes.is_empty() {
                        return Ok(AuditPage::new(Vec::new(), None));
                    }
                    condition = condition.add(
                        audit_entry::Column::NodeId
                            .is_in(nodes.iter().map(leaf_kernel::id::NodeId::as_uuid)),
                    );
                }
                match organization_id {
                    Some(organization_id) => {
                        condition = condition
                            .add(audit_entry::Column::OrganizationId.eq(organization_id.as_uuid()));
                    }
                    None => {
                        condition =
                            condition.add(audit_entry::Column::ActorId.eq(owner_id.as_uuid()));
                    }
                }
            }
        }

        let limit = query.limit.clamp(1, MAX_QUERY_LIMIT);
        let fetch = u64::try_from(limit.saturating_add(1)).unwrap_or(u64::MAX);
        let rows = audit_entry::Entity::find()
            .filter(condition)
            .order_by_desc(audit_entry::Column::Sequence)
            .limit(fetch)
            .all(&self.connection)
            .await
            .map_err(from_db_err)?;

        let has_more = rows.len() > limit;
        let rows: Vec<audit_entry::Model> = rows.into_iter().take(limit).collect();
        let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
        let subjects = load_subjects(&self.connection, &ids).await?;

        let mut entries = Vec::with_capacity(rows.len());
        for row in rows {
            let row_id = row.id;
            let row_subjects = subjects.get(&row_id).cloned().unwrap_or_default();
            entries.push(to_domain_with(row, row_subjects)?);
        }
        let next_cursor = if has_more {
            entries.last().map(AuditEntry::sequence)
        } else {
            None
        };
        Ok(AuditPage::new(entries, next_cursor))
    }

    async fn verify_integrity(&self) -> Result<domain_audit::AuditIntegrityReport, DomainError> {
        let rows = audit_entry::Entity::find()
            .order_by_asc(audit_entry::Column::Sequence)
            .all(&self.connection)
            .await
            .map_err(from_db_err)?;
        let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
        let subjects = load_subjects(&self.connection, &ids).await?;

        let mut entries = Vec::with_capacity(rows.len());
        for row in rows {
            let row_id = row.id;
            let row_subjects = subjects.get(&row_id).cloned().unwrap_or_default();
            entries.push(to_domain_with(row, row_subjects)?);
        }
        Ok(verify_entries(&entries))
    }

    async fn find_by_intent(&self, intent_id: IntentId) -> Result<Vec<AuditEntry>, DomainError> {
        let rows = audit_entry::Entity::find()
            .filter(audit_entry::Column::IntentId.eq(intent_id.as_uuid()))
            .order_by_asc(audit_entry::Column::Sequence)
            .all(&self.connection)
            .await
            .map_err(from_db_err)?;
        let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
        let subjects = load_subjects(&self.connection, &ids).await?;

        let mut entries = Vec::with_capacity(rows.len());
        for row in rows {
            let row_id = row.id;
            let row_subjects = subjects.get(&row_id).cloned().unwrap_or_default();
            entries.push(to_domain_with(row, row_subjects)?);
        }
        Ok(entries)
    }

    async fn pending_intents(
        &self,
        older_than: jiff::Timestamp,
    ) -> Result<Vec<AuditEntry>, DomainError> {
        let pending = audit_entry::Entity::find()
            .filter(audit_entry::Column::Outcome.eq(AuditOutcome::Pending.as_str()))
            .filter(audit_entry::Column::IntentId.is_not_null())
            .filter(audit_entry::Column::OccurredAt.lte(to_db(older_than)))
            .order_by_asc(audit_entry::Column::Sequence)
            .all(&self.connection)
            .await
            .map_err(from_db_err)?;
        if pending.is_empty() {
            return Ok(Vec::new());
        }

        let intent_ids: Vec<Uuid> = pending.iter().filter_map(|row| row.intent_id).collect();
        let finished = audit_entry::Entity::find()
            .filter(audit_entry::Column::IntentId.is_in(intent_ids))
            .filter(audit_entry::Column::Outcome.ne(AuditOutcome::Pending.as_str()))
            .all(&self.connection)
            .await
            .map_err(from_db_err)?;
        let finished_ids: HashSet<Uuid> = finished
            .into_iter()
            .filter_map(|row| row.intent_id)
            .collect();

        let rows: Vec<audit_entry::Model> = pending
            .into_iter()
            .filter(|row| row.intent_id.is_some_and(|id| !finished_ids.contains(&id)))
            .collect();
        let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
        let subjects = load_subjects(&self.connection, &ids).await?;

        let mut entries = Vec::with_capacity(rows.len());
        for row in rows {
            let row_id = row.id;
            let row_subjects = subjects.get(&row_id).cloned().unwrap_or_default();
            entries.push(to_domain_with(row, row_subjects)?);
        }
        Ok(entries)
    }

    async fn query_activity(
        &self,
        query: &domain_audit::ActivityQuery,
        scope: &domain_audit::ActivityScope,
    ) -> Result<domain_audit::ActivityPage, DomainError> {
        let mut condition = Condition::all();
        if let Some(event) = query.event {
            condition = condition.add(activity_row::Column::Event.eq(event.as_str()));
        }
        if let Some(actor_id) = query.actor_id {
            condition = condition.add(activity_row::Column::ActorId.eq(actor_id.as_uuid()));
        }
        if let Some(server_id) = query.server_id {
            condition = condition.add(activity_row::Column::ServerId.eq(server_id.as_uuid()));
        }
        if let Some(organization_id) = query.organization_id {
            condition =
                condition.add(activity_row::Column::OrganizationId.eq(organization_id.as_uuid()));
        }
        if let Some(from) = query.from {
            condition = condition.add(activity_row::Column::OccurredAt.gte(to_db(from)));
        }
        if let Some(to) = query.to {
            condition = condition.add(activity_row::Column::OccurredAt.lte(to_db(to)));
        }
        match scope {
            domain_audit::ActivityScope::Global => {}
            domain_audit::ActivityScope::Server { server_id, .. } => {
                condition = condition.add(activity_row::Column::ServerId.eq(server_id.as_uuid()));
                condition = condition.add(activity_row::Column::Event.like("server:%"));
            }
            domain_audit::ActivityScope::Account { user_id, .. } => {
                condition = condition.add(activity_row::Column::ActorId.eq(user_id.as_uuid()));
                condition = condition.add(activity_row::Column::Event.like("server:%"));
            }
        }

        let limit = query.limit.clamp(1, domain_audit::DEFAULT_ACTIVITY_LIMIT);
        let rows = activity_row::Entity::find()
            .filter(condition)
            .order_by_desc(activity_row::Column::OccurredAt)
            .order_by_desc(activity_row::Column::Id)
            .limit(u64::try_from(limit).unwrap_or(u64::MAX))
            .all(&self.connection)
            .await
            .map_err(from_db_err)?;
        let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
        let subjects = load_activity_subjects(&self.connection, &ids).await?;
        let mut entries = Vec::with_capacity(rows.len());
        for row in rows {
            let row_id = row.id;
            let row_subjects = subjects.get(&row_id).cloned().unwrap_or_default();
            let entry = activity_to_domain(row, row_subjects)?;
            entries.push(scope.visible_entry(&entry));
        }
        Ok(domain_audit::ActivityPage::new(entries))
    }

    async fn prune_activity(&self, older_than: jiff::Timestamp) -> Result<u64, DomainError> {
        let deleted = activity_row::Entity::delete_many()
            .filter(activity_row::Column::OccurredAt.lt(to_db(older_than)))
            .exec(&self.connection)
            .await
            .map_err(from_db_err)?;
        Ok(deleted.rows_affected)
    }
}

/// Opens Postgres transactions for audited mutations.
#[derive(Debug, Clone)]
pub struct PgAuditUnitOfWork {
    connection: DatabaseConnection,
}

impl PgAuditUnitOfWork {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl AuditUnitOfWork for PgAuditUnitOfWork {
    async fn begin(&self) -> Result<Box<dyn AuditTransaction>, DomainError> {
        let transaction = self.connection.begin().await.map_err(from_db_err)?;
        Ok(Box::new(PgAuditTransaction {
            transaction: Some(transaction),
        }))
    }
}

/// A transaction that can append audit entries before commit.
pub struct PgAuditTransaction {
    transaction: Option<DatabaseTransaction>,
}

#[async_trait]
impl AuditTransaction for PgAuditTransaction {
    async fn append(&mut self, draft: &AuditDraft) -> Result<AuditEntry, DomainError> {
        let transaction = self
            .transaction
            .as_ref()
            .ok_or_else(|| DomainError::conflict("transaction is finished"))?;
        append_in(transaction, draft).await
    }

    async fn append_activity(
        &mut self,
        activity: &ActivityDraft,
    ) -> Result<ActivityEntry, DomainError> {
        let transaction = self
            .transaction
            .as_ref()
            .ok_or_else(|| DomainError::conflict("transaction is finished"))?;
        append_activity_in(transaction, activity).await
    }

    async fn commit(&mut self) -> Result<(), DomainError> {
        let transaction = self
            .transaction
            .take()
            .ok_or_else(|| DomainError::conflict("transaction is finished"))?;
        transaction.commit().await.map_err(from_db_err)
    }

    async fn rollback(&mut self) -> Result<(), DomainError> {
        if let Some(transaction) = self.transaction.take() {
            transaction.rollback().await.map_err(from_db_err)?;
        }
        Ok(())
    }
}

/// The shared audit sink backed by Postgres.
#[derive(Debug, Clone)]
pub struct PgAuditSink {
    connection: DatabaseConnection,
}

impl PgAuditSink {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl AuditSink for PgAuditSink {
    async fn append(&self, draft: &AuditDraft) -> Result<AuditEntry, DomainError> {
        let transaction = self.connection.begin().await.map_err(from_db_err)?;
        match append_in(&transaction, draft).await {
            Ok(entry) => {
                transaction.commit().await.map_err(from_db_err)?;
                Ok(entry)
            }
            Err(error) => {
                let _ = transaction.rollback().await;
                Err(error)
            }
        }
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
        if activity.is_none() {
            return self.append(draft).await;
        }
        let transaction = self.connection.begin().await.map_err(from_db_err)?;
        let result: Result<AuditEntry, DomainError> = async {
            let entry = append_in(&transaction, draft).await?;
            if let Some(activity) = activity {
                append_activity_in(&transaction, activity).await?;
            }
            Ok(entry)
        }
        .await;
        match result {
            Ok(entry) => {
                transaction.commit().await.map_err(from_db_err)?;
                Ok(entry)
            }
            Err(error) => {
                let _ = transaction.rollback().await;
                Err(error)
            }
        }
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
        let transaction = self.connection.begin().await.map_err(from_db_err)?;
        match append_activity_in(&transaction, activity).await {
            Ok(entry) => {
                transaction.commit().await.map_err(from_db_err)?;
                Ok(entry)
            }
            Err(error) => {
                let _ = transaction.rollback().await;
                Err(error)
            }
        }
    }
}

async fn append_in(
    connection: &impl ConnectionTrait,
    draft: &AuditDraft,
) -> Result<AuditEntry, DomainError> {
    let head = audit_chain_head::Entity::find_by_id(1)
        .lock_exclusive()
        .one(connection)
        .await
        .map_err(from_db_err)?
        .ok_or_else(|| DomainError::unavailable("audit chain head"))?;

    let existing = audit_entry::Entity::find()
        .filter(audit_entry::Column::EventId.eq(draft.event_id().as_uuid()))
        .one(connection)
        .await
        .map_err(from_db_err)?;
    if let Some(row) = existing {
        let subjects = load_subjects(connection, &[row.id]).await?;
        let row_id = row.id;
        let row_subjects = subjects.get(&row_id).cloned().unwrap_or_default();
        return to_domain_with(row, row_subjects);
    }

    let sequence = u64::try_from(head.last_sequence)
        .map_err(|_| DomainError::unavailable("audit chain head"))?
        .saturating_add(1);
    let recorded_at = jiff::Timestamp::now();
    let entry = AuditEntry::new(draft.clone(), sequence, recorded_at, head.last_hash);

    insert_entry(connection, &entry).await?;
    insert_subjects(connection, &entry).await?;

    audit_chain_head::ActiveModel {
        id: Set(1),
        last_sequence: Set(i64::try_from(sequence).unwrap_or(i64::MAX)),
        last_hash: Set(Some(entry.hash().to_vec())),
    }
    .update(connection)
    .await
    .map_err(from_db_err)?;

    Ok(entry)
}

async fn insert_entry(
    connection: &impl ConnectionTrait,
    entry: &AuditEntry,
) -> Result<(), DomainError> {
    entry_active_model(entry)?
        .insert(connection)
        .await
        .map_err(from_db_err)?;
    Ok(())
}

async fn insert_subjects(
    connection: &impl ConnectionTrait,
    entry: &AuditEntry,
) -> Result<(), DomainError> {
    for subject in entry.subjects() {
        audit_subject::ActiveModel {
            entry_id: Set(entry.id().as_uuid()),
            subject_type: Set(subject.kind().as_str().to_owned()),
            subject_id: Set(subject.id().to_owned()),
            subject_label: Set(subject.label().map(str::to_owned)),
        }
        .insert(connection)
        .await
        .map_err(from_db_err)?;
    }
    Ok(())
}

async fn append_activity_in(
    connection: &impl ConnectionTrait,
    activity: &ActivityDraft,
) -> Result<ActivityEntry, DomainError> {
    let entry = ActivityEntry::new(activity.clone());
    let actor = entry.actor();
    activity_row::ActiveModel {
        id: Set(entry.id().as_uuid()),
        occurred_at: Set(to_db(entry.occurred_at())),
        event: Set(entry.event().as_str().to_owned()),
        actor_type: Set(actor.map_or("none", |actor| actor.kind()).to_owned()),
        actor_id: Set(actor.and_then(Actor::actor_id)),
        actor_label: Set(actor.map(|actor| actor.label().to_owned())),
        actor_role: Set(actor.and_then(|actor| actor.role().map(str::to_owned))),
        auth_method: Set(actor
            .and_then(Actor::auth_method)
            .map(|method| method.as_str().to_owned())),
        token_id: Set(actor.and_then(Actor::token_id).map(|token| token.as_uuid())),
        ip: Set(entry.ip().map(str::to_owned)),
        description: Set(entry.description().map(str::to_owned)),
        properties: Set(entry.properties().clone()),
        server_id: Set(entry.server_id().map(|id| id.as_uuid())),
        organization_id: Set(entry.organization_id().map(|id| id.as_uuid())),
        source: Set(entry.source().as_str().to_owned()),
    }
    .insert(connection)
    .await
    .map_err(from_db_err)?;

    for subject in entry.subjects() {
        activity_subject_row::ActiveModel {
            entry_id: Set(entry.id().as_uuid()),
            subject_type: Set(subject.kind().as_str().to_owned()),
            subject_id: Set(subject.id().to_owned()),
            subject_label: Set(subject.label().map(str::to_owned)),
        }
        .insert(connection)
        .await
        .map_err(from_db_err)?;
    }

    Ok(entry)
}

fn entry_active_model(entry: &AuditEntry) -> Result<audit_entry::ActiveModel, DomainError> {
    let actor = entry.actor();
    let primary = entry.subjects().first();
    let subject_type = primary.map_or(SubjectType::None, AuditSubject::kind);
    let subject_id = primary.map_or("", AuditSubject::id);
    let subject_label = primary.and_then(AuditSubject::label);
    let changes = serde_json::to_value(entry.changes())
        .map_err(|error| DomainError::validation("changes", error.to_string()))?;

    Ok(audit_entry::ActiveModel {
        id: Set(entry.id().as_uuid()),
        event_id: Set(entry.event_id().as_uuid()),
        sequence: Set(i64::try_from(entry.sequence()).unwrap_or(i64::MAX)),
        occurred_at: Set(to_db(entry.occurred_at())),
        recorded_at: Set(to_db(entry.recorded_at())),
        category: Set(entry.category().as_str().to_owned()),
        event: Set(entry.event().as_str().to_owned()),
        outcome: Set(entry.outcome().as_str().to_owned()),
        actor_type: Set(actor.kind().to_owned()),
        actor_id: Set(actor.actor_id()),
        actor_label: Set(Some(actor.label().to_owned())),
        actor_role: Set(actor.role().map(str::to_owned)),
        auth_method: Set(actor.auth_method().map(|method| method.as_str().to_owned())),
        token_id: Set(actor.token_id().map(|token| token.as_uuid())),
        source: Set(entry.source().as_str().to_owned()),
        organization_id: Set(entry.organization_id().map(|id| id.as_uuid())),
        server_id: Set(entry.server_id().map(|id| id.as_uuid())),
        node_id: Set(entry.node_id().map(|id| id.as_uuid())),
        subject_type: Set(subject_type.as_str().to_owned()),
        subject_id: Set(subject_id.to_owned()),
        subject_label: Set(subject_label.map(str::to_owned)),
        ip: Set(entry.ip().map(str::to_owned)),
        user_agent: Set(entry.user_agent().map(str::to_owned)),
        correlation_id: Set(entry.correlation_id().as_uuid()),
        intent_id: Set(entry.intent_id().map(|id| id.as_uuid())),
        changes: Set(changes),
        properties: Set(entry.properties().clone()),
        prev_hash: Set(entry.prev_hash().map(<[u8]>::to_vec)),
        hash: Set(entry.hash().to_vec()),
    })
}

async fn load_subjects(
    connection: &impl ConnectionTrait,
    entry_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<audit_subject::Model>>, DomainError> {
    if entry_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = audit_subject::Entity::find()
        .filter(audit_subject::Column::EntryId.is_in(entry_ids.iter().copied()))
        .all(connection)
        .await
        .map_err(from_db_err)?;
    let mut grouped: HashMap<Uuid, Vec<audit_subject::Model>> = HashMap::new();
    for row in rows {
        grouped.entry(row.entry_id).or_default().push(row);
    }
    Ok(grouped)
}

fn to_domain(
    row: audit_entry::Model,
    subjects: &HashMap<Uuid, Vec<audit_subject::Model>>,
) -> Result<AuditEntry, DomainError> {
    let row_id = row.id;
    let row_subjects = subjects.get(&row_id).cloned().unwrap_or_default();
    to_domain_with(row, row_subjects)
}

fn to_domain_with(
    row: audit_entry::Model,
    subject_rows: Vec<audit_subject::Model>,
) -> Result<AuditEntry, DomainError> {
    let event = row.event.parse::<AuditEvent>()?;
    let outcome = row.outcome.parse::<AuditOutcome>()?;
    let source = row.source.parse::<AuditSource>()?;
    let actor = actor_from_row(&row)?;

    let mut subjects = Vec::with_capacity(subject_rows.len());
    for subject in subject_rows {
        let kind = subject.subject_type.parse::<SubjectType>()?;
        subjects.push(AuditSubject::new(
            kind,
            subject.subject_id,
            subject.subject_label,
        )?);
    }
    if subjects.is_empty() {
        let kind = row.subject_type.parse::<SubjectType>()?;
        if kind != SubjectType::None {
            subjects.push(AuditSubject::new(
                kind,
                row.subject_id.clone(),
                row.subject_label.clone(),
            )?);
        }
    }

    let changes: Vec<FieldChange> = serde_json::from_value(row.changes)
        .map_err(|error| DomainError::validation("changes", error.to_string()))?;

    let mut draft = AuditDraft::new(event, actor, from_db(row.occurred_at))
        .with_id(AuditEntryId::from_uuid(row.id))
        .with_event_id(AuditEventId::from_uuid(row.event_id))
        .with_outcome(outcome)
        .with_source(source)
        .with_correlation(CorrelationId::from_uuid(row.correlation_id));
    if let Some(organization_id) = row.organization_id {
        draft = draft.with_organization(OrganizationId::from_uuid(organization_id));
    }
    if let Some(server_id) = row.server_id {
        draft = draft.with_server(ServerId::from_uuid(server_id));
    }
    if let Some(node_id) = row.node_id {
        draft = draft.with_node(NodeId::from_uuid(node_id));
    }
    if let Some(intent_id) = row.intent_id {
        draft = draft.with_intent(IntentId::from_uuid(intent_id));
    }
    draft = draft
        .with_subjects(subjects)
        .with_client(row.ip, row.user_agent)
        .with_changes(changes)
        .with_stored_properties(row.properties);

    let sequence = u64::try_from(row.sequence)
        .map_err(|_| DomainError::validation("sequence", "negative in storage"))?;
    let recorded_at = from_db(row.recorded_at);
    Ok(AuditEntry::from_stored(
        draft,
        sequence,
        recorded_at,
        row.prev_hash,
        row.hash,
    ))
}

fn actor_from_row(row: &audit_entry::Model) -> Result<Actor, DomainError> {
    let label = row.actor_label.clone().unwrap_or_default();
    match row.actor_type.as_str() {
        "user" => {
            let id = row
                .actor_id
                .ok_or_else(|| DomainError::validation("actor_id", "missing"))?;
            let auth_method = match row.auth_method.as_deref() {
                Some(text) => text.parse::<AuthMethod>()?,
                None => AuthMethod::Session,
            };
            Ok(Actor::User {
                id: UserId::from_uuid(id),
                label: if label.is_empty() {
                    id.to_string()
                } else {
                    label
                },
                role: row.actor_role.clone(),
                auth_method,
                token_id: row.token_id.map(ApiKeyId::from_uuid),
            })
        }
        "api_token" => {
            let id = row
                .token_id
                .ok_or_else(|| DomainError::validation("token_id", "missing"))?;
            let owner_id = row
                .actor_id
                .ok_or_else(|| DomainError::validation("actor_id", "missing"))?;
            Ok(Actor::ApiToken {
                id: ApiKeyId::from_uuid(id),
                owner_id: UserId::from_uuid(owner_id),
                creator_id: None,
                label,
                role: row.actor_role.clone(),
            })
        }
        "system" => Ok(Actor::System {
            component: label,
            rule: row.actor_role.clone(),
        }),
        "agent" => {
            let node_id = row
                .actor_id
                .ok_or_else(|| DomainError::validation("actor_id", "missing"))?;
            Ok(Actor::Agent {
                node_id: NodeId::from_uuid(node_id),
                label,
            })
        }
        "anonymous" => Ok(Actor::Anonymous { identifier: label }),
        other => Err(DomainError::validation(
            "actor_type",
            format!("unknown `{other}`"),
        )),
    }
}

async fn load_activity_subjects(
    connection: &impl ConnectionTrait,
    entry_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<activity_subject_row::Model>>, DomainError> {
    if entry_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = activity_subject_row::Entity::find()
        .filter(activity_subject_row::Column::EntryId.is_in(entry_ids.iter().copied()))
        .all(connection)
        .await
        .map_err(from_db_err)?;
    let mut grouped: HashMap<Uuid, Vec<activity_subject_row::Model>> = HashMap::new();
    for row in rows {
        grouped.entry(row.entry_id).or_default().push(row);
    }
    Ok(grouped)
}

fn activity_to_domain(
    row: activity_row::Model,
    subject_rows: Vec<activity_subject_row::Model>,
) -> Result<ActivityEntry, DomainError> {
    let event = row.event.parse::<AuditEvent>()?;
    let source = row.source.parse::<AuditSource>()?;
    let actor = activity_actor_from_row(&row)?;
    let mut subjects = Vec::with_capacity(subject_rows.len());
    for subject in subject_rows {
        let kind = subject.subject_type.parse::<SubjectType>()?;
        subjects.push(AuditSubject::new(
            kind,
            subject.subject_id,
            subject.subject_label,
        )?);
    }

    let mut draft = ActivityDraft::new(event, actor, from_db(row.occurred_at))
        .with_id(ActivityEntryId::from_uuid(row.id))
        .with_ip(row.ip)
        .with_description(row.description)
        .with_subjects(subjects)
        .with_properties(row.properties)
        .with_source(source);
    if let Some(server_id) = row.server_id {
        draft = draft.with_server(ServerId::from_uuid(server_id));
    }
    if let Some(organization_id) = row.organization_id {
        draft = draft.with_organization(OrganizationId::from_uuid(organization_id));
    }
    Ok(ActivityEntry::new(draft))
}

fn activity_actor_from_row(row: &activity_row::Model) -> Result<Option<Actor>, DomainError> {
    let label = row.actor_label.clone().unwrap_or_default();
    match row.actor_type.as_str() {
        "none" => Ok(None),
        "user" => {
            let id = row
                .actor_id
                .ok_or_else(|| DomainError::validation("actor_id", "missing"))?;
            let auth_method = match row.auth_method.as_deref() {
                Some(text) => text.parse::<AuthMethod>()?,
                None => AuthMethod::Session,
            };
            Ok(Some(Actor::User {
                id: UserId::from_uuid(id),
                label: if label.is_empty() {
                    id.to_string()
                } else {
                    label
                },
                role: row.actor_role.clone(),
                auth_method,
                token_id: row.token_id.map(ApiKeyId::from_uuid),
            }))
        }
        "api_token" => {
            let id = row
                .token_id
                .ok_or_else(|| DomainError::validation("token_id", "missing"))?;
            let owner_id = row
                .actor_id
                .ok_or_else(|| DomainError::validation("actor_id", "missing"))?;
            Ok(Some(Actor::ApiToken {
                id: ApiKeyId::from_uuid(id),
                owner_id: UserId::from_uuid(owner_id),
                creator_id: None,
                label,
                role: row.actor_role.clone(),
            }))
        }
        "system" => Ok(Some(Actor::System {
            component: label,
            rule: row.actor_role.clone(),
        })),
        "agent" => {
            let node_id = row
                .actor_id
                .ok_or_else(|| DomainError::validation("actor_id", "missing"))?;
            Ok(Some(Actor::Agent {
                node_id: NodeId::from_uuid(node_id),
                label,
            }))
        }
        "anonymous" => Ok(Some(Actor::Anonymous { identifier: label })),
        other => Err(DomainError::validation(
            "actor_type",
            format!("unknown `{other}`"),
        )),
    }
}
