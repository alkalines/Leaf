//! `PgNodeConfigRevisionRepository`: the `node_config_revisions` table behind
//! the `NodeConfigRevisionRepository` port.

use async_trait::async_trait;
use db_entities::{node, node_config_revision};
use domain_nodes::{
    DesiredNodeConfig, NodeConfigRevision, NodeConfigRevisionRepository, RevisionApplyStatus,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, DatabaseTransaction, EntityTrait,
    QueryFilter, QueryOrder, QuerySelect, Set, TransactionTrait,
};

use crate::error::from_db_err;
use crate::timestamp::{from_db, to_db};

/// Stores node configuration revisions in Postgres.
#[derive(Debug, Clone)]
pub struct PgNodeConfigRevisionRepository {
    connection: DatabaseConnection,
}

impl PgNodeConfigRevisionRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl NodeConfigRevisionRepository for PgNodeConfigRevisionRepository {
    async fn latest_revision(
        &self,
        node_id: NodeId,
    ) -> Result<Option<NodeConfigRevision>, DomainError> {
        let row = node_config_revision::Entity::find()
            .filter(node_config_revision::Column::NodeId.eq(node_id.as_uuid()))
            .order_by_desc(node_config_revision::Column::Revision)
            .one(&self.connection)
            .await
            .map_err(from_db_err)?;

        row.map(to_domain).transpose()
    }

    async fn list_revisions(
        &self,
        node_id: NodeId,
    ) -> Result<Vec<NodeConfigRevision>, DomainError> {
        let rows = node_config_revision::Entity::find()
            .filter(node_config_revision::Column::NodeId.eq(node_id.as_uuid()))
            .order_by_asc(node_config_revision::Column::Revision)
            .all(&self.connection)
            .await
            .map_err(from_db_err)?;

        rows.into_iter().map(to_domain).collect()
    }

    async fn save_revision(&self, revision: &NodeConfigRevision) -> Result<(), DomainError> {
        let transaction = self.connection.begin().await.map_err(from_db_err)?;

        match save_in(&transaction, revision).await {
            Ok(()) => transaction.commit().await.map_err(from_db_err),
            Err(error) => {
                let _ = transaction.rollback().await;
                Err(error)
            }
        }
    }

    async fn record_apply_status(
        &self,
        node_id: NodeId,
        revision: u64,
        status: RevisionApplyStatus,
        applied_revision: Option<u64>,
        last_error: Option<String>,
        at: jiff::Timestamp,
    ) -> Result<NodeConfigRevision, DomainError> {
        let revision = to_db_revision(revision)?;
        let row = node_config_revision::Entity::find()
            .filter(node_config_revision::Column::NodeId.eq(node_id.as_uuid()))
            .filter(node_config_revision::Column::Revision.eq(revision))
            .one(&self.connection)
            .await
            .map_err(from_db_err)?
            .ok_or_else(|| DomainError::not_found("node configuration revision"))?;

        let mut stored = to_domain(row.clone())?;
        stored.record_apply_status(status, applied_revision, last_error, at)?;

        let mut active: node_config_revision::ActiveModel = row.into();
        active.status = Set(stored.status().as_str().to_owned());
        active.applied_revision = Set(stored.applied_revision().map(to_db_revision).transpose()?);
        active.last_error = Set(stored.last_error().map(str::to_owned));
        active.updated_at = Set(to_db(stored.updated_at()));
        active.update(&self.connection).await.map_err(from_db_err)?;

        Ok(stored)
    }

    async fn applied_revision(&self, node_id: NodeId) -> Result<Option<u64>, DomainError> {
        let row = node_config_revision::Entity::find()
            .filter(node_config_revision::Column::NodeId.eq(node_id.as_uuid()))
            .filter(node_config_revision::Column::AppliedRevision.is_not_null())
            .order_by_desc(node_config_revision::Column::AppliedRevision)
            .one(&self.connection)
            .await
            .map_err(from_db_err)?;

        row.map(|row| from_db_applied_revision(row.applied_revision))
            .transpose()
            .map(Option::flatten)
    }
}

