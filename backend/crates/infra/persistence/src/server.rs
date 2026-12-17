//! `PgServerRepository`: the `servers`, `allocations` and `power_actions`
//! tables behind the `ServerRepository` port.

use async_trait::async_trait;
use db_entities::{allocation, power_action, server};
use domain_servers::{
    Allocation, PowerAction, PowerActionRecord, PowerActionStatus, Server, ServerKind, ServerOwner,
    ServerRepository, ServerSpec, ServerStatus,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{AllocationId, NodeId, OrganizationId, ServerId, UserId};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, DatabaseTransaction, EntityTrait,
    QueryFilter, QueryOrder, Set, TransactionTrait,
};

/// Stores servers, their allocations and their power-action history.
#[derive(Debug, Clone)]
pub struct PgServerRepository {
    connection: DatabaseConnection,
}

impl PgServerRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl ServerRepository for PgServerRepository {
    async fn create(&self, server: &Server) -> Result<(), DomainError> {
        server::ActiveModel {
            id: Set(server.id().as_uuid()),
            owner_type: Set(server.owner().kind().to_owned()),
            owner_id: Set(owner_uuid(server.owner())),
            node_id: Set(server.node_id().as_uuid()),
            name: Set(server.name().to_owned()),
            kind: Set(server.kind().as_str().to_owned()),
            cores: Set(i32::try_from(server.spec().cores()).unwrap_or(i32::MAX)),
            memory_mb: Set(i64::try_from(server.spec().memory_mb()).unwrap_or(i64::MAX)),
            disk_gb: Set(i64::try_from(server.spec().disk_gb()).unwrap_or(i64::MAX)),
            image: Set(server.spec().image().to_owned()),
            status: Set(server.status().as_str().to_owned()),
            error_reason: Set(server.error_reason().map(str::to_owned)),
            provider_id: Set(server.provider_id().map(str::to_owned)),
            extras: Set(to_json(server.extras())),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn find_by_id(&self, id: ServerId) -> Result<Option<Server>, DomainError> {
        let row = server::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        row.map(to_domain).transpose()
    }

    async fn update(&self, server: &Server) -> Result<(), DomainError> {
        let existing = server::Entity::find_by_id(server.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("server"))?;

        let mut active: server::ActiveModel = existing.into();
        active.name = Set(server.name().to_owned());
        let (owner_type, owner_id) = owner_columns(server.owner());
        active.owner_type = Set(owner_type);
        active.owner_id = Set(owner_id);
        active.status = Set(server.status().as_str().to_owned());
        active.error_reason = Set(server.error_reason().map(str::to_owned));
        active.provider_id = Set(server.provider_id().map(str::to_owned));
        active.extras = Set(to_json(server.extras()));

        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn delete(&self, id: ServerId) -> Result<(), DomainError> {
        server::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn list_by_node(&self, node: NodeId) -> Result<Vec<Server>, DomainError> {
        let rows = server::Entity::find()
            .filter(server::Column::NodeId.eq(node.as_uuid()))
            .order_by_asc(server::Column::Name)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.into_iter().map(to_domain).collect()
    }

    async fn list_by_owner(&self, owner: UserId) -> Result<Vec<Server>, DomainError> {
        let rows = server::Entity::find()
            .filter(server::Column::OwnerType.eq("user"))
            .filter(server::Column::OwnerId.eq(owner.as_uuid()))
            .order_by_asc(server::Column::Name)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.into_iter().map(to_domain).collect()
    }

    async fn list_by_organization(
        &self,
        organization: OrganizationId,
    ) -> Result<Vec<Server>, DomainError> {
        let rows = server::Entity::find()
            .filter(server::Column::OwnerType.eq("organization"))
            .filter(server::Column::OwnerId.eq(organization.as_uuid()))
            .order_by_asc(server::Column::Name)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.into_iter().map(to_domain).collect()
    }

    async fn list(&self) -> Result<Vec<Server>, DomainError> {
        let rows = server::Entity::find()
            .order_by_asc(server::Column::Name)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.into_iter().map(to_domain).collect()
    }

    async fn create_allocation(&self, allocation: &Allocation) -> Result<(), DomainError> {
        allocation::ActiveModel {
            id: Set(allocation.id().as_uuid()),
            node_id: Set(allocation.node_id().as_uuid()),
            ip: Set(allocation.ip().to_string()),
            port: Set(i32::from(allocation.port())),
            server_id: Set(allocation.server_id().map(|id| id.as_uuid())),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn find_allocation(&self, id: AllocationId) -> Result<Option<Allocation>, DomainError> {
        let row = allocation::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        row.map(to_allocation).transpose()
    }

    async fn bind_allocation(
        &self,
        id: AllocationId,
        server_id: ServerId,
    ) -> Result<(), DomainError> {
        // The read and the write share one transaction, so a concurrent bind
        // cannot slip between them and hand the same port to two servers.
        let transaction = self
            .connection
            .begin()
            .await
            .map_err(crate::error::from_db_err)?;

        let outcome = bind_in(&transaction, id, server_id).await;

        match outcome {
            Ok(()) => transaction
                .commit()
                .await
                .map_err(crate::error::from_db_err),
            Err(error) => {
                let _ = transaction.rollback().await;
                Err(error)
            }
        }
    }

    async fn release_allocation(&self, id: AllocationId) -> Result<(), DomainError> {
        let affected = allocation::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        if affected.rows_affected == 0 {
            return Err(DomainError::not_found("allocation"));
        }

        Ok(())
    }

    async fn list_allocations(&self, node: NodeId) -> Result<Vec<Allocation>, DomainError> {
        let rows = allocation::Entity::find()
            .filter(allocation::Column::NodeId.eq(node.as_uuid()))
            .order_by_asc(allocation::Column::Port)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.into_iter().map(to_allocation).collect()
    }

    async fn record_power_action(&self, record: &PowerActionRecord) -> Result<(), DomainError> {
        power_action::ActiveModel {
            server_id: Set(record.server_id().as_uuid()),
            requested_by: Set(record.requested_by().as_uuid()),
            action: Set(record.action().as_str().to_owned()),
            status: Set(status_str(record.status()).to_owned()),
            error: Set(record.error().map(str::to_owned)),
            ..Default::default()
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;

        Ok(())
    }

    async fn complete_power_action(
        &self,
        server_id: ServerId,
        action: PowerAction,
        outcome: &PowerActionRecord,
    ) -> Result<bool, DomainError> {
        let pending = power_action::Entity::find()
            .filter(power_action::Column::ServerId.eq(server_id.as_uuid()))
            .filter(power_action::Column::Action.eq(action.as_str()))
            .filter(power_action::Column::Status.eq(status_str(PowerActionStatus::Requested)))
            .order_by_desc(power_action::Column::Id)
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        let Some(row) = pending else {
            return Ok(false);
        };

        let mut active: power_action::ActiveModel = row.into();
        active.status = Set(status_str(outcome.status()).to_owned());
        active.error = Set(outcome.error().map(str::to_owned));
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        Ok(true)
    }

    async fn list_power_actions(
        &self,
        server_id: ServerId,
    ) -> Result<Vec<PowerActionRecord>, DomainError> {
        let rows = power_action::Entity::find()
            .filter(power_action::Column::ServerId.eq(server_id.as_uuid()))
            .order_by_asc(power_action::Column::Id)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;

        rows.into_iter().map(to_power_action).collect()
    }
}

/// Bind inside an open transaction, reading the current holder first.
async fn bind_in(
    transaction: &DatabaseTransaction,
    id: AllocationId,
    server_id: ServerId,
) -> Result<(), DomainError> {
    let existing = allocation::Entity::find_by_id(id.as_uuid())
        .one(transaction)
        .await
        .map_err(crate::error::from_db_err)?
        .ok_or_else(|| DomainError::not_found("allocation"))?;

    let mut current = to_allocation(existing)?;
    current.bind(server_id)?;

    let mut active: allocation::ActiveModel = current_row(id, transaction).await?;
    active.server_id = Set(Some(server_id.as_uuid()));
    active
        .update(transaction)
        .await
        .map_err(crate::error::from_db_err)?;

    Ok(())
}

/// Re-read the row so the update carries every column.
async fn current_row(
    id: AllocationId,
    transaction: &DatabaseTransaction,
) -> Result<allocation::ActiveModel, DomainError> {
    let row = allocation::Entity::find_by_id(id.as_uuid())
        .one(transaction)
        .await
        .map_err(crate::error::from_db_err)?
        .ok_or_else(|| DomainError::not_found("allocation"))?;

    Ok(row.into())
}

/// Map a server row onto the domain entity.
fn to_domain(row: server::Model) -> Result<Server, DomainError> {
    let cores = u32::try_from(row.cores)
        .map_err(|_| DomainError::validation("cores", "negative in storage"))?;
    let memory_mb = u64::try_from(row.memory_mb)
        .map_err(|_| DomainError::validation("memory_mb", "negative in storage"))?;
    let disk_gb = u64::try_from(row.disk_gb)
        .map_err(|_| DomainError::validation("disk_gb", "negative in storage"))?;

    let spec = ServerSpec::builder()
        .cores(cores)
        .memory_mb(memory_mb)
        .disk_gb(disk_gb)
        .image(row.image)
        .build()?;

    let owner = owner_from_columns(&row.owner_type, row.owner_id)?;
    let mut server = Server::new(
        ServerId::from_uuid(row.id),
        owner,
        NodeId::from_uuid(row.node_id),
        row.name,
        row.kind.parse::<ServerKind>()?,
        spec,
    )?;

    server.set_provider_id(row.provider_id);
    server.set_extras(from_json(&row.extras));
    restore_state(
        &mut server,
        row.status.parse::<ServerStatus>()?,
        row.error_reason,
    );

    Ok(server)
}

/// Replay the stored state onto a freshly built server.
///
/// `Server::new` always starts at `provisioning`, so the stored state is applied
/// through the same methods live code uses, which keeps the transition table the
/// only way into a state.
fn restore_state(server: &mut Server, status: ServerStatus, error_reason: Option<String>) {
    match status {
        ServerStatus::Provisioning => {}
        ServerStatus::Running => {
            let _ = server.mark_running();
        }
        ServerStatus::Stopped => {
            let _ = server.mark_running();
            let _ = server.mark_stopped();
        }
        ServerStatus::Error => {
            server.mark_failed(error_reason.unwrap_or_else(|| "unknown".to_owned()));
        }
        ServerStatus::Deleting => {
            let _ = server.mark_deleting();
        }
    }
}

/// Map an allocation row onto the domain entity.
///
/// `row` is consumed because the caller owns the fetched row and its fields move
/// into the domain value.
#[expect(
    clippy::needless_pass_by_value,
    reason = "the caller owns the row and the domain value moves its fields"
)]
fn to_allocation(row: allocation::Model) -> Result<Allocation, DomainError> {
    let port = u16::try_from(row.port)
        .map_err(|_| DomainError::validation("port", "outside 1..=65535"))?;
    let ip = row
        .ip
        .parse()
        .map_err(|_| DomainError::validation("ip", "not an address"))?;

    let mut allocation = Allocation::new(
        AllocationId::from_uuid(row.id),
        NodeId::from_uuid(row.node_id),
        ip,
        port,
    );

    if let Some(server_id) = row.server_id {
        let _ = allocation.bind(ServerId::from_uuid(server_id));
    }

    Ok(allocation)
}

/// Map a power-action row onto the domain record.
fn to_power_action(row: power_action::Model) -> Result<PowerActionRecord, DomainError> {
    let server_id = ServerId::from_uuid(row.server_id);
    let requested_by = UserId::from_uuid(row.requested_by);
    let action = match row.action.as_str() {
        "start" => PowerAction::Start,
        "stop" => PowerAction::Stop,
        "restart" => PowerAction::Restart,
        "kill" => PowerAction::Kill,
        other => {
            return Err(DomainError::validation(
                "action",
                format!("unknown power action `{other}`"),
            ));
        }
    };

    let mut record = PowerActionRecord::requested(server_id, requested_by, action);

    match row.status.as_str() {
        "requested" => {}
        "completed" => record.complete(),
        "failed" => record.fail(row.error.unwrap_or_else(|| "unknown".to_owned())),
        other => {
            return Err(DomainError::validation(
                "status",
                format!("unknown power action status `{other}`"),
            ));
        }
    }

    Ok(record)
}

fn status_str(status: PowerActionStatus) -> &'static str {
    match status {
        PowerActionStatus::Requested => "requested",
        PowerActionStatus::Completed => "completed",
        PowerActionStatus::Failed => "failed",
    }
}

/// Encode an owner as the `owner_type` and `owner_id` columns store it.
fn owner_columns(owner: ServerOwner) -> (String, uuid::Uuid) {
    match owner {
        ServerOwner::User(id) => ("user".to_owned(), id.as_uuid()),
        ServerOwner::Organization(id) => ("organization".to_owned(), id.as_uuid()),
    }
}

/// The owner UUID of a server, whichever kind it is.
fn owner_uuid(owner: ServerOwner) -> uuid::Uuid {
    match owner {
        ServerOwner::User(id) => id.as_uuid(),
        ServerOwner::Organization(id) => id.as_uuid(),
    }
}

/// Decode the owner columns, rejecting an unknown owner kind.
fn owner_from_columns(kind: &str, id: uuid::Uuid) -> Result<ServerOwner, DomainError> {
    match kind {
        "user" => Ok(ServerOwner::User(UserId::from_uuid(id))),
        "organization" => Ok(ServerOwner::Organization(OrganizationId::from_uuid(id))),
        other => Err(DomainError::validation(
            "owner_type",
            format!("unknown owner type `{other}`"),
        )),
    }
}

/// Encode the extras as the jsonb column stores them.
fn to_json(extras: &std::collections::BTreeMap<String, String>) -> serde_json::Value {
    serde_json::to_value(extras)
        .unwrap_or_else(|_| serde_json::Value::Object(serde_json::Map::default()))
}

/// Decode the extras, treating a malformed column as empty.
fn from_json(value: &serde_json::Value) -> std::collections::BTreeMap<String, String> {
    serde_json::from_value(value.clone()).unwrap_or_default()
}
