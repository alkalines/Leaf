//! Networking: IP pools, IPv6 subnets, VPCs, security groups, bandwidth, and
//! DNS.

pub mod dns;
pub mod ids;
pub mod pool;
pub mod ports;
pub mod vpc;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use dns::{
    ConnectivityResult, DnsBackend, DnsRecord, DnsRole, DnsServer, DnsZone, DomainForwarding,
    ForwardProtocol, RecordType, SecretCipher, reverse_record_name, reverse_zone_name,
};
pub use ids::{
    DnsRecordId, DnsServerId, DnsZoneId, DomainForwardingId, IpAddressId, IpLogId, IpPoolId,
    Ipv4Cidr, Ipv6Cidr, Ipv6SubnetId, NatGatewayId, NodeGroupId, PeeringId, PoolAddress,
    SecurityGroupId, ServerGroupId, VpcId, VpcSubnetId,
};
pub use pool::{
    IpLogAction, IpLogEntry, IpPool, IpState, Ipv6Allocation, Ipv6Mode, Ipv6Subnet, PoolIp,
    ROUTER_PREFIX_LEN, router_address,
};
pub use ports::{
    BandwidthRecord, BandwidthSample, DnsServerRepository, DnsZoneRepository,
    DomainForwardingRepository, IpPoolRepository, Ipv6SubnetRepository,
    NetworkOperationsRepository, SecurityGroupRepository, VpcRepository,
};
pub use vpc::{
    NatGateway, Peering, PeeringState, RuleDirection, SecurityGroup, SecurityRule, Vpc,
    VpcNetworkSettings, VpcSubnet, VpcTopology,
};
#[cfg(feature = "fakes")]
#[cfg(test)]
mod contract_tests {
    use std::sync::Arc;

    use super::fakes::{
        InMemoryDnsServerRepository, InMemoryDnsZoneRepository, InMemoryDomainForwardingRepository,
        InMemoryIpPoolRepository, InMemoryIpv6SubnetRepository,
        InMemoryNetworkOperationsRepository, InMemorySecurityGroupRepository,
        InMemoryVpcRepository,
    };
    use super::ports::{
        DnsServerRepository, DnsZoneRepository, DomainForwardingRepository, IpPoolRepository,
        Ipv6SubnetRepository, NetworkOperationsRepository, SecurityGroupRepository, VpcRepository,
        run_dns_server_contract, run_dns_zone_contract, run_domain_forwarding_contract,
        run_ip_pool_contract, run_ipv6_subnet_contract, run_network_operations_contract,
        run_security_group_contract, run_vpc_contract,
    };

    #[tokio::test]
    async fn in_memory_ip_pool_repository_honours_the_contract() {
        run_ip_pool_contract(|| {
            Arc::new(InMemoryIpPoolRepository::default()) as Arc<dyn IpPoolRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_ipv6_subnet_repository_honours_the_contract() {
        run_ipv6_subnet_contract(|| {
            Arc::new(InMemoryIpv6SubnetRepository::default()) as Arc<dyn Ipv6SubnetRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_vpc_repository_honours_the_contract() {
        run_vpc_contract(|| Arc::new(InMemoryVpcRepository::default()) as Arc<dyn VpcRepository>)
            .await;
    }

    #[tokio::test]
    async fn in_memory_security_group_repository_honours_the_contract() {
        run_security_group_contract(|| {
            Arc::new(InMemorySecurityGroupRepository::default()) as Arc<dyn SecurityGroupRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_network_operations_repository_honours_the_contract() {
        run_network_operations_contract(|| {
            Arc::new(InMemoryNetworkOperationsRepository::default())
                as Arc<dyn NetworkOperationsRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_dns_server_repository_honours_the_contract() {
        run_dns_server_contract(|| {
            Arc::new(InMemoryDnsServerRepository::default()) as Arc<dyn DnsServerRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_dns_zone_repository_honours_the_contract() {
        run_dns_zone_contract(|| {
            Arc::new(InMemoryDnsZoneRepository::default()) as Arc<dyn DnsZoneRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_domain_forwarding_repository_honours_the_contract() {
        run_domain_forwarding_contract(|| {
            Arc::new(InMemoryDomainForwardingRepository::default())
                as Arc<dyn DomainForwardingRepository>
        })
        .await;
    }
}
