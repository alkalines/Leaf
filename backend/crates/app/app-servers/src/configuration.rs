//! Server configuration assembly: the provider-facing document sent to a node.

use std::collections::BTreeMap;
use std::sync::Arc;

use app_mounts::MountService;
use domain_access::ServerPermission;
use domain_eggs::{
    ConfigFile, ConfigReplacement, Egg, EggRepository, EggVariable, EggVariableRepository,
    EnvironmentFeatureRule, FeatureRegistry, LogConfiguration, ServerFeatureInput,
    StartupDetection,
};
use domain_extensions::ExtensionPointRegistry;
use domain_mounts::{AppliedMount, MountTarget};
use domain_nodes::gateway::{
    InstanceAllocation, InstanceConfiguration, InstanceMount, NodeGateway,
};
use domain_servers::{Allocation, Server, ServerRepository};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::ServerId;
use serde::Serialize;

use crate::placeholders::{primary_allocation, resolve_placeholders};
use crate::service::{Actor, ServerService};

/// The provider-facing configuration document for one server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ServerConfiguration {
    /// Environment variables, including the panel's `SERVER_*` values.
    pub environment: BTreeMap<String, String>,
    /// The startup command with placeholders resolved.
    pub startup: String,
    /// The selected Docker image.
    pub image: String,
    /// The allocations bound to the server.
    pub allocations: Vec<ConfigurationAllocation>,
    /// The mounts that apply to the server.
    pub mounts: Vec<AppliedMount>,
    /// The egg's process configuration.
    pub process_configuration: ProcessConfiguration,
}

/// The provider extras sent with a server's creation and configuration
/// updates, so a node can restore the game server record from either path.
pub(crate) fn instance_extras(
    server: &Server,
    configuration: Option<&ServerConfiguration>,
    egg: Option<&Egg>,
) -> BTreeMap<String, String> {
    let mut extras = BTreeMap::new();
    extras.insert("name".to_owned(), server.name().to_owned());
    // The node places a game server's data directory and Wings' server record
    // under the panel's server id, so the create names it before the provider
    // returns an id of its own.
    extras.insert("uuid".to_owned(), server.id().to_string());
    if server.skip_install_scripts() {
        extras.insert("skip_install_scripts".to_owned(), "true".to_owned());
    }
    if let Some(install) = egg.and_then(Egg::install_script) {
        extras.insert("install_image".to_owned(), install.container.clone());
        extras.insert("install_entrypoint".to_owned(), install.entrypoint.clone());
        let mut script = install.script.clone();
        if egg.is_some_and(|egg| {
            egg.features()
                .iter()
                .any(|feature| feature == domain_eggs::FEATURE_EULA)
        }) {
            // Minecraft reads the EULA from eula.txt, not the environment: an
            // egg declaring the `eula` feature accepts it on the server's behalf
            // so the first start does not exit immediately.
            script
                .push_str("\nmkdir -p /mnt/server\nprintf 'eula=true\\n' > /mnt/server/eula.txt\n");
        }
        extras.insert("install_script".to_owned(), script);
    }
    if let Some(configuration) = configuration {
        extras.insert("invocation".to_owned(), configuration.startup.clone());
        if let Ok(environment) = serde_json::to_string(&configuration.environment) {
            extras.insert("environment".to_owned(), environment);
        }
        if let Ok(process) = serde_json::to_string(&configuration.process_configuration) {
            extras.insert("process_configuration".to_owned(), process);
        }
        if let Some(primary) = configuration
            .allocations
            .iter()
            .find(|allocation| allocation.primary)
            .or_else(|| configuration.allocations.first())
        {
            extras.insert("ip".to_owned(), primary.ip.clone());
            extras.insert("port".to_owned(), primary.port.to_string());
        }
    }

    extras
}

