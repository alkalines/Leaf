//! `Pg` adapters for the networking ports.

use async_trait::async_trait;
use db_entities::parity::security_group as row_security_group;
use domain_networking::{
    BandwidthRecord, BandwidthSample, DnsServer, DnsServerId, DnsServerRepository, DnsZone,
    DnsZoneId, DnsZoneRepository, DomainForwarding, DomainForwardingId, DomainForwardingRepository,
    IpLogEntry, IpPool, IpPoolId, IpPoolRepository, Ipv6Subnet, Ipv6SubnetId, Ipv6SubnetRepository,
    NatGateway, NatGatewayId, NetworkOperationsRepository, Peering, PeeringId, SecurityGroup,
    SecurityGroupId, SecurityGroupRepository, ServerGroupId, Vpc, VpcId, VpcRepository,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, Set,
};

use crate::aggregate::{decode, encode, pg_crud_repository};

/// `ip_pools` behind `IpPoolRepository`.
#[derive(Debug, Clone)]
pub struct PgIpPoolRepository {
    connection: DatabaseConnection,
}

impl PgIpPoolRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl IpPoolRepository for PgIpPoolRepository {
    async fn create(&self, pool: &IpPool) -> Result<(), DomainError> {
        db_entities::parity::ip_pool::ActiveModel {
            id: Set(pool.id().as_uuid()),
            payload: Set(encode(pool)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(&self, id: IpPoolId) -> Result<Option<IpPool>, DomainError> {
        let row = db_entities::parity::ip_pool::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn update(&self, pool: &IpPool) -> Result<(), DomainError> {
        let existing = db_entities::parity::ip_pool::Entity::find_by_id(pool.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("ip pool"))?;
        let mut active: db_entities::parity::ip_pool::ActiveModel = existing.into();
        active.payload = Set(encode(pool)?);
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn delete(&self, id: IpPoolId) -> Result<(), DomainError> {
        db_entities::parity::ip_pool::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list(&self) -> Result<Vec<IpPool>, DomainError> {
        let rows = db_entities::parity::ip_pool::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }

    async fn list_by_node(&self, node: NodeId) -> Result<Vec<IpPool>, DomainError> {
        let pools: Vec<IpPool> = self.list().await?;
        Ok(pools
            .into_iter()
            .filter(|pool| pool.nodes().contains(&node))
            .collect())
    }
}

pg_crud_repository!(
    /// `security_groups` behind `SecurityGroupRepository`.
    PgSecurityGroupRepository,
    SecurityGroupRepository,
    SecurityGroup,
    row_security_group,
    SecurityGroupId,
    "security group"
);

/// `ipv6_subnets` behind `Ipv6SubnetRepository`.
#[derive(Debug, Clone)]
pub struct PgIpv6SubnetRepository {
    connection: DatabaseConnection,
}

impl PgIpv6SubnetRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl Ipv6SubnetRepository for PgIpv6SubnetRepository {
    async fn create(&self, subnet: &Ipv6Subnet) -> Result<(), DomainError> {
        db_entities::parity::ipv6_subnet::ActiveModel {
            id: Set(subnet.id().as_uuid()),
            payload: Set(encode(subnet)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(&self, id: Ipv6SubnetId) -> Result<Option<Ipv6Subnet>, DomainError> {
        let row = db_entities::parity::ipv6_subnet::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn update(&self, subnet: &Ipv6Subnet) -> Result<(), DomainError> {
        let existing = db_entities::parity::ipv6_subnet::Entity::find_by_id(subnet.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("ipv6 subnet"))?;
        let mut active: db_entities::parity::ipv6_subnet::ActiveModel = existing.into();
        active.payload = Set(encode(subnet)?);
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn delete(&self, id: Ipv6SubnetId) -> Result<(), DomainError> {
        db_entities::parity::ipv6_subnet::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Ipv6Subnet>, DomainError> {
        let rows = db_entities::parity::ipv6_subnet::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }

    async fn list_by_node(&self, node: NodeId) -> Result<Vec<Ipv6Subnet>, DomainError> {
        let subnets: Vec<Ipv6Subnet> = self.list().await?;
        Ok(subnets
            .into_iter()
            .filter(|subnet| subnet.nodes().contains(&node))
            .collect())
    }
}

/// `vpcs` behind `VpcRepository`.
#[derive(Debug, Clone)]
pub struct PgVpcRepository {
    connection: DatabaseConnection,
}

impl PgVpcRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl VpcRepository for PgVpcRepository {
    async fn create(&self, vpc: &Vpc) -> Result<(), DomainError> {
        db_entities::parity::vpc::ActiveModel {
            id: Set(vpc.id().as_uuid()),
            owner: Set(vpc.owner().as_uuid()),
            server_group: Set(vpc.server_group().as_uuid()),
            payload: Set(encode(vpc)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(&self, id: VpcId) -> Result<Option<Vpc>, DomainError> {
        let row = db_entities::parity::vpc::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn update(&self, vpc: &Vpc) -> Result<(), DomainError> {
        let existing = db_entities::parity::vpc::Entity::find_by_id(vpc.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("vpc"))?;
        let mut active: db_entities::parity::vpc::ActiveModel = existing.into();
        active.owner = Set(vpc.owner().as_uuid());
        active.server_group = Set(vpc.server_group().as_uuid());
        active.payload = Set(encode(vpc)?);
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn delete(&self, id: VpcId) -> Result<(), DomainError> {
        db_entities::parity::vpc::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Vpc>, DomainError> {
        let rows = db_entities::parity::vpc::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }

    async fn list_by_group(&self, group: ServerGroupId) -> Result<Vec<Vpc>, DomainError> {
        let rows = db_entities::parity::vpc::Entity::find()
            .filter(db_entities::parity::vpc::Column::ServerGroup.eq(group.as_uuid()))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }
}

/// `nat_gateways`, `peerings`, `ip_logs`, `bandwidth_records`, and
/// `bandwidth_samples` behind `NetworkOperationsRepository`.
#[derive(Debug, Clone)]
pub struct PgNetworkOperationsRepository {
    connection: DatabaseConnection,
}

impl PgNetworkOperationsRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl NetworkOperationsRepository for PgNetworkOperationsRepository {
    async fn save_nat(&self, gateway: &NatGateway) -> Result<(), DomainError> {
        upsert_payload(
            &self.connection,
            NatTable,
            gateway.id().as_uuid(),
            encode(gateway)?,
        )
        .await
    }

    async fn find_nat(&self, id: NatGatewayId) -> Result<Option<NatGateway>, DomainError> {
        find_payload(&self.connection, NatTable, id.as_uuid()).await
    }

    async fn list_nat_by_subnet(
        &self,
        subnet_id: domain_networking::VpcSubnetId,
    ) -> Result<Vec<NatGateway>, DomainError> {
        let all: Vec<NatGateway> = list_payloads(&self.connection, NatTable).await?;
        Ok(all
            .into_iter()
            .filter(|gateway| gateway.subnet_id() == subnet_id)
            .collect())
    }

    async fn save_peering(&self, peering: &Peering) -> Result<(), DomainError> {
        upsert_payload(
            &self.connection,
            PeeringTable,
            peering.id().as_uuid(),
            encode(peering)?,
        )
        .await
    }

    async fn find_peering(&self, id: PeeringId) -> Result<Option<Peering>, DomainError> {
        find_payload(&self.connection, PeeringTable, id.as_uuid()).await
    }

    async fn list_peerings(&self) -> Result<Vec<Peering>, DomainError> {
        list_payloads(&self.connection, PeeringTable).await
    }

    async fn append_ip_log(&self, entry: &IpLogEntry) -> Result<(), DomainError> {
        db_entities::parity::ip_log::ActiveModel {
            id: Set(entry.id().as_uuid()),
            server_id: Set(entry.server_id().map(|id| id.as_uuid())),
            payload: Set(encode(entry)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list_ip_log(&self, server_id: ServerId) -> Result<Vec<IpLogEntry>, DomainError> {
        let rows = db_entities::parity::ip_log::Entity::find()
            .filter(db_entities::parity::ip_log::Column::ServerId.eq(server_id.as_uuid()))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }

    async fn list_all_ip_logs(&self) -> Result<Vec<IpLogEntry>, DomainError> {
        let rows = db_entities::parity::ip_log::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }

    async fn save_bandwidth(&self, record: &BandwidthRecord) -> Result<(), DomainError> {
        let existing = db_entities::parity::bandwidth_record::Entity::find()
            .filter(
                db_entities::parity::bandwidth_record::Column::ServerId
                    .eq(record.server_id.as_uuid()),
            )
            .filter(db_entities::parity::bandwidth_record::Column::Month.eq(record.month.as_str()))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        match existing {
            Some(row) => {
                let mut active: db_entities::parity::bandwidth_record::ActiveModel = row.into();
                active.payload = Set(encode(record)?);
                active
                    .update(&self.connection)
                    .await
                    .map_err(crate::error::from_db_err)?;
            }
            None => {
                db_entities::parity::bandwidth_record::ActiveModel {
                    id: Set(uuid::Uuid::now_v7()),
                    server_id: Set(record.server_id.as_uuid()),
                    month: Set(record.month.clone()),
                    payload: Set(encode(record)?),
                }
                .insert(&self.connection)
                .await
                .map_err(crate::error::from_db_err)?;
            }
        }
        Ok(())
    }

    async fn find_bandwidth(
        &self,
        server_id: ServerId,
        month: &str,
    ) -> Result<Option<BandwidthRecord>, DomainError> {
        let row = db_entities::parity::bandwidth_record::Entity::find()
            .filter(db_entities::parity::bandwidth_record::Column::ServerId.eq(server_id.as_uuid()))
            .filter(db_entities::parity::bandwidth_record::Column::Month.eq(month))
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn list_bandwidth(
        &self,
        server_id: ServerId,
    ) -> Result<Vec<BandwidthRecord>, DomainError> {
        let rows = db_entities::parity::bandwidth_record::Entity::find()
            .filter(db_entities::parity::bandwidth_record::Column::ServerId.eq(server_id.as_uuid()))
            .order_by_desc(db_entities::parity::bandwidth_record::Column::Month)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }

    async fn append_bandwidth_sample(&self, sample: &BandwidthSample) -> Result<(), DomainError> {
        db_entities::parity::bandwidth_sample::ActiveModel {
            id: Set(uuid::Uuid::now_v7()),
            server_id: Set(sample.server_id.as_uuid()),
            payload: Set(encode(sample)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list_bandwidth_samples(
        &self,
        server_id: ServerId,
        from: jiff::Timestamp,
        to: jiff::Timestamp,
    ) -> Result<Vec<BandwidthSample>, DomainError> {
        let rows = db_entities::parity::bandwidth_sample::Entity::find()
            .filter(db_entities::parity::bandwidth_sample::Column::ServerId.eq(server_id.as_uuid()))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        let mut samples: Vec<BandwidthSample> = rows
            .into_iter()
            .map(|row| decode(&row.payload))
            .collect::<Result<_, _>>()?;
        samples.retain(|sample| sample.at >= from && sample.at <= to);
        samples.sort_by_key(|sample| sample.at);
        Ok(samples)
    }
}

/// Which payload table an upsert touches.
#[derive(Clone, Copy)]
enum PayloadTable {
    Nat,
    Peering,
}

use PayloadTable::{Nat as NatTable, Peering as PeeringTable};

async fn upsert_payload(
    connection: &DatabaseConnection,
    table: PayloadTable,
    id: uuid::Uuid,
    payload: serde_json::Value,
) -> Result<(), DomainError> {
    use sea_orm::EntityTrait as _;

    match table {
        PayloadTable::Nat => {
            let existing = db_entities::parity::nat_gateway::Entity::find_by_id(id)
                .one(connection)
                .await
                .map_err(crate::error::from_db_err)?;
            match existing {
                Some(row) => {
                    let mut active: db_entities::parity::nat_gateway::ActiveModel = row.into();
                    active.payload = Set(payload);
                    active
                        .update(connection)
                        .await
                        .map_err(crate::error::from_db_err)?;
                }
                None => {
                    db_entities::parity::nat_gateway::ActiveModel {
                        id: Set(id),
                        payload: Set(payload),
                    }
                    .insert(connection)
                    .await
                    .map_err(crate::error::from_db_err)?;
                }
            }
        }
        PayloadTable::Peering => {
            let existing = db_entities::parity::peering::Entity::find_by_id(id)
                .one(connection)
                .await
                .map_err(crate::error::from_db_err)?;
            match existing {
                Some(row) => {
                    let mut active: db_entities::parity::peering::ActiveModel = row.into();
                    active.payload = Set(payload);
                    active
                        .update(connection)
                        .await
                        .map_err(crate::error::from_db_err)?;
                }
                None => {
                    db_entities::parity::peering::ActiveModel {
                        id: Set(id),
                        payload: Set(payload),
                    }
                    .insert(connection)
                    .await
                    .map_err(crate::error::from_db_err)?;
                }
            }
        }
    }
    Ok(())
}

async fn find_payload<T: serde::de::DeserializeOwned>(
    connection: &DatabaseConnection,
    table: PayloadTable,
    id: uuid::Uuid,
) -> Result<Option<T>, DomainError> {
    let payload = match table {
        PayloadTable::Nat => db_entities::parity::nat_gateway::Entity::find_by_id(id)
            .one(connection)
            .await
            .map_err(crate::error::from_db_err)?
            .map(|row| row.payload),
        PayloadTable::Peering => db_entities::parity::peering::Entity::find_by_id(id)
            .one(connection)
            .await
            .map_err(crate::error::from_db_err)?
            .map(|row| row.payload),
    };
    payload.map(|payload| decode(&payload)).transpose()
}

async fn list_payloads<T: serde::de::DeserializeOwned>(
    connection: &DatabaseConnection,
    table: PayloadTable,
) -> Result<Vec<T>, DomainError> {
    let payloads: Vec<serde_json::Value> = match table {
        PayloadTable::Nat => db_entities::parity::nat_gateway::Entity::find()
            .all(connection)
            .await
            .map_err(crate::error::from_db_err)?
            .into_iter()
            .map(|row| row.payload)
            .collect(),
        PayloadTable::Peering => db_entities::parity::peering::Entity::find()
            .all(connection)
            .await
            .map_err(crate::error::from_db_err)?
            .into_iter()
            .map(|row| row.payload)
            .collect(),
    };
    payloads
        .into_iter()
        .map(|payload| decode(&payload))
        .collect()
}

/// `dns_servers` behind `DnsServerRepository`.
#[derive(Debug, Clone)]
pub struct PgDnsServerRepository {
    connection: DatabaseConnection,
}

impl PgDnsServerRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl DnsServerRepository for PgDnsServerRepository {
    async fn create(&self, server: &DnsServer) -> Result<(), DomainError> {
        db_entities::parity::dns_server::ActiveModel {
            id: Set(server.id().as_uuid()),
            payload: Set(encode(server)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(&self, id: DnsServerId) -> Result<Option<DnsServer>, DomainError> {
        let row = db_entities::parity::dns_server::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn update(&self, server: &DnsServer) -> Result<(), DomainError> {
        let existing = db_entities::parity::dns_server::Entity::find_by_id(server.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("dns server"))?;
        let mut active: db_entities::parity::dns_server::ActiveModel = existing.into();
        active.payload = Set(encode(server)?);
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn delete(&self, id: DnsServerId) -> Result<(), DomainError> {
        db_entities::parity::dns_server::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list(&self) -> Result<Vec<DnsServer>, DomainError> {
        let rows = db_entities::parity::dns_server::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }
}

/// `dns_zones` behind `DnsZoneRepository`.
#[derive(Debug, Clone)]
pub struct PgDnsZoneRepository {
    connection: DatabaseConnection,
}

impl PgDnsZoneRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl DnsZoneRepository for PgDnsZoneRepository {
    async fn create(&self, zone: &DnsZone) -> Result<(), DomainError> {
        db_entities::parity::dns_zone::ActiveModel {
            id: Set(zone.id().as_uuid()),
            server_id: Set(zone.server_id().as_uuid()),
            payload: Set(encode(zone)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(&self, id: DnsZoneId) -> Result<Option<DnsZone>, DomainError> {
        let row = db_entities::parity::dns_zone::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn update(&self, zone: &DnsZone) -> Result<(), DomainError> {
        let existing = db_entities::parity::dns_zone::Entity::find_by_id(zone.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("dns zone"))?;
        let mut active: db_entities::parity::dns_zone::ActiveModel = existing.into();
        active.server_id = Set(zone.server_id().as_uuid());
        active.payload = Set(encode(zone)?);
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn delete(&self, id: DnsZoneId) -> Result<(), DomainError> {
        db_entities::parity::dns_zone::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list(&self) -> Result<Vec<DnsZone>, DomainError> {
        let rows = db_entities::parity::dns_zone::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }

    async fn list_by_server(&self, server_id: DnsServerId) -> Result<Vec<DnsZone>, DomainError> {
        let rows = db_entities::parity::dns_zone::Entity::find()
            .filter(db_entities::parity::dns_zone::Column::ServerId.eq(server_id.as_uuid()))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }
}

/// `domain_forwardings` behind `DomainForwardingRepository`.
#[derive(Debug, Clone)]
pub struct PgDomainForwardingRepository {
    connection: DatabaseConnection,
}

impl PgDomainForwardingRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl DomainForwardingRepository for PgDomainForwardingRepository {
    async fn create(&self, entry: &DomainForwarding) -> Result<(), DomainError> {
        db_entities::parity::domain_forwarding::ActiveModel {
            id: Set(entry.id().as_uuid()),
            node_id: Set(entry.node_id().as_uuid()),
            payload: Set(encode(entry)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(
        &self,
        id: DomainForwardingId,
    ) -> Result<Option<DomainForwarding>, DomainError> {
        let row = db_entities::parity::domain_forwarding::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn delete(&self, id: DomainForwardingId) -> Result<(), DomainError> {
        db_entities::parity::domain_forwarding::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list(&self) -> Result<Vec<DomainForwarding>, DomainError> {
        let rows = db_entities::parity::domain_forwarding::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }

    async fn list_by_node(&self, node: NodeId) -> Result<Vec<DomainForwarding>, DomainError> {
        let rows = db_entities::parity::domain_forwarding::Entity::find()
            .filter(db_entities::parity::domain_forwarding::Column::NodeId.eq(node.as_uuid()))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }
}
