//! `PgNodeRepository`: the `nodes` table behind the `NodeRepository` port.

use async_trait::async_trait;
use db_entities::node;
use domain_nodes::{Node, NodeRepository, NodeStatus};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use sea_orm::entity::prelude::{DateTimeUtc, DateTimeWithTimeZone};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, Set,
};

/// Stores nodes in Postgres.
#[derive(Debug, Clone)]
pub struct PgNodeRepository {
    connection: DatabaseConnection,
}

impl PgNodeRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl NodeRepository for PgNodeRepository {
    async fn create(&self, node: &Node) -> Result<(), DomainError> {
        node::ActiveModel {
            id: Set(node.id().as_uuid()),
            name: Set(node.name().to_owned()),
            hostname: Set(node.hostname().to_owned()),
            port: Set(i32::from(node.port())),
            location: Set(node.location().to_owned()),
            status: Set(node.status().as_str().to_owned()),
            last_seen: Set(node.last_seen().map(to_db_timestamp)),
            certificate_fingerprint: Set(node.certificate_fingerprint().map(str::to_owned)),
            kinds: Set(Some(serde_json::json!(node.kinds()))),
            memory_total_mb: Set(to_db_capacity(node.memory_total_mb())),
            disk_total_gb: Set(to_db_capacity(node.disk_total_gb())),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn find_by_id(&self, id: NodeId) -> Result<Option<Node>, DomainError> {
        let row = node::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        row.map(to_domain).transpose()
    }

    async fn find_by_name(&self, name: &str) -> Result<Option<Node>, DomainError> {
        let row = node::Entity::find()
            .filter(node::Column::Name.eq(name))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        row.map(to_domain).transpose()
    }

    async fn update(&self, node: &Node) -> Result<(), DomainError> {
        let existing = node::Entity::find_by_id(node.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("node"))?;

        let mut active: node::ActiveModel = existing.into();
        active.name = Set(node.name().to_owned());
        active.hostname = Set(node.hostname().to_owned());
        active.port = Set(i32::from(node.port()));
        active.location = Set(node.location().to_owned());
        active.status = Set(node.status().as_str().to_owned());
        active.last_seen = Set(node.last_seen().map(to_db_timestamp));
        active.certificate_fingerprint = Set(node.certificate_fingerprint().map(str::to_owned));
        active.kinds = Set(Some(serde_json::json!(node.kinds())));
        active.memory_total_mb = Set(to_db_capacity(node.memory_total_mb()));
        active.disk_total_gb = Set(to_db_capacity(node.disk_total_gb()));

        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn delete(&self, id: NodeId) -> Result<(), DomainError> {
        node::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn list(&self) -> Result<Vec<Node>, DomainError> {
        let rows = node::Entity::find()
            .order_by_asc(node::Column::Name)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.into_iter().map(to_domain).collect()
    }
}

/// Map a row onto the domain entity, validating the values it stores.
fn to_domain(row: node::Model) -> Result<Node, DomainError> {
    let port = u16::try_from(row.port)
        .map_err(|_| DomainError::validation("port", "outside 1..=65535"))?;
    let status = row.status.parse::<NodeStatus>()?;

    let mut node = Node::new(
        NodeId::from_uuid(row.id),
        row.name,
        row.hostname,
        port,
        row.location,
        status,
    )?;

    node.set_certificate_fingerprint(row.certificate_fingerprint);
    node.set_last_seen(row.last_seen.map(from_db_timestamp));
    if let Some(kinds) = row
        .kinds
        .and_then(|kinds| serde_json::from_value::<Vec<String>>(kinds).ok())
    {
        node.set_kinds(kinds);
    }
    node.set_capacity(
        row.memory_total_mb.max(0).cast_unsigned(),
        row.disk_total_gb.max(0).cast_unsigned(),
    );
    Ok(node)
}

/// Store a `jiff` instant in the column Postgres uses.
///
/// `SeaORM` maps `timestamp with time zone` to chrono's `DateTime<FixedOffset>`,
/// so the instant crosses into chrono here and nowhere else.
fn to_db_timestamp(instant: jiff::Timestamp) -> DateTimeWithTimeZone {
    let seconds = instant.as_second();
    let nanos = u32::try_from(instant.subsec_nanosecond()).unwrap_or_default();

    DateTimeUtc::from_timestamp(seconds, nanos)
        .unwrap_or_default()
        .fixed_offset()
}

/// Read a column value back into a `jiff` instant.
fn from_db_timestamp(value: DateTimeWithTimeZone) -> jiff::Timestamp {
    let nanos =
        i128::from(value.timestamp()) * 1_000_000_000 + i128::from(value.timestamp_subsec_nanos());

    jiff::Timestamp::from_nanosecond(nanos).unwrap_or_default()
}

fn to_db_capacity(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}
