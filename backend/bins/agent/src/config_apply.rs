//! Node configuration apply wiring: the subsystem appliers the agent
//! registers with the `node-config` apply engine.

use agent_grpc::NodeConfigApply;
use async_trait::async_trait;
use firewall_executor::{ExecutorClient, ExecutorToken, FirewallDesiredState};
use node_config::{
    ApplyEngine, ConfigHandle, DataRoot, DataRootProbe, DesiredConfig, FilesystemDataRootProbe,
    NodeConfigStore, Subsystem, SubsystemApplier, SubsystemAppliers, SubsystemFailure,
};
use std::path::PathBuf;
use std::sync::Arc;

/// Environment variable naming the firewall executor Unix socket.
const FIREWALL_SOCKET_ENV: &str = "LEAF_FIREWALL_SOCKET";

/// Build the apply engine with the appliers this node can serve.
///
/// Data roots are created and probed locally. Firewall changes go through the
/// firewall executor when its socket and token are configured and fail closed
/// otherwise. Pools, network, and features are honest no-ops when the desired
/// document leaves them unchanged and fail with a structured reason when a
/// change is requested without the corresponding executor wiring.
#[must_use]
pub fn config_engine(
    store: Arc<NodeConfigStore>,
    handle: ConfigHandle,
) -> Arc<dyn NodeConfigApply> {
    let appliers = SubsystemAppliers::new()
        .with(Subsystem::DataRoots, Arc::new(DataRootsApplier::new()))
        .with(Subsystem::Pools, Arc::new(UnwiredSubsystemApplier::pools()))
        .with(
            Subsystem::Network,
            Arc::new(UnwiredSubsystemApplier::network()),
        )
        .with(
            Subsystem::Firewall,
            Arc::new(FirewallConfigApplier::from_env()),
        )
        .with(
            Subsystem::Features,
            Arc::new(UnwiredSubsystemApplier::features()),
        );
    Arc::new(ApplyEngine::new(store, appliers).with_config_handle(handle))
}

/// Creates and probes the configured data root directories.
struct DataRootsApplier {
    probe: Arc<dyn DataRootProbe>,
}

impl DataRootsApplier {
    fn new() -> Self {
        Self {
            probe: Arc::new(FilesystemDataRootProbe::new()),
        }
    }

    fn ensure_roots(&self, desired: &DesiredConfig) -> Result<(), SubsystemFailure> {
        for root in desired.data_roots() {
            self.ensure_root(root)?;
        }
        Ok(())
    }

    fn ensure_root(&self, root: &DataRoot) -> Result<(), SubsystemFailure> {
        std::fs::create_dir_all(root.path()).map_err(|error| {
            SubsystemFailure::new(format!(
                "data root `{}` at {}: {error}",
                root.name(),
                root.path().display()
            ))
        })?;
        let health = self.probe.probe(root);
        if health.available() {
            return Ok(());
        }
        Err(SubsystemFailure::new(format!(
            "data root `{}` at {}: {}",
            root.name(),
            root.path().display(),
            health.reason().unwrap_or("unavailable")
        )))
    }
}

#[async_trait]
impl SubsystemApplier for DataRootsApplier {
    async fn apply(
        &self,
        desired: &DesiredConfig,
        _previous: Option<&DesiredConfig>,
    ) -> Result<(), SubsystemFailure> {
        self.ensure_roots(desired)
    }

    async fn rollback(&self, previous: Option<&DesiredConfig>) -> Result<(), SubsystemFailure> {
        match previous {
            Some(previous) => self.ensure_roots(previous),
            None => Ok(()),
        }
    }
}

/// Applies firewall settings through the firewall executor's Unix socket.
struct FirewallConfigApplier {
    executor: Option<FirewallExecutorEndpoint>,
}

struct FirewallExecutorEndpoint {
    socket: PathBuf,
    token: Arc<ExecutorToken>,
}