/// One allocation as the provider-facing configuration carries it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConfigurationAllocation {
    /// The allocation id.
    pub id: String,
    /// The bound IP address.
    pub ip: String,
    /// The bound port.
    pub port: u16,
    /// Whether this is the server's primary allocation.
    pub primary: bool,
}

/// The process configuration sent to the node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProcessConfiguration {
    /// Startup detection lines and ANSI handling.
    pub startup: ProcessStartup,
    /// The stop command or kill signal.
    pub stop: StopConfiguration,
    /// The resolved configuration files.
    pub configs: Vec<ResolvedConfigFile>,
    /// Where the server writes its logs.
    pub log_configuration: LogConfiguration,
}

/// Startup detection as the node reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProcessStartup {
    /// Lines that mark the server as started.
    pub done: Vec<String>,
    /// Interactive prompts, which the panel does not declare.
    pub user_interaction: Vec<String>,
    /// Whether ANSI escape sequences are stripped before matching.
    pub strip_ansi: bool,
}

/// Whether stopping the server sends a console command or a kill signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StopKind {
    /// Send a console command.
    Command,
    /// Send a kill signal.
    Signal,
}

/// The stop configuration sent to the node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StopConfiguration {
    /// Command or signal.
    #[serde(rename = "type")]
    pub kind: StopKind,
    /// The command text or signal name.
    pub value: String,
}

/// One configuration file as the node reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedConfigFile {
    /// The file path relative to the server directory.
    pub file: String,
    /// The parser that reads the file.
    pub parser: String,
    /// The replacements to apply.
    pub replace: Vec<ResolvedReplacement>,
    /// Whether the node creates the file when missing.
    pub create_file: bool,
}

/// One replacement as the node reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedReplacement {
    /// The key to find.
    #[serde(rename = "match")]
    pub match_key: String,
    /// The current file value that triggers the replacement, when conditional.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub if_value: Option<String>,
    /// The replacement text with placeholders resolved.
    pub replace_with: String,
}

/// Assembles and pushes a server's provider-facing configuration.
///
/// The worker holds one so provisioning can push the configuration before the
/// node runs the egg install script; `ConfigurationService` wraps it with the
/// actor-facing checks.
pub struct ServerConfigurator {
    servers: Arc<dyn ServerRepository>,
    eggs: Arc<dyn EggRepository>,
    variables: Arc<dyn EggVariableRepository>,
    mounts: Arc<MountService>,
    features: FeatureRegistry,
    gateway: Arc<dyn NodeGateway>,
}

impl ServerConfigurator {
    /// Build the configurator over its ports.
    #[must_use]
    pub fn new(
        servers: Arc<dyn ServerRepository>,
        eggs: Arc<dyn EggRepository>,
        variables: Arc<dyn EggVariableRepository>,
        mounts: Arc<MountService>,
        gateway: Arc<dyn NodeGateway>,
    ) -> Self {
        Self {
            servers,
            eggs,
            variables,
            mounts,
            features: FeatureRegistry::with_builtins(),
            gateway,
        }
    }

    /// Register the egg feature rules contributed by enabled extensions.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when an extension rule collides with a
    /// built-in or another extension rule, and [`DomainError::Validation`] when
    /// a rule declares an invalid environment variable.
    pub fn with_extension_points(
        mut self,
        registry: &ExtensionPointRegistry,
    ) -> Result<Self, DomainError> {
        for feature in registry.egg_features() {
            let rule = EnvironmentFeatureRule::new(feature.name, feature.environment)?;
            self.features.register(Arc::new(rule))?;
        }
        Ok(self)
    }

    /// The egg a server runs, when it has one.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the server references a missing
    /// egg, and propagates storage failures.
    pub async fn egg_for(&self, server: &Server) -> Result<Option<Egg>, DomainError> {
        match server.egg_id() {
            Some(id) => self
                .eggs
                .find_by_id(id)
                .await?
                .map(Some)
                .ok_or_else(|| DomainError::not_found("egg")),
            None => Ok(None),
        }
    }

