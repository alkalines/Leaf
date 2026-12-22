//! `firewall.*` handlers over the node firewall or the provider network port.

use agent_api as api;
use agent_core::firewall::DynamicMappingRequest;
use agent_core::network::{VpcSubnetConfig, VpcTunnelConfig};
use agent_core::provider::ExternalId;
use leaf_kernel::error::DomainError;
use serde_json::Value;

use super::{ProviderRequest, empty, ok, parse, respond_empty};
use crate::convert::{
    dynamic_mapping_to_api, firewall_state_to_api, firewall_target_from_api, rules_from_api,
};
use crate::error::action_error;
use crate::server::ActionServer;

impl ActionServer {
    pub(crate) async fn firewall_apply(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::ApplyFirewallRequest = parse(data)?;
        let rules = rules_from_api(&request.rules);
        if let Some(firewall) = &self.firewall {
            let target =
                firewall_target_from_api(&request).map_err(|error| action_error(&error))?;
            return respond_empty(firewall.apply_rules(&target, &rules).await);
        }
        let provider = self
            .registry
            .network_for_instance(&ExternalId::new(&request.provider_id))
            .await
            .map_err(|error| action_error(&error))?;
        respond_empty(
            provider
                .apply_firewall(&ExternalId::new(&request.provider_id), &rules)
                .await,
        )
    }

    pub(crate) async fn firewall_remove(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::RemoveFirewallRequest = parse(data)?;
        if let Some(firewall) = &self.firewall {
            return match firewall.bypass(&request.provider_id).await {
                Ok(()) | Err(DomainError::NotFound { .. }) => Ok(empty()),
                Err(error) => Err(action_error(&error)),
            };
        }
        let provider = self
            .registry
            .network_for_instance(&ExternalId::new(&request.provider_id))
            .await
            .map_err(|error| action_error(&error))?;
        respond_empty(
            provider
                .remove_firewall(&ExternalId::new(&request.provider_id))
                .await,
        )
    }

    pub(crate) async fn firewall_get(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::GetInstanceFirewallRequest = parse(data)?;
        let firewall = self.firewall.as_ref().ok_or_else(|| {
            api::ActionError::new(api::ErrorCode::Unsupported, "instance firewall")
        })?;
        let state = firewall
            .state(&request.provider_id)
            .await
            .map_err(|error| action_error(&error))?;
        ok(&firewall_state_to_api(&state))
    }

    pub(crate) async fn firewall_add_mapping(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::AddDynamicMappingRequest = parse(data)?;
        let firewall = self.firewall.as_ref().ok_or_else(|| {
            api::ActionError::new(api::ErrorCode::Unsupported, "instance firewall")
        })?;
        let mapping = firewall
            .add_mapping(
                &request.provider_id,
                &DynamicMappingRequest {
                    protocol: request.protocol,
                    public_port: request.public_port,
                    private_port: request.private_port,
                    ttl_seconds: request.ttl_seconds,
                    description: request.description,
                },
            )
            .await
            .map_err(|error| action_error(&error))?;
        ok(&api::AddDynamicMappingResponse {
            mapping: dynamic_mapping_to_api(&mapping),
        })
    }

    pub(crate) async fn firewall_remove_mapping(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::RemoveDynamicMappingRequest = parse(data)?;
        let firewall = self.firewall.as_ref().ok_or_else(|| {
            api::ActionError::new(api::ErrorCode::Unsupported, "instance firewall")
        })?;
        respond_empty(
            firewall
                .remove_mapping(&request.provider_id, &request.protocol, request.public_port)
                .await,
        )
    }

    pub(crate) async fn firewall_configure_vpc_subnet(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::ConfigureVpcSubnetRequest = parse(data)?;
        let provider = self
            .registry
            .network_providers()
            .into_iter()
            .next()
            .ok_or_else(|| api::ActionError::new(api::ErrorCode::Unsupported, "network"))?;
        respond_empty(
            provider
                .configure_vpc_subnet(&VpcSubnetConfig {
                    subnet_id: request.subnet_id,
                    cidr: request.cidr,
                    gateway: request.gateway,
                    dhcp: request.dhcp,
                })
                .await,
        )
    }

    pub(crate) async fn firewall_configure_vpc_tunnel(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::ConfigureVpcTunnelRequest = parse(data)?;
        let provider = self
            .registry
            .network_providers()
            .into_iter()
            .next()
            .ok_or_else(|| api::ActionError::new(api::ErrorCode::Unsupported, "network"))?;
        respond_empty(
            provider
                .configure_vpc_tunnel(&VpcTunnelConfig {
                    peering_id: request.peering_id,
                    local_vpc: request.local_vpc,
                    remote_vpc: request.remote_vpc,
                    endpoint: request.endpoint,
                })
                .await,
        )
    }

    pub(crate) async fn firewall_rebuild_dhcp(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::RebuildDhcpRequest = parse(data)?;
        let provider = self
            .registry
            .network_providers()
            .into_iter()
            .next()
            .ok_or_else(|| api::ActionError::new(api::ErrorCode::Unsupported, "network"))?;
        respond_empty(provider.rebuild_dhcp(&request.network).await)
    }

    pub(crate) async fn firewall_bandwidth_usage(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: ProviderRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .network_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        let usage = provider
            .bandwidth_usage(&id)
            .await
            .map_err(|error| action_error(&error))?;
        ok(&api::BandwidthUsage {
            rx_bytes: usage.rx_bytes,
            tx_bytes: usage.tx_bytes,
        })
    }

    pub(crate) async fn firewall_apply_speed_caps(
        &self,
        data: Value,
    ) -> Result<api::ActionResponse, api::ActionError> {
        let request: api::ApplySpeedCapsRequest = parse(data)?;
        let id = ExternalId::new(&request.provider_id);
        let provider = self
            .registry
            .network_for_instance(&id)
            .await
            .map_err(|error| action_error(&error))?;
        respond_empty(
            provider
                .apply_speed_caps(&id, request.upload_kbps, request.download_kbps)
                .await,
        )
    }
}