impl FirewallConfigApplier {
    fn from_env() -> Self {
        let socket = std::env::var(FIREWALL_SOCKET_ENV)
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        let executor = socket.and_then(|socket| {
            match std::env::var(firewall_executor::TOKEN_ENV) {
                Ok(token) if !token.is_empty() => Some(FirewallExecutorEndpoint {
                    socket: PathBuf::from(socket),
                    token: Arc::new(ExecutorToken::new(token)),
                }),
                _ => {
                    tracing::warn!(
                        socket = %socket,
                        "firewall executor socket is set but its token is missing; firewall changes will be refused"
                    );
                    None
                }
            }
        });
        Self { executor }
    }

    fn changed(desired: &DesiredConfig, previous: Option<&DesiredConfig>) -> bool {
        match previous {
            Some(previous) => previous.firewall() != desired.firewall(),
            None => desired.firewall().enabled(),
        }
    }

    async fn apply_firewall(&self, desired: &DesiredConfig) -> Result<(), SubsystemFailure> {
        let Some(endpoint) = &self.executor else {
            return Err(SubsystemFailure::new(
                "the firewall executor is not configured on this node",
            ));
        };
        let state = FirewallDesiredState {
            uplink: desired.firewall().uplink().to_owned(),
            instances: Vec::new(),
        };
        let mut client = ExecutorClient::connect(&endpoint.socket, Arc::clone(&endpoint.token))
            .await
            .map_err(|error| {
                SubsystemFailure::new(format!(
                    "firewall executor at {}: {error}",
                    endpoint.socket.display()
                ))
            })?;
        client
            .apply_desired(state)
            .await
            .map(|_| ())
            .map_err(|error| {
                SubsystemFailure::new(format!(
                    "firewall executor at {}: {error}",
                    endpoint.socket.display()
                ))
            })
    }
}

#[async_trait]
impl SubsystemApplier for FirewallConfigApplier {
    async fn apply(
        &self,
        desired: &DesiredConfig,
        previous: Option<&DesiredConfig>,
    ) -> Result<(), SubsystemFailure> {
        if !Self::changed(desired, previous) {
            return Ok(());
        }
        self.apply_firewall(desired).await
    }

    async fn rollback(&self, previous: Option<&DesiredConfig>) -> Result<(), SubsystemFailure> {
        match previous {
            Some(previous) => self.apply_firewall(previous).await,
            None => Ok(()),
        }
    }
}

/// Refuses changes to a subsystem this node has no executor for.
struct UnwiredSubsystemApplier {
    subsystem: &'static str,
    changed: fn(&DesiredConfig, Option<&DesiredConfig>) -> bool,
}

impl UnwiredSubsystemApplier {
    fn pools() -> Self {
        Self {
            subsystem: "pools",
            changed: pools_changed,
        }
    }

    fn network() -> Self {
        Self {
            subsystem: "network",
            changed: networks_changed,
        }
    }

    fn features() -> Self {
        Self {
            subsystem: "features",
            changed: features_changed,
        }
    }
}

fn pools_changed(desired: &DesiredConfig, previous: Option<&DesiredConfig>) -> bool {
    previous.map_or(!desired.pools().is_empty(), |previous| {
        previous.pools() != desired.pools()
    })
}

fn networks_changed(desired: &DesiredConfig, previous: Option<&DesiredConfig>) -> bool {
    previous.map_or(!desired.networks().is_empty(), |previous| {
        previous.networks() != desired.networks()
    })
}

fn features_changed(desired: &DesiredConfig, previous: Option<&DesiredConfig>) -> bool {
    match previous {
        Some(previous) => previous.features() != desired.features(),
        None => {
            desired.features().upnp().enabled() || desired.features().upnp().max_ttl_seconds() > 0
        }
    }
}

#[async_trait]
impl SubsystemApplier for UnwiredSubsystemApplier {
    async fn apply(
        &self,
        desired: &DesiredConfig,
        previous: Option<&DesiredConfig>,
    ) -> Result<(), SubsystemFailure> {
        if (self.changed)(desired, previous) {
            return Err(SubsystemFailure::new(format!(
                "{} changes are not supported on this node: no executor is wired",
                self.subsystem
            )));
        }
        Ok(())
    }

    async fn rollback(&self, _previous: Option<&DesiredConfig>) -> Result<(), SubsystemFailure> {
        Ok(())
    }
}
