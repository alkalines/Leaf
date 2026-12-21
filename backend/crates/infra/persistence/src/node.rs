//! `PgNodeRepository`: the `nodes` table behind the `NodeRepository` port.

use async_trait::async_trait;
use db_entities::node;
use domain_nodes::{
    Node, NodeCapabilities, NodeObservedState, NodeReadings, NodeRepository, NodeScheme,
    NodeStatus, StoragePoolReading,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use sea_orm::entity::prelude::DateTimeWithTimeZone;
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
            certificate_not_after: Set(node.certificate_not_after().map(to_db_timestamp)),
            pq_key_object: Set(node.pq_key_object().map(str::to_owned)),
            pq_key_expires_at: Set(node.pq_key_expires_at().map(to_db_timestamp)),
            credential_ciphertext: Set(node.credential_ciphertext().map(str::to_owned)),
            credential_expires_at: Set(node.credential_expires_at().map(to_db_timestamp)),
            enrollment_token_ciphertext: Set(node.enrollment_token_ciphertext().map(str::to_owned)),
            enrollment_token_expires_at: Set(node
                .enrollment_token_expires_at()
                .map(to_db_timestamp)),
            kinds: Set(Some(serde_json::json!(node.kinds()))),
            memory_total_mb: Set(to_db_capacity(node.memory_total_mb())),
            disk_total_gb: Set(to_db_capacity(node.disk_total_gb())),
            cpu_cores: Set(i32::try_from(node.cpu_cores()).unwrap_or(i32::MAX)),
            cpu_overallocate_percent: Set(node.cpu_overallocate_percent()),
            memory_overallocate_percent: Set(node.memory_overallocate_percent()),
            disk_overallocate_percent: Set(node.disk_overallocate_percent()),
            scheme: Set(node.scheme().as_str().to_owned()),
            behind_proxy: Set(node.is_behind_proxy()),
            daemon_listen_port: Set(i32::from(node.daemon_listen_port())),
            daemon_connect_port: Set(i32::from(node.daemon_connect_port())),
            daemon_sftp_port: Set(i32::from(node.daemon_sftp_port())),
            sftp_alias: Set(node.sftp_alias().map(str::to_owned)),
            base_directory: Set(node.base_directory().to_owned()),
            upload_size_bytes: Set(to_db_upload_size(node.upload_size_bytes())?),
            public: Set(node.is_public()),
            description: Set(node.description().map(str::to_owned)),
            tags: Set(tags_to_json(node)),
            cpu_load_centi: Set(i32::try_from(node.readings().load_centi).unwrap_or(i32::MAX)),
            memory_used_mb: Set(to_db_capacity(node.readings().memory_used_mb)),
            disk_used_gb: Set(to_db_capacity(node.readings().disk_used_gb)),
            storage_pools: Set(storage_pools_to_json(node.readings())),
            bandwidth_rx_bytes: Set(to_db_capacity(node.readings().rx_bytes)),
            bandwidth_tx_bytes: Set(to_db_capacity(node.readings().tx_bytes)),
            observed_state: Set(observed_state_json(node)?),
            observed_at: Set(node
                .observed_state()
                .map(|state| to_db_timestamp(state.observed_at()))),
            observed_boot_id: Set(node
                .observed_state()
                .map(|state| state.boot_id().to_owned())),
            observed_revision: Set(node
                .observed_state()
                .map(|state| to_db_revision(state.revision()))
                .transpose()?),
            observed_capabilities: Set(Some(observed_capabilities_json(node)?)),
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
        active.certificate_not_after = Set(node.certificate_not_after().map(to_db_timestamp));
        active.pq_key_object = Set(node.pq_key_object().map(str::to_owned));
        active.pq_key_expires_at = Set(node.pq_key_expires_at().map(to_db_timestamp));
        active.credential_ciphertext = Set(node.credential_ciphertext().map(str::to_owned));
        active.credential_expires_at = Set(node.credential_expires_at().map(to_db_timestamp));
        active.enrollment_token_ciphertext =
            Set(node.enrollment_token_ciphertext().map(str::to_owned));
        active.enrollment_token_expires_at =
            Set(node.enrollment_token_expires_at().map(to_db_timestamp));
        active.kinds = Set(Some(serde_json::json!(node.kinds())));
        active.memory_total_mb = Set(to_db_capacity(node.memory_total_mb()));
        active.disk_total_gb = Set(to_db_capacity(node.disk_total_gb()));
        active.cpu_cores = Set(i32::try_from(node.cpu_cores()).unwrap_or(i32::MAX));
        active.cpu_overallocate_percent = Set(node.cpu_overallocate_percent());
        active.memory_overallocate_percent = Set(node.memory_overallocate_percent());
        active.disk_overallocate_percent = Set(node.disk_overallocate_percent());
        active.scheme = Set(node.scheme().as_str().to_owned());
        active.behind_proxy = Set(node.is_behind_proxy());
        active.daemon_listen_port = Set(i32::from(node.daemon_listen_port()));
        active.daemon_connect_port = Set(i32::from(node.daemon_connect_port()));
        active.daemon_sftp_port = Set(i32::from(node.daemon_sftp_port()));
        active.sftp_alias = Set(node.sftp_alias().map(str::to_owned));
        active.base_directory = Set(node.base_directory().to_owned());
        active.upload_size_bytes = Set(to_db_upload_size(node.upload_size_bytes())?);
        active.public = Set(node.is_public());
        active.description = Set(node.description().map(str::to_owned));
        active.tags = Set(tags_to_json(node));
        active.cpu_load_centi = Set(i32::try_from(node.readings().load_centi).unwrap_or(i32::MAX));
        active.memory_used_mb = Set(to_db_capacity(node.readings().memory_used_mb));
        active.disk_used_gb = Set(to_db_capacity(node.readings().disk_used_gb));
        active.storage_pools = Set(storage_pools_to_json(node.readings()));
        active.bandwidth_rx_bytes = Set(to_db_capacity(node.readings().rx_bytes));
        active.bandwidth_tx_bytes = Set(to_db_capacity(node.readings().tx_bytes));
        active.observed_state = Set(observed_state_json(node)?);
        active.observed_at = Set(node
            .observed_state()
            .map(|state| to_db_timestamp(state.observed_at())));
        active.observed_boot_id = Set(node
            .observed_state()
            .map(|state| state.boot_id().to_owned()));
        active.observed_revision = Set(node
            .observed_state()
            .map(|state| to_db_revision(state.revision()))
            .transpose()?);
        active.observed_capabilities = Set(Some(observed_capabilities_json(node)?));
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
    let daemon_listen_port = u16::try_from(row.daemon_listen_port)
        .map_err(|_| DomainError::validation("daemon_listen_port", "outside 1..=65535"))?;
    let daemon_connect_port = u16::try_from(row.daemon_connect_port)
        .map_err(|_| DomainError::validation("daemon_connect_port", "outside 1..=65535"))?;
    let daemon_sftp_port = u16::try_from(row.daemon_sftp_port)
        .map_err(|_| DomainError::validation("daemon_sftp_port", "outside 1..=65535"))?;
    let upload_size_bytes = u64::try_from(row.upload_size_bytes)
        .map_err(|_| DomainError::validation("upload_size_bytes", "must not be negative"))?;
    let scheme = row.scheme.parse::<NodeScheme>()?;
    let status = row.status.parse::<NodeStatus>()?;

    let mut node = Node::new(
        NodeId::from_uuid(row.id),
        row.name,
        row.hostname,
        port,
        row.location,
        status,
    )?;

    node.set_scheme(scheme);
    node.set_behind_proxy(row.behind_proxy);
    node.set_daemon_connect_port(daemon_connect_port)?;
    node.set_daemon_listen_port(daemon_listen_port)?;
    node.set_daemon_sftp_port(daemon_sftp_port)?;
    node.set_sftp_alias(row.sftp_alias);
    node.set_base_directory(&row.base_directory)?;
    node.set_upload_size_bytes(upload_size_bytes);
    node.set_public(row.public);
    node.set_description(row.description);
    node.set_tags(from_string_json(&row.tags))?;
    node.set_certificate_fingerprint(row.certificate_fingerprint);
    node.set_certificate_not_after(row.certificate_not_after.map(from_db_timestamp));
    node.set_pq_key_object(
        row.pq_key_object,
        row.pq_key_expires_at.map(from_db_timestamp),
    )?;
    if let Some(ciphertext) = row.credential_ciphertext {
        let expires_at = row
            .credential_expires_at
            .map(from_db_timestamp)
            .ok_or_else(|| {
                DomainError::validation("credential_expires_at", "missing with credential")
            })?;
        node.set_credential(ciphertext, expires_at)?;
    }
    if let Some(ciphertext) = row.enrollment_token_ciphertext {
        let expires_at = row
            .enrollment_token_expires_at
            .map(from_db_timestamp)
            .ok_or_else(|| {
                DomainError::validation("enrollment_token_expires_at", "missing with token")
            })?;
        node.set_enrollment_token(ciphertext, expires_at)?;
    }
    node.set_last_seen(row.last_seen.map(from_db_timestamp));
    if let Some(kinds) = row
        .kinds
        .and_then(|kinds| serde_json::from_value::<Vec<String>>(kinds).ok())
    {
        node.set_kinds(kinds);
    }
    node.set_capacity_details(
        u32::try_from(row.cpu_cores).unwrap_or(0),
        row.memory_total_mb.max(0).cast_unsigned(),
        row.disk_total_gb.max(0).cast_unsigned(),
        row.cpu_overallocate_percent,
        row.memory_overallocate_percent,
        row.disk_overallocate_percent,
    )?;
    let storage_pools =
        serde_json::from_value::<Vec<StoragePoolReading>>(row.storage_pools).unwrap_or_default();
    node.record_readings(NodeReadings {
        load_centi: u32::try_from(row.cpu_load_centi).unwrap_or(0),
        memory_used_mb: row.memory_used_mb.max(0).cast_unsigned(),
        disk_used_gb: row.disk_used_gb.max(0).cast_unsigned(),
        storage_pools,
        rx_bytes: row.bandwidth_rx_bytes.max(0).cast_unsigned(),
        tx_bytes: row.bandwidth_tx_bytes.max(0).cast_unsigned(),
    });
    restore_observed(
        &mut node,
        row.observed_state,
        row.observed_at,
        row.observed_boot_id.as_deref(),
        row.observed_revision,
        row.observed_capabilities,
    )?;
    Ok(node)
}