    /// Assemble the configuration document for one server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the server references a missing
    /// egg and propagates storage failures.
    pub async fn server_configuration(
        &self,
        server: &Server,
    ) -> Result<ServerConfiguration, DomainError> {
        let egg = self.egg_for(server).await?;
        let mut variables = match server.egg_id() {
            Some(id) => self.variables.list_by_egg(id).await?,
            None => Vec::new(),
        };
        variables.sort_by(|left, right| {
            left.sort_order()
                .cmp(&right.sort_order())
                .then_with(|| left.env_variable().cmp(right.env_variable()))
        });

        let mut allocations: Vec<Allocation> = self
            .servers
            .list_allocations(server.node_id())
            .await?
            .into_iter()
            .filter(|allocation| allocation.server_id() == Some(server.id()))
            .collect();
        let primary = primary_allocation(server, &allocations);

        let mut environment = BTreeMap::new();
        environment.insert(
            "SERVER_MEMORY".to_owned(),
            server.spec().memory_mb().to_string(),
        );
        environment.insert(
            "SERVER_PORT".to_owned(),
            primary.map_or_else(String::new, |allocation| allocation.port().to_string()),
        );
        environment.insert(
            "SERVER_IP".to_owned(),
            primary.map_or_else(String::new, |allocation| allocation.ip().to_string()),
        );
        environment.insert("SERVER_UUID".to_owned(), server.id().to_string());
        for variable in &variables {
            let value = server
                .variable_value(variable.env_variable())
                .unwrap_or_else(|| variable.default_value());
            environment.insert(variable.env_variable().to_owned(), value.to_owned());
        }

        if let Some(egg) = egg.as_ref() {
            let input = ServerFeatureInput {
                image: server.spec().image().to_owned(),
                variables: environment.clone(),
                disk_limit_mb: Some(server.spec().disk_gb().saturating_mul(1024)),
            };
            let effects = self.features.apply(egg, &input)?;
            environment.extend(effects.environment);
        }

        let startup_template = server
            .startup()
            .or_else(|| {
                egg.as_ref()
                    .and_then(|egg| egg.startup_commands().first().map(String::as_str))
            })
            .unwrap_or_default();
        let startup =
            resolve_placeholders(startup_template, server, &allocations, &variables, false);

        let mounts = self
            .mounts
            .applicable_mounts(&MountTarget {
                server: server.id(),
                node: server.node_id(),
                egg: server.egg_id(),
            })
            .await?;

        let process_configuration =
            process_configuration(egg.as_ref(), server, &allocations, &variables);

        allocations
            .sort_by_key(|allocation| (u8::from(!allocation.is_primary()), allocation.port()));
        let allocations = allocations
            .iter()
            .map(|allocation| ConfigurationAllocation {
                id: allocation.id().to_string(),
                ip: allocation.ip().to_string(),
                port: allocation.port(),
                primary: allocation.is_primary(),
            })
            .collect();

        Ok(ServerConfiguration {
            environment,
            startup,
            image: server.spec().image().to_owned(),
            allocations,
            mounts,
            process_configuration,
        })
    }

