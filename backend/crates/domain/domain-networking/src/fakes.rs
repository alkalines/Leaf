//! In-memory doubles for the networking repository ports, behind the `fakes` feature.

use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};

use crate::dns::{DnsServer, DnsZone, DomainForwarding};
use crate::ids::{
    DnsServerId, DnsZoneId, DomainForwardingId, IpPoolId, Ipv6SubnetId, NatGatewayId, PeeringId,
    SecurityGroupId, ServerGroupId, VpcId, VpcSubnetId,
};
use crate::pool::{IpLogEntry, IpPool, Ipv6Subnet};
use crate::ports::{
    BandwidthRecord, BandwidthSample, DnsServerRepository, DnsZoneRepository,
    DomainForwardingRepository, IpPoolRepository, Ipv6SubnetRepository,
    NetworkOperationsRepository, SecurityGroupRepository, VpcRepository,
};
use crate::vpc::{NatGateway, Peering, SecurityGroup, Vpc};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An [`IpPoolRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryIpPoolRepository {
    pools: Mutex<Vec<IpPool>>,
}

#[async_trait]
impl IpPoolRepository for InMemoryIpPoolRepository {
    async fn create(&self, pool: &IpPool) -> Result<(), DomainError> {
        let mut pools = lock(&self.pools);
        if pools.iter().any(|stored| stored.id() == pool.id()) {
            return Err(DomainError::conflict("ip pool already exists"));
        }
        pools.push(pool.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: IpPoolId) -> Result<Option<IpPool>, DomainError> {
        Ok(lock(&self.pools)
            .iter()
            .find(|pool| pool.id() == id)
            .cloned())
    }

    async fn update(&self, pool: &IpPool) -> Result<(), DomainError> {
        let mut pools = lock(&self.pools);
        let stored = pools
            .iter_mut()
            .find(|stored| stored.id() == pool.id())
            .ok_or_else(|| DomainError::not_found("ip pool"))?;
        *stored = pool.clone();
        Ok(())
    }

    async fn delete(&self, id: IpPoolId) -> Result<(), DomainError> {
        lock(&self.pools).retain(|pool| pool.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<IpPool>, DomainError> {
        Ok(lock(&self.pools).clone())
    }

    async fn list_by_node(&self, node: NodeId) -> Result<Vec<IpPool>, DomainError> {
        Ok(lock(&self.pools)
            .iter()
            .filter(|pool| pool.nodes().contains(&node))
            .cloned()
            .collect())
    }
}

/// An [`Ipv6SubnetRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryIpv6SubnetRepository {
    subnets: Mutex<Vec<Ipv6Subnet>>,
}

#[async_trait]
impl Ipv6SubnetRepository for InMemoryIpv6SubnetRepository {
    async fn create(&self, subnet: &Ipv6Subnet) -> Result<(), DomainError> {
        let mut subnets = lock(&self.subnets);
        if subnets.iter().any(|stored| stored.id() == subnet.id()) {
            return Err(DomainError::conflict("ipv6 subnet already exists"));
        }
        subnets.push(subnet.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: Ipv6SubnetId) -> Result<Option<Ipv6Subnet>, DomainError> {
        Ok(lock(&self.subnets)
            .iter()
            .find(|subnet| subnet.id() == id)
            .cloned())
    }

    async fn update(&self, subnet: &Ipv6Subnet) -> Result<(), DomainError> {
        let mut subnets = lock(&self.subnets);
        let stored = subnets
            .iter_mut()
            .find(|stored| stored.id() == subnet.id())
            .ok_or_else(|| DomainError::not_found("ipv6 subnet"))?;
        *stored = subnet.clone();
        Ok(())
    }

    async fn delete(&self, id: Ipv6SubnetId) -> Result<(), DomainError> {
        lock(&self.subnets).retain(|subnet| subnet.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Ipv6Subnet>, DomainError> {
        Ok(lock(&self.subnets).clone())
    }

    async fn list_by_node(&self, node: NodeId) -> Result<Vec<Ipv6Subnet>, DomainError> {
        Ok(lock(&self.subnets)
            .iter()
            .filter(|subnet| subnet.nodes().contains(&node))
            .cloned()
            .collect())
    }
}

/// A [`VpcRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryVpcRepository {
    vpcs: Mutex<Vec<Vpc>>,
}

#[async_trait]
impl VpcRepository for InMemoryVpcRepository {
    async fn create(&self, vpc: &Vpc) -> Result<(), DomainError> {
        let mut vpcs = lock(&self.vpcs);
        if vpcs.iter().any(|stored| stored.id() == vpc.id()) {
            return Err(DomainError::conflict("vpc already exists"));
        }
        vpcs.push(vpc.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: VpcId) -> Result<Option<Vpc>, DomainError> {
        Ok(lock(&self.vpcs).iter().find(|vpc| vpc.id() == id).cloned())
    }

    async fn update(&self, vpc: &Vpc) -> Result<(), DomainError> {
        let mut vpcs = lock(&self.vpcs);
        let stored = vpcs
            .iter_mut()
            .find(|stored| stored.id() == vpc.id())
            .ok_or_else(|| DomainError::not_found("vpc"))?;
        *stored = vpc.clone();
        Ok(())
    }

    async fn delete(&self, id: VpcId) -> Result<(), DomainError> {
        lock(&self.vpcs).retain(|vpc| vpc.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<Vpc>, DomainError> {
        Ok(lock(&self.vpcs).clone())
    }

    async fn list_by_group(&self, group: ServerGroupId) -> Result<Vec<Vpc>, DomainError> {
        Ok(lock(&self.vpcs)
            .iter()
            .filter(|vpc| vpc.server_group() == group)
            .cloned()
            .collect())
    }
}

/// A [`SecurityGroupRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemorySecurityGroupRepository {
    groups: Mutex<Vec<SecurityGroup>>,
}

#[async_trait]
impl SecurityGroupRepository for InMemorySecurityGroupRepository {
    async fn create(&self, group: &SecurityGroup) -> Result<(), DomainError> {
        let mut groups = lock(&self.groups);
        if groups.iter().any(|stored| stored.id() == group.id()) {
            return Err(DomainError::conflict("security group already exists"));
        }
        groups.push(group.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: SecurityGroupId) -> Result<Option<SecurityGroup>, DomainError> {
        Ok(lock(&self.groups)
            .iter()
            .find(|group| group.id() == id)
            .cloned())
    }

    async fn update(&self, group: &SecurityGroup) -> Result<(), DomainError> {
        let mut groups = lock(&self.groups);
        let stored = groups
            .iter_mut()
            .find(|stored| stored.id() == group.id())
            .ok_or_else(|| DomainError::not_found("security group"))?;
        *stored = group.clone();
        Ok(())
    }

    async fn delete(&self, id: SecurityGroupId) -> Result<(), DomainError> {
        lock(&self.groups).retain(|group| group.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<SecurityGroup>, DomainError> {
        Ok(lock(&self.groups).clone())
    }
}

/// The in-memory state behind [`InMemoryNetworkOperationsRepository`].
#[derive(Debug, Default)]
struct OperationsStore {
    nats: Vec<NatGateway>,
    peerings: Vec<Peering>,
    ip_logs: Vec<IpLogEntry>,
    bandwidth: Vec<BandwidthRecord>,
    samples: Vec<BandwidthSample>,
}

/// A [`NetworkOperationsRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryNetworkOperationsRepository {
    store: Mutex<OperationsStore>,
}

#[async_trait]
impl NetworkOperationsRepository for InMemoryNetworkOperationsRepository {
    async fn save_nat(&self, gateway: &NatGateway) -> Result<(), DomainError> {
        let mut store = lock(&self.store);
        store.nats.retain(|stored| stored.id() != gateway.id());
        store.nats.push(gateway.clone());
        Ok(())
    }

    async fn find_nat(&self, id: NatGatewayId) -> Result<Option<NatGateway>, DomainError> {
        Ok(lock(&self.store)
            .nats
            .iter()
            .find(|gateway| gateway.id() == id)
            .cloned())
    }

    async fn list_nat_by_subnet(
        &self,
        subnet_id: VpcSubnetId,
    ) -> Result<Vec<NatGateway>, DomainError> {
        Ok(lock(&self.store)
            .nats
            .iter()
            .filter(|gateway| gateway.subnet_id() == subnet_id)
            .cloned()
            .collect())
    }

    async fn save_peering(&self, peering: &Peering) -> Result<(), DomainError> {
        let mut store = lock(&self.store);
        store.peerings.retain(|stored| stored.id() != peering.id());
        store.peerings.push(peering.clone());
        Ok(())
    }

    async fn find_peering(&self, id: PeeringId) -> Result<Option<Peering>, DomainError> {
        Ok(lock(&self.store)
            .peerings
            .iter()
            .find(|peering| peering.id() == id)
            .cloned())
    }

    async fn list_peerings(&self) -> Result<Vec<Peering>, DomainError> {
        Ok(lock(&self.store).peerings.clone())
    }

    async fn append_ip_log(&self, entry: &IpLogEntry) -> Result<(), DomainError> {
        lock(&self.store).ip_logs.push(entry.clone());
        Ok(())
    }

    async fn list_ip_log(&self, server_id: ServerId) -> Result<Vec<IpLogEntry>, DomainError> {
        Ok(lock(&self.store)
            .ip_logs
            .iter()
            .filter(|entry| entry.server_id() == Some(server_id))
            .cloned()
            .collect())
    }

    async fn list_all_ip_logs(&self) -> Result<Vec<IpLogEntry>, DomainError> {
        Ok(lock(&self.store).ip_logs.clone())
    }

    async fn save_bandwidth(&self, record: &BandwidthRecord) -> Result<(), DomainError> {
        let mut store = lock(&self.store);
        store.bandwidth.retain(|stored| {
            !(stored.server_id == record.server_id && stored.month == record.month)
        });
        store.bandwidth.push(record.clone());
        Ok(())
    }

    async fn find_bandwidth(
        &self,
        server_id: ServerId,
        month: &str,
    ) -> Result<Option<BandwidthRecord>, DomainError> {
        Ok(lock(&self.store)
            .bandwidth
            .iter()
            .find(|stored| stored.server_id == server_id && stored.month == month)
            .cloned())
    }

    async fn list_bandwidth(
        &self,
        server_id: ServerId,
    ) -> Result<Vec<BandwidthRecord>, DomainError> {
        let mut records: Vec<BandwidthRecord> = lock(&self.store)
            .bandwidth
            .iter()
            .filter(|stored| stored.server_id == server_id)
            .cloned()
            .collect();
        records.sort_by(|a, b| b.month.cmp(&a.month));
        Ok(records)
    }

    async fn append_bandwidth_sample(&self, sample: &BandwidthSample) -> Result<(), DomainError> {
        lock(&self.store).samples.push(sample.clone());
        Ok(())
    }

    async fn list_bandwidth_samples(
        &self,
        server_id: ServerId,
        from: jiff::Timestamp,
        to: jiff::Timestamp,
    ) -> Result<Vec<BandwidthSample>, DomainError> {
        let mut samples: Vec<BandwidthSample> = lock(&self.store)
            .samples
            .iter()
            .filter(|sample| sample.server_id == server_id && sample.at >= from && sample.at <= to)
            .cloned()
            .collect();
        samples.sort_by_key(|sample| sample.at);
        Ok(samples)
    }
}

/// A [`DnsServerRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryDnsServerRepository {
    servers: Mutex<Vec<DnsServer>>,
}

#[async_trait]
impl DnsServerRepository for InMemoryDnsServerRepository {
    async fn create(&self, server: &DnsServer) -> Result<(), DomainError> {
        let mut servers = lock(&self.servers);
        if servers.iter().any(|stored| stored.id() == server.id()) {
            return Err(DomainError::conflict("dns server already exists"));
        }
        servers.push(server.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: DnsServerId) -> Result<Option<DnsServer>, DomainError> {
        Ok(lock(&self.servers)
            .iter()
            .find(|server| server.id() == id)
            .cloned())
    }

    async fn update(&self, server: &DnsServer) -> Result<(), DomainError> {
        let mut servers = lock(&self.servers);
        let stored = servers
            .iter_mut()
            .find(|stored| stored.id() == server.id())
            .ok_or_else(|| DomainError::not_found("dns server"))?;
        *stored = server.clone();
        Ok(())
    }

    async fn delete(&self, id: DnsServerId) -> Result<(), DomainError> {
        lock(&self.servers).retain(|server| server.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<DnsServer>, DomainError> {
        Ok(lock(&self.servers).clone())
    }
}

/// A [`DnsZoneRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryDnsZoneRepository {
    zones: Mutex<Vec<DnsZone>>,
}

#[async_trait]
impl DnsZoneRepository for InMemoryDnsZoneRepository {
    async fn create(&self, zone: &DnsZone) -> Result<(), DomainError> {
        let mut zones = lock(&self.zones);
        if zones.iter().any(|stored| stored.id() == zone.id()) {
            return Err(DomainError::conflict("dns zone already exists"));
        }
        zones.push(zone.clone());
        Ok(())
    }

    async fn find_by_id(&self, id: DnsZoneId) -> Result<Option<DnsZone>, DomainError> {
        Ok(lock(&self.zones)
            .iter()
            .find(|zone| zone.id() == id)
            .cloned())
    }

    async fn update(&self, zone: &DnsZone) -> Result<(), DomainError> {
        let mut zones = lock(&self.zones);
        let stored = zones
            .iter_mut()
            .find(|stored| stored.id() == zone.id())
            .ok_or_else(|| DomainError::not_found("dns zone"))?;
        *stored = zone.clone();
        Ok(())
    }

    async fn delete(&self, id: DnsZoneId) -> Result<(), DomainError> {
        lock(&self.zones).retain(|zone| zone.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<DnsZone>, DomainError> {
        Ok(lock(&self.zones).clone())
    }

    async fn list_by_server(&self, server_id: DnsServerId) -> Result<Vec<DnsZone>, DomainError> {
        Ok(lock(&self.zones)
            .iter()
            .filter(|zone| zone.server_id() == server_id)
            .cloned()
            .collect())
    }
}

/// A [`DomainForwardingRepository`] that keeps records in memory.
#[derive(Debug, Default)]
pub struct InMemoryDomainForwardingRepository {
    entries: Mutex<Vec<DomainForwarding>>,
}

#[async_trait]
impl DomainForwardingRepository for InMemoryDomainForwardingRepository {
    async fn create(&self, entry: &DomainForwarding) -> Result<(), DomainError> {
        let mut entries = lock(&self.entries);
        if entries.iter().any(|stored| stored.id() == entry.id()) {
            return Err(DomainError::conflict("forwarding already exists"));
        }
        entries.push(entry.clone());
        Ok(())
    }

    async fn find_by_id(
        &self,
        id: DomainForwardingId,
    ) -> Result<Option<DomainForwarding>, DomainError> {
        Ok(lock(&self.entries)
            .iter()
            .find(|entry| entry.id() == id)
            .cloned())
    }

    async fn delete(&self, id: DomainForwardingId) -> Result<(), DomainError> {
        lock(&self.entries).retain(|entry| entry.id() != id);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<DomainForwarding>, DomainError> {
        Ok(lock(&self.entries).clone())
    }

    async fn list_by_node(&self, node: NodeId) -> Result<Vec<DomainForwarding>, DomainError> {
        Ok(lock(&self.entries)
            .iter()
            .filter(|entry| entry.node_id() == node)
            .cloned()
            .collect())
    }
}