/// Lock the node row, check the revision is newer than the latest, and insert.
async fn save_in(
    transaction: &DatabaseTransaction,
    revision: &NodeConfigRevision,
) -> Result<(), DomainError> {
    let node_exists = node::Entity::find_by_id(revision.node_id().as_uuid())
        .lock_exclusive()
        .one(transaction)
        .await
        .map_err(from_db_err)?;
    if node_exists.is_none() {
        return Err(DomainError::not_found("node"));
    }

    let db_revision = to_db_revision(revision.revision())?;
    let latest = node_config_revision::Entity::find()
        .filter(node_config_revision::Column::NodeId.eq(revision.node_id().as_uuid()))
        .order_by_desc(node_config_revision::Column::Revision)
        .one(transaction)
        .await
        .map_err(from_db_err)?;
    if latest.is_some_and(|latest| latest.revision >= db_revision) {
        return Err(DomainError::conflict(
            "node configuration revision is not newer than the latest",
        ));
    }

    let document = serde_json::to_value(revision.document())
        .map_err(|error| DomainError::unavailable(format!("serializing config: {error}")))?;
    node_config_revision::ActiveModel {
        node_id: Set(revision.node_id().as_uuid()),
        revision: Set(db_revision),
        digest: Set(revision.digest().to_owned()),
        document: Set(document),
        applied_revision: Set(revision
            .applied_revision()
            .map(to_db_revision)
            .transpose()?),
        status: Set(revision.status().as_str().to_owned()),
        last_error: Set(revision.last_error().map(str::to_owned)),
        created_at: Set(to_db(revision.created_at())),
        updated_at: Set(to_db(revision.updated_at())),
    }
    .insert(transaction)
    .await
    .map_err(from_db_err)?;

    Ok(())
}

/// Map a row onto the domain revision, validating its stored values.
fn to_domain(row: node_config_revision::Model) -> Result<NodeConfigRevision, DomainError> {
    let revision = from_db_revision(row.revision)?;
    let document: DesiredNodeConfig = serde_json::from_value(row.document)
        .map_err(|error| DomainError::validation("document", error.to_string()))?;
    let applied_revision = from_db_applied_revision(row.applied_revision)?;
    let status = status_from_row(&row.status, row.last_error.as_deref())?;

    NodeConfigRevision::restore(
        NodeId::from_uuid(row.node_id),
        revision,
        row.digest,
        document,
        applied_revision,
        status,
        row.last_error,
        from_db(row.created_at),
        from_db(row.updated_at),
    )
}
/// Decode the status tag and its reason stored in `last_error`.
fn status_from_row(
    status: &str,
    last_error: Option<&str>,
) -> Result<RevisionApplyStatus, DomainError> {
    let reason = || last_error.unwrap_or_default().to_owned();
    match status {
        "pending" => Ok(RevisionApplyStatus::Pending),
        "applied" => Ok(RevisionApplyStatus::Applied),
        "degraded" => Ok(RevisionApplyStatus::Degraded { reason: reason() }),
        "restart_required" => Ok(RevisionApplyStatus::RestartRequired { reason: reason() }),
        "failed" => Ok(RevisionApplyStatus::Failed { reason: reason() }),
        other => Err(DomainError::validation(
            "status",
            format!("unknown revision status `{other}`"),
        )),
    }
}

fn to_db_revision(revision: u64) -> Result<i64, DomainError> {
    i64::try_from(revision)
        .map_err(|_| DomainError::validation("revision", "outside the supported range"))
}

fn from_db_revision(revision: i64) -> Result<u64, DomainError> {
    u64::try_from(revision).map_err(|_| DomainError::validation("revision", "must not be negative"))
}

/// Maps a stored applied revision, treating zero as "none applied".
fn from_db_applied_revision(value: Option<i64>) -> Result<Option<u64>, DomainError> {
    value
        .map(|value| {
            let revision = from_db_revision(value)?;
            Ok((revision > 0).then_some(revision))
        })
        .transpose()
        .map(Option::flatten)
}