    /// Assemble a server's configuration and send it to its node.
    ///
    /// A server with no instance on its node is assembled but not sent.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the server references a missing
    /// egg, and propagates storage or node failures.
    pub async fn apply_configuration(
        &self,
        server: &Server,
    ) -> Result<ServerConfiguration, DomainError> {
        let configuration = self.server_configuration(server).await?;
        let Some(provider_id) = server.provider_id() else {
            return Ok(configuration);
        };
        let egg = self.egg_for(server).await?;
        let instance = InstanceConfiguration {
            cores: server.spec().cores(),
            memory_mb: server.spec().memory_mb(),
            disk_gb: server.spec().disk_gb(),
            image: configuration.image.clone(),
            environment: configuration.environment.clone(),
            startup: configuration.startup.clone(),
            allocations: configuration
                .allocations
                .iter()
                .map(|allocation| InstanceAllocation {
                    id: allocation.id.clone(),
                    ip: allocation.ip.clone(),
                    port: allocation.port,
                    primary: allocation.primary,
                })
                .collect(),
            mounts: configuration
                .mounts
                .iter()
                .map(|mount| InstanceMount {
                    source: mount.source.clone(),
                    target: mount.target.clone(),
                    read_only: mount.read_only,
                })
                .collect(),
            process_configuration: serde_json::to_string(&configuration.process_configuration)
                .unwrap_or_else(|_| "{}".to_owned()),
            extras: instance_extras(server, Some(&configuration), egg.as_ref()),
        };
        let parity: &dyn domain_nodes::NodeGatewayParity = self.gateway.as_ref();
        parity
            .update_instance_config(server.node_id(), provider_id, &instance)
            .await?;
        Ok(configuration)
    }
}

/// Server configuration use cases.
pub struct ConfigurationService {
    servers: Arc<ServerService>,
    configurator: ServerConfigurator,
}

impl ConfigurationService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        servers: Arc<ServerService>,
        eggs: Arc<dyn EggRepository>,
        variables: Arc<dyn EggVariableRepository>,
        mounts: Arc<MountService>,
    ) -> Self {
        let gateway = servers.gateway();
        Self {
            configurator: ServerConfigurator::new(
                servers.servers_arc(),
                eggs,
                variables,
                mounts,
                gateway,
            ),
            servers,
        }
    }

    /// Register the egg feature rules contributed by enabled extensions.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when an extension rule collides with a
    /// built-in or another extension rule, and [`DomainError::Validation`] when
    /// a rule declares an invalid environment variable.
    pub fn with_extension_points(
        mut self,
        registry: &ExtensionPointRegistry,
    ) -> Result<Self, DomainError> {
        self.configurator = self.configurator.with_extension_points(registry)?;
        Ok(self)
    }
    /// Read a visible server's provider-facing configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server or a missing
    /// egg and [`DomainError::Forbidden`] without startup read access.
    pub async fn configuration(
        &self,
        actor: Actor,
        id: ServerId,
    ) -> Result<ServerConfiguration, DomainError> {
        let server = self.servers.get(actor.clone(), id).await?;
        actor.require_server_permission(ServerPermission::StartupRead)?;
        self.configurator.server_configuration(&server).await
    }

    /// Assemble the configuration document for one server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the server references a missing
    /// egg and propagates storage failures.
    pub async fn server_configuration(
        &self,
        server: &Server,
    ) -> Result<ServerConfiguration, DomainError> {
        self.configurator.server_configuration(server).await
    }

    /// Assemble a server's configuration and send it to its node.
    ///
    /// A server with no instance on its node is assembled but not sent.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when the server references a missing
    /// egg, and propagates storage or node failures.
    pub async fn apply_configuration(
        &self,
        server: &Server,
    ) -> Result<ServerConfiguration, DomainError> {
        self.configurator.apply_configuration(server).await
    }

    /// Push a visible server's provider-facing configuration to its node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server or a missing
    /// egg, [`DomainError::Forbidden`] without startup read access, and
    /// propagates node failures.
    pub async fn apply(
        &self,
        actor: Actor,
        id: ServerId,
    ) -> Result<ServerConfiguration, DomainError> {
        let server = self.servers.get(actor.clone(), id).await?;
        actor.require_server_permission(ServerPermission::StartupRead)?;
        self.configurator.apply_configuration(&server).await
    }
}