/// Restore the stored observed state and capability snapshot, validating the
/// columns against the snapshot.
fn restore_observed(
    node: &mut Node,
    observed_state: Option<serde_json::Value>,
    observed_at: Option<DateTimeWithTimeZone>,
    observed_boot_id: Option<&str>,
    observed_revision: Option<i64>,
    observed_capabilities: Option<serde_json::Value>,
) -> Result<(), DomainError> {
    if let Some(value) = observed_state {
        let state: NodeObservedState = serde_json::from_value(value)
            .map_err(|error| DomainError::validation("observed_state", error.to_string()))?;
        let observed_at = observed_at
            .map(from_db_timestamp)
            .ok_or_else(|| DomainError::validation("observed_at", "missing with observed state"))?;
        if observed_at != state.observed_at() {
            return Err(DomainError::validation(
                "observed_at",
                "does not match the observed state",
            ));
        }
        if observed_boot_id != Some(state.boot_id()) {
            return Err(DomainError::validation(
                "observed_boot_id",
                "does not match the observed state",
            ));
        }
        let revision = observed_revision.and_then(|revision| u64::try_from(revision).ok());
        if revision != Some(state.revision()) {
            return Err(DomainError::validation(
                "observed_revision",
                "does not match the observed state",
            ));
        }
        node.restore_observed_state(state);
        return Ok(());
    }
    if observed_at.is_some() || observed_boot_id.is_some() || observed_revision.is_some() {
        return Err(DomainError::validation(
            "observed_state",
            "observation columns are present without a snapshot",
        ));
    }
    if let Some(value) = observed_capabilities {
        let capabilities: NodeCapabilities = serde_json::from_value(value)
            .map_err(|error| DomainError::validation("observed_capabilities", error.to_string()))?;
        node.record_capabilities(capabilities);
    }
    Ok(())
}

