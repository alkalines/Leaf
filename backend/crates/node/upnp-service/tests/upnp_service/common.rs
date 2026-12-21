//! Shared fakes and builders for the `UPnP` service tests.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Mutex;

use agent_core::firewall::{
    DynamicMapping, DynamicMappingRequest, InstanceFirewallState, PrivateNetwork,
};
use agent_core::kind::InstanceKind;
use async_trait::async_trait;
use firewall_executor::ExecutorToken;
use leaf_kernel::error::DomainError;
use upnp_service::{MappingBackend, UpnpServiceConfig};

/// One call the responder made against its mapping backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendCall {
    FindInstance(Ipv4Addr),
    AddMapping {
        provider_id: String,
        request: DynamicMappingRequest,
    },
    RemoveMapping {
        provider_id: String,
        protocol: String,
        public_port: u16,
    },
}

/// A mapping backend that records calls and can fail on demand.
pub struct FakeBackend {
    calls: Mutex<Vec<BackendCall>>,
    instance: Mutex<Option<InstanceFirewallState>>,
    failure: Mutex<Option<String>>,
}

impl FakeBackend {
    #[must_use]
    pub fn new() -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            instance: Mutex::new(None),
            failure: Mutex::new(None),
        }
    }

    #[must_use]
    pub fn with_instance(instance: InstanceFirewallState) -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            instance: Mutex::new(Some(instance)),
            failure: Mutex::new(None),
        }
    }

    #[must_use]
    pub fn failing(reason: &str) -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            instance: Mutex::new(None),
            failure: Mutex::new(Some(reason.to_owned())),
        }
    }

    #[must_use]
    pub fn calls(&self) -> Vec<BackendCall> {
        self.calls.lock().expect("not poisoned").clone()
    }

    fn failure(&self) -> Option<DomainError> {
        self.failure
            .lock()
            .expect("not poisoned")
            .as_ref()
            .map(|reason| DomainError::unavailable(reason.clone()))
    }
}

impl Default for FakeBackend {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl MappingBackend for FakeBackend {
    async fn find_instance(
        &self,
        private_ip: Ipv4Addr,
    ) -> Result<Option<InstanceFirewallState>, DomainError> {
        self.calls
            .lock()
            .expect("not poisoned")
            .push(BackendCall::FindInstance(private_ip));
        if let Some(error) = self.failure() {
            return Err(error);
        }
        Ok(self.instance.lock().expect("not poisoned").clone())
    }

    async fn add_mapping(
        &self,
        provider_id: &str,
        request: &DynamicMappingRequest,
    ) -> Result<DynamicMapping, DomainError> {
        self.calls
            .lock()
            .expect("not poisoned")
            .push(BackendCall::AddMapping {
                provider_id: provider_id.to_owned(),
                request: request.clone(),
            });
        if let Some(error) = self.failure() {
            return Err(error);
        }
        Ok(DynamicMapping {
            protocol: request.protocol.clone(),
            public_port: request.public_port,
            private_port: request.private_port,
            description: request.description.clone(),
            expires_at_unix_ms: 1_700_000_000_000,
        })
    }

    async fn remove_mapping(
        &self,
        provider_id: &str,
        protocol: &str,
        public_port: u16,
    ) -> Result<(), DomainError> {
        self.calls
            .lock()
            .expect("not poisoned")
            .push(BackendCall::RemoveMapping {
                provider_id: provider_id.to_owned(),
                protocol: protocol.to_owned(),
                public_port,
            });
        if let Some(error) = self.failure() {
            return Err(error);
        }
        Ok(())
    }
}

/// A loopback-only config with ephemeral ports and a placeholder executor.
#[must_use]
pub fn loopback_config() -> UpnpServiceConfig {
    config_with(
        "127.0.0.1:0".parse().expect("ssdp address"),
        "127.0.0.1:0".parse().expect("http address"),
        PathBuf::from("/run/leaf/firewall.sock"),
        Vec::new(),
    )
}

/// A loopback config with the given binds, executor socket, and interfaces.
#[must_use]
pub fn config_with(
    ssdp_bind: SocketAddr,
    http_bind: SocketAddr,
    executor_socket: PathBuf,
    allowed_interfaces: Vec<Ipv4Addr>,
) -> UpnpServiceConfig {
    UpnpServiceConfig::new(
        ssdp_bind,
        http_bind,
        "127.0.0.1",
        120,
        executor_socket,
        ExecutorToken::new("node-local-secret"),
        allowed_interfaces,
    )
    .expect("test config is valid")
}

/// A sample dynamic mapping request.
#[must_use]
pub fn mapping_request() -> DynamicMappingRequest {
    DynamicMappingRequest {
        protocol: "tcp".to_owned(),
        public_port: 25565,
        private_port: 25565,
        ttl_seconds: 60,
        description: "minecraft".to_owned(),
    }
}

/// The firewall state of a VM instance that owns a host-side interface.
#[must_use]
pub fn instance_state() -> InstanceFirewallState {
    InstanceFirewallState {
        provider_id: "vm-1".to_owned(),
        kind: InstanceKind::Vm,
        public_ip: Some(Ipv4Addr::new(203, 0, 113, 10)),
        public_ipv6: None,
        public_ipv6_prefix: None,
        network: PrivateNetwork::for_instance(InstanceKind::Vm, "vm-1").expect("vm network"),
        enabled: true,
        rules: Vec::new(),
        mappings: Vec::new(),
    }
}