/// Build the process configuration for an egg, defaulting when the server has
/// no egg.
fn process_configuration(
    egg: Option<&Egg>,
    server: &Server,
    allocations: &[Allocation],
    variables: &[EggVariable],
) -> ProcessConfiguration {
    let Some(egg) = egg else {
        return ProcessConfiguration {
            startup: ProcessStartup {
                done: Vec::new(),
                user_interaction: Vec::new(),
                strip_ansi: false,
            },
            stop: stop_configuration(None),
            configs: Vec::new(),
            log_configuration: LogConfiguration::default(),
        };
    };
    let detection = egg
        .startup_detection()
        .cloned()
        .unwrap_or_else(|| StartupDetection {
            done: Vec::new(),
            strip_ansi: false,
        });
    let configs = egg.config_files().map_or_else(Vec::new, |files| {
        resolve_config_files(files, server, allocations, variables)
    });
    ProcessConfiguration {
        startup: ProcessStartup {
            done: detection.done,
            user_interaction: Vec::new(),
            strip_ansi: detection.strip_ansi,
        },
        stop: stop_configuration(egg.stop_command()),
        configs,
        log_configuration: egg.log_configuration().cloned().unwrap_or_default(),
    }
}

/// Turn a stop command into a console command or, prefixed with `^`, a kill
/// signal.
fn stop_configuration(command: Option<&str>) -> StopConfiguration {
    match command {
        Some(value) if value.starts_with('^') => StopConfiguration {
            kind: StopKind::Signal,
            value: value[1..].to_ascii_uppercase(),
        },
        Some(value) => StopConfiguration {
            kind: StopKind::Command,
            value: value.to_owned(),
        },
        None => StopConfiguration {
            kind: StopKind::Command,
            value: "stop".to_owned(),
        },
    }
}

/// Resolve each configuration file, skipping malformed entries with no find
/// keys or no usable replacements.
fn resolve_config_files(
    files: &[ConfigFile],
    server: &Server,
    allocations: &[Allocation],
    variables: &[EggVariable],
) -> Vec<ResolvedConfigFile> {
    let mut resolved = Vec::new();
    for file in files {
        if file.path.trim().is_empty() || file.parser.trim().is_empty() || file.find.is_empty() {
            continue;
        }
        let mut replace = Vec::new();
        for (match_key, replacement) in &file.find {
            match replacement {
                ConfigReplacement::Value(template) => {
                    replace.push(ResolvedReplacement {
                        match_key: match_key.clone(),
                        if_value: None,
                        replace_with: resolve_placeholders(
                            template,
                            server,
                            allocations,
                            variables,
                            false,
                        ),
                    });
                }
                ConfigReplacement::Conditional(map) => {
                    if map.is_empty() {
                        continue;
                    }
                    if let Some(template) = matching_conditional(map, server, variables) {
                        replace.push(ResolvedReplacement {
                            match_key: match_key.clone(),
                            if_value: None,
                            replace_with: resolve_placeholders(
                                template,
                                server,
                                allocations,
                                variables,
                                false,
                            ),
                        });
                    } else {
                        for (if_value, template) in map {
                            replace.push(ResolvedReplacement {
                                match_key: match_key.clone(),
                                if_value: Some(if_value.clone()),
                                replace_with: resolve_placeholders(
                                    template,
                                    server,
                                    allocations,
                                    variables,
                                    false,
                                ),
                            });
                        }
                    }
                }
            }
        }
        if replace.is_empty() {
            continue;
        }
        resolved.push(ResolvedConfigFile {
            file: file.path.clone(),
            parser: file.parser.clone(),
            replace,
            create_file: true,
        });
    }
    resolved
}

/// Select the replacement whose key matches a server variable's value.
///
/// When no variable matches, the caller sends every conditional entry with its
/// `if_value` so the node can match the file's current value.
fn matching_conditional<'a>(
    map: &'a BTreeMap<String, String>,
    server: &Server,
    variables: &[EggVariable],
) -> Option<&'a String> {
    for variable in variables {
        let value = server
            .variable_value(variable.env_variable())
            .unwrap_or_else(|| variable.default_value());
        if let Some((_, replacement)) = map.get_key_value(value) {
            return Some(replacement);
        }
    }
    None
}
