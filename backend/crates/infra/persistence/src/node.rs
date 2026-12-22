//! `PgNodeRepository`: the `nodes` table behind the `NodeRepository` port.

use async_trait::async_trait;
use db_entities::node;
use domain_nodes::{
    Node, NodeReadings, NodeRepository, NodeScheme, NodeStatus, StoragePoolReading,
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
            pool_inventory: Set(pool_inventory_to_json(node)),
            location_inventory: Set(location_inventory_to_json(node)),
            reported_instances: Set(reported_instances_to_json(node)),
            allowed_storage_parents: Set(allowed_parents_to_json(node)),
            storage_locations: Set(storage_locations_to_json(node)),
            data_endpoint: Set(data_endpoint_to_json(node)),
            incus_config: Set(incus_to_json(node)),
            firewall_state: Set(firewall_state_to_json(node)),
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
        active.pool_inventory = Set(pool_inventory_to_json(node));
        active.location_inventory = Set(location_inventory_to_json(node));
        active.reported_instances = Set(reported_instances_to_json(node));
        active.allowed_storage_parents = Set(allowed_parents_to_json(node));
        active.storage_locations = Set(storage_locations_to_json(node));
        active.data_endpoint = Set(data_endpoint_to_json(node));
        active.incus_config = Set(incus_to_json(node));
        active.firewall_state = Set(firewall_state_to_json(node));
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
#[expect(
    clippy::too_many_lines,
    reason = "the row-to-entity mapping restores every node column in one place"
)]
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
    node.restore_snapshot_inventory(
        serde_json::from_value(row.reported_instances).unwrap_or_default(),
        serde_json::from_value(row.pool_inventory).unwrap_or_default(),
        serde_json::from_value(row.location_inventory).unwrap_or_default(),
    );
    node.restore_firewall_state(serde_json::from_value(row.firewall_state).unwrap_or_default());
    let parents =
        serde_json::from_value::<Vec<String>>(row.allowed_storage_parents).unwrap_or_default();
    if !parents.is_empty() {
        node.set_allowed_storage_parents(parents)?;
    }
    let locations =
        serde_json::from_value::<Vec<domain_nodes::StorageLocation>>(row.storage_locations)
            .unwrap_or_default();
    if !locations.is_empty() {
        node.set_storage_locations(locations)?;
    }
    let endpoint =
        serde_json::from_value::<domain_nodes::DataEndpoint>(row.data_endpoint).unwrap_or_default();
    if !endpoint.public_base_url.trim().is_empty() {
        node.set_data_endpoint(endpoint)?;
    }
    let incus =
        serde_json::from_value::<domain_nodes::IncusConfig>(row.incus_config).unwrap_or_default();
    node.set_incus(incus)?;
    Ok(node)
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

/// Encode the reported pool inventory as a json array.
fn pool_inventory_to_json(node: &Node) -> serde_json::Value {
    serde_json::to_value(node.pool_inventory())
        .unwrap_or_else(|_| serde_json::Value::Array(Vec::new()))
}

/// Encode the reported location inventory as a json array.
fn location_inventory_to_json(node: &Node) -> serde_json::Value {
    serde_json::to_value(node.location_inventory())
        .unwrap_or_else(|_| serde_json::Value::Array(Vec::new()))
}

/// Encode the reported instances as a json array.
fn reported_instances_to_json(node: &Node) -> serde_json::Value {
    serde_json::to_value(node.reported_instances())
        .unwrap_or_else(|_| serde_json::Value::Array(Vec::new()))
}

/// Encode the allowed storage parents as a json array.
fn allowed_parents_to_json(node: &Node) -> serde_json::Value {
    serde_json::to_value(node.allowed_storage_parents())
        .unwrap_or_else(|_| serde_json::Value::Array(Vec::new()))
}

/// Encode the storage locations as a json array.
fn storage_locations_to_json(node: &Node) -> serde_json::Value {
    serde_json::to_value(node.storage_locations())
        .unwrap_or_else(|_| serde_json::Value::Array(Vec::new()))
}

/// Encode the browser-facing data endpoint as json.
fn data_endpoint_to_json(node: &Node) -> serde_json::Value {
    serde_json::to_value(node.data_endpoint()).unwrap_or_else(|_| serde_json::json!({}))
}

/// Encode the desired Incus resources as json.
fn incus_to_json(node: &Node) -> serde_json::Value {
    serde_json::to_value(node.incus()).unwrap_or_else(|_| serde_json::json!({}))
}

/// Encode the reported firewall state as json.
fn firewall_state_to_json(node: &Node) -> serde_json::Value {
    serde_json::to_value(node.firewall()).unwrap_or_else(|_| serde_json::json!({}))
}