/// Store a `jiff` instant in the column Postgres uses.
fn to_db_timestamp(instant: jiff::Timestamp) -> DateTimeWithTimeZone {
    crate::timestamp::to_db(instant)
}

/// Read a column value back into a `jiff` instant.
fn from_db_timestamp(value: DateTimeWithTimeZone) -> jiff::Timestamp {
    crate::timestamp::from_db(value)
}

fn to_db_capacity(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// Encode the tag set as a json array.
fn tags_to_json(node: &Node) -> serde_json::Value {
    serde_json::to_value(node.tags()).unwrap_or_else(|_| serde_json::Value::Array(Vec::new()))
}

/// Decode a json array of strings.
fn from_string_json(value: &serde_json::Value) -> Vec<String> {
    serde_json::from_value(value.clone()).unwrap_or_default()
}

/// Encode the storage pool readings as a json array.
fn storage_pools_to_json(readings: &NodeReadings) -> serde_json::Value {
    serde_json::to_value(&readings.storage_pools)
        .unwrap_or_else(|_| serde_json::Value::Array(Vec::new()))
}

fn to_db_upload_size(value: u64) -> Result<i64, DomainError> {
    i64::try_from(value)
        .map_err(|_| DomainError::validation("upload_size_bytes", "must not exceed i64::MAX"))
}

/// Encode the stored observed state as jsonb, when present.
fn observed_state_json(node: &Node) -> Result<Option<serde_json::Value>, DomainError> {
    node.observed_state()
        .map(|state| {
            serde_json::to_value(state)
                .map_err(|error| DomainError::validation("observed_state", error.to_string()))
        })
        .transpose()
}

/// Encode the capability snapshot as jsonb.
fn observed_capabilities_json(node: &Node) -> Result<serde_json::Value, DomainError> {
    serde_json::to_value(node.capabilities())
        .map_err(|error| DomainError::validation("observed_capabilities", error.to_string()))
}

/// Store a state revision in the bigint column.
fn to_db_revision(revision: u64) -> Result<i64, DomainError> {
    i64::try_from(revision)
        .map_err(|_| DomainError::validation("observed_revision", "must not exceed i64::MAX"))
}
