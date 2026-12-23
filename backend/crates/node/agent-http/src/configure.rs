//! Desired node configuration: data roots, storage locations, Incus
//! reconciliation, and the rendered Wings configuration.

use std::path::Path;

use agent_api as api;
use agent_core::location::{
    LocationKind as CoreLocationKind, LocationPurpose as CoreLocationPurpose,
    StorageLocation as CoreStorageLocation, ensure_parent_symlink, prepare_location,
};
use agent_core::reconcile::{
    DesiredIncusConfig, NetworkDefinition, PoolDefinition, ProfileDefinition, ReconcileReport,
};
use leaf_kernel::error::DomainError;
use serde_json::json;
use serde_yaml::{Mapping, Value};

use crate::error::action_error;
use crate::server::ActionServer;

impl ActionServer {
    /// Apply a desired node configuration fetched from the panel.
    ///
    /// # Errors
    ///
    /// Returns the refusal with its reason when a root, location, or Incus
    /// resource cannot be applied.
    pub async fn apply_node_config(
        &self,
        config: api::NodeConfig,
    ) -> Result<api::ActionResponse, api::ActionError> {
        self.configure_node(config).await
    }

    /// Apply the desired node configuration document.
    ///
    /// # Errors
    ///
    /// Returns the refusal with its reason when a root, location, or Incus
    /// resource cannot be applied.
    pub(crate) async fn configure_node(
        &self,
        config: api::NodeConfig,
    ) -> Result<api::ActionResponse, api::ActionError> {
        validate_paths(&config).map_err(|error| action_error(&error))?;

        for parent in &config.allowed_storage_parents {
            if parent == "/" {
                continue;
            }
            ensure_parent_symlink(parent, &self.container_root)
                .map_err(|error| action_error(&error))?;
        }

        for location in &config.storage_locations {
            let location = core_location(location);
            prepare_location(&location, &config.allowed_storage_parents)
                .map_err(|error| action_error(&error))?;
        }

        let desired = desired_incus(&config.incus);
        let reconciled = if desired_is_empty(&desired) {
            ReconcileReport::default()
        } else {
            let reconciler = self
                .reconciler
                .as_ref()
                .ok_or_else(|| action_error(&DomainError::unsupported("incus configuration")))?;
            reconciler
                .reconcile(&desired)
                .await
                .map_err(|error| action_error(&error))?
        };

        create_data_roots(&config).map_err(|error| action_error(&error))?;

        let rendered = render_wings_config(&config, &self.wings_credentials)
            .map_err(|error| action_error(&error))?;
        let changed = write_if_changed(&self.wings_config_path, &rendered)
            .map_err(|error| action_error(&error))?;

        {
            let mut stored = self
                .node_config
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *stored = Some(config.clone());
        }
        if changed && let Some(updates) = &self.wings_updates {
            let _ = updates.send(rendered);
        }
        if let Some(updates) = &self.data_endpoint_watch {
            let _ = updates.send(Some(config.data_endpoint.clone()));
        }

        Ok(api::ActionResponse::success(json!({
            "wings_config_path": self.wings_config_path.to_string_lossy(),
            "wings_config_changed": changed,
            "reconciled": {
                "created": reconciled.created,
                "updated": reconciled.updated,
                "unchanged": reconciled.unchanged,
            },
        })))
    }
}

fn validate_paths(config: &api::NodeConfig) -> Result<(), DomainError> {
    if !Path::new(&config.base_directory).is_absolute() {
        return Err(DomainError::validation(
            "base_directory",
            "must be an absolute path",
        ));
    }
    for (field, path) in [
        ("data_roots.volumes", &config.data_roots.volumes),
        ("data_roots.backups", &config.data_roots.backups),
        ("data_roots.archives", &config.data_roots.archives),
        ("data_roots.temp", &config.data_roots.temp),
        ("data_roots.media", &config.data_roots.media),
    ] {
        if !Path::new(path).is_absolute() {
            return Err(DomainError::validation(field, "must be an absolute path"));
        }
    }
    Ok(())
}

fn core_location(location: &api::StorageLocation) -> CoreStorageLocation {
    CoreStorageLocation {
        name: location.name.clone(),
        kind: match location.kind {
            api::LocationKind::Directory => CoreLocationKind::Directory,
            api::LocationKind::Block => CoreLocationKind::Block,
        },
        path: location.path.clone(),
        source: location.source.clone(),
        purpose: match location.purpose {
            api::LocationPurpose::InstanceDisks => CoreLocationPurpose::InstanceDisks,
            api::LocationPurpose::GameData => CoreLocationPurpose::GameData,
            api::LocationPurpose::Backups => CoreLocationPurpose::Backups,
            api::LocationPurpose::Archives => CoreLocationPurpose::Archives,
        },
        pool_driver: location.pool_driver.clone(),
    }
}

fn desired_incus(config: &api::IncusConfig) -> DesiredIncusConfig {
    DesiredIncusConfig {
        pools: config
            .pools
            .iter()
            .map(|pool| PoolDefinition {
                name: pool.name.clone(),
                driver: pool.driver.clone(),
                source: pool.source.clone(),
                configuration: pool.configuration.clone(),
            })
            .collect(),
        networks: config
            .networks
            .iter()
            .map(|network| NetworkDefinition {
                name: network.name.clone(),
                configuration: network.configuration.clone(),
            })
            .collect(),
        profiles: config
            .profiles
            .iter()
            .map(|profile| ProfileDefinition {
                name: profile.name.clone(),
                config: profile.config.clone(),
                devices: profile.devices.clone(),
            })
            .collect(),
    }
}

fn desired_is_empty(desired: &DesiredIncusConfig) -> bool {
    desired.pools.is_empty() && desired.networks.is_empty() && desired.profiles.is_empty()
}

fn create_data_roots(config: &api::NodeConfig) -> Result<(), DomainError> {
    for path in [
        &config.base_directory,
        &config.data_roots.volumes,
        &config.data_roots.backups,
        &config.data_roots.archives,
        &config.data_roots.temp,
        &config.data_roots.media,
    ] {
        std::fs::create_dir_all(path).map_err(|error| {
            DomainError::unavailable(format!("cannot create data root `{path}`: {error}"))
        })?;
    }
    Ok(())
}

/// Render the Wings configuration YAML from the node configuration.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the Wings API address is malformed,
/// and [`DomainError::Unavailable`] when the document cannot be serialized.
#[expect(
    clippy::too_many_lines,
    reason = "the Wings configuration document is rendered as one complete mapping"
)]
pub(crate) fn render_wings_config(
    config: &api::NodeConfig,
    credentials: &crate::wings::WingsCredentials,
) -> Result<String, DomainError> {
    let (host, port) = parse_api_address(&config.wings.api_address)?;
    let mut root = Mapping::new();

    set_str(&mut root, "app_name", "leaf");
    set_str(&mut root, "uuid", &config.node_id);
    set_str(&mut root, "token_id", &credentials.token_id);
    set_str(&mut root, "token", &credentials.token);
    set_str(&mut root, "remote", &credentials.shim_url);
    set_value(
        &mut root,
        "remote_query",
        mapping(vec![
            ("timeout", Value::from(30)),
            ("boot_servers_per_page", Value::from(50)),
        ]),
    );
    set_value(
        &mut root,
        "api",
        mapping(vec![
            ("host", Value::String(host)),
            ("port", Value::from(port)),
            (
                "ssl",
                mapping(vec![
                    ("enabled", Value::Bool(false)),
                    ("cert", Value::String(String::new())),
                    ("key", Value::String(String::new())),
                ]),
            ),
        ]),
    );
    let log_directory = Path::new(&config.base_directory)
        .join("logs")
        .to_string_lossy()
        .into_owned();
    set_value(
        &mut root,
        "system",
        mapping(vec![
            (
                "root_directory",
                Value::String(config.base_directory.clone()),
            ),
            ("log_directory", Value::String(log_directory)),
            ("data", Value::String(config.data_roots.volumes.clone())),
            (
                "archive_directory",
                Value::String(config.data_roots.archives.clone()),
            ),
            (
                "backup_directory",
                Value::String(config.data_roots.backups.clone()),
            ),
            (
                "tmp_directory",
                Value::String(config.data_roots.temp.clone()),
            ),
            ("username", Value::String("root".to_owned())),
            ("timezone", Value::String("UTC".to_owned())),
            (
                "user",
                mapping(vec![("uid", Value::from(0)), ("gid", Value::from(0))]),
            ),
            ("disk_check_interval", Value::from(0)),
            ("check_permissions_on_boot", Value::Bool(false)),
            ("enable_log_rotate", Value::Bool(false)),
            (
                "crash_detection",
                mapping(vec![("enabled", Value::Bool(false))]),
            ),
            (
                "sftp",
                mapping(vec![
                    ("bind_address", Value::String("127.0.0.1".to_owned())),
                    ("bind_port", Value::from(config.daemon_sftp_port)),
                ]),
            ),
        ]),
    );
    set_value(
        &mut root,
        "docker",
        mapping(vec![
            (
                "network",
                mapping(vec![
                    ("name", Value::String("leaf-wings0".to_owned())),
                    ("network_mode", Value::String("leaf-wings0".to_owned())),
                    ("interface", Value::String("172.30.0.1".to_owned())),
                    ("ispn", Value::Bool(false)),
                    ("driver", Value::String("bridge".to_owned())),
                    (
                        "interfaces",
                        mapping(vec![
                            (
                                "v4",
                                mapping(vec![
                                    ("subnet", Value::String("172.30.0.0/16".to_owned())),
                                    ("gateway", Value::String("172.30.0.1".to_owned())),
                                ]),
                            ),
                            (
                                "v6",
                                mapping(vec![
                                    ("subnet", Value::String("fdba:17c8:6c94::/64".to_owned())),
                                    ("gateway", Value::String("fdba:17c8:6c94::1011".to_owned())),
                                ]),
                            ),
                        ]),
                    ),
                ]),
            ),
            ("registries", Value::Mapping(Mapping::new())),
            ("tmpfs_size", Value::from(100)),
        ]),
    );
    set_value(
        &mut root,
        "allowed_mounts",
        Value::Sequence(
            config
                .allowed_storage_parents
                .iter()
                .map(|parent| Value::String(parent.clone()))
                .collect(),
        ),
    );
    set_value(&mut root, "allowed_origins", Value::Sequence(Vec::new()));

    for (key, value) in &config.wings.settings {
        if key.trim().is_empty() {
            return Err(DomainError::validation("wings.settings", "blank key"));
        }
        let parsed =
            serde_yaml::from_str::<Value>(value).unwrap_or_else(|_| Value::String(value.clone()));
        set_dotted(&mut root, key, parsed)?;
    }

    serde_yaml::to_string(&Value::Mapping(root)).map_err(|error| {
        DomainError::unavailable(format!("rendering the Wings configuration: {error}"))
    })
}

fn parse_api_address(address: &str) -> Result<(String, u16), DomainError> {
    let (host, port) = address.rsplit_once(':').ok_or_else(|| {
        DomainError::validation("wings.api_address", "expected a host:port address")
    })?;
    let port = port.parse::<u16>().map_err(|_| {
        DomainError::validation("wings.api_address", format!("`{port}` is not a port"))
    })?;
    let host = if host.is_empty() { "127.0.0.1" } else { host };
    Ok((host.to_owned(), port))
}

fn mapping(entries: Vec<(&str, Value)>) -> Value {
    let mut map = Mapping::new();
    for (key, value) in entries {
        map.insert(Value::String(key.to_owned()), value);
    }
    Value::Mapping(map)
}

fn set_str(map: &mut Mapping, key: &str, value: &str) {
    map.insert(
        Value::String(key.to_owned()),
        Value::String(value.to_owned()),
    );
}

fn set_value(map: &mut Mapping, key: &str, value: Value) {
    map.insert(Value::String(key.to_owned()), value);
}

fn set_dotted(map: &mut Mapping, key: &str, value: Value) -> Result<(), DomainError> {
    let parts: Vec<&str> = key.split('.').collect();
    let Some((last, parents)) = parts.split_last() else {
        return Err(DomainError::validation("wings.settings", "blank key"));
    };
    let mut current = map;
    for part in parents {
        let entry = current
            .entry(Value::String((*part).to_owned()))
            .or_insert_with(|| Value::Mapping(Mapping::new()));
        if !entry.is_mapping() {
            *entry = Value::Mapping(Mapping::new());
        }
        current = entry
            .as_mapping_mut()
            .ok_or_else(|| DomainError::validation("wings.settings", "invalid key path"))?;
    }
    current.insert(Value::String((*last).to_owned()), value);
    Ok(())
}

fn write_if_changed(path: &Path, rendered: &str) -> Result<bool, DomainError> {
    if std::fs::read_to_string(path).ok().as_deref() == Some(rendered) {
        return Ok(false);
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|error| {
            DomainError::unavailable(format!(
                "cannot create the Wings configuration directory `{}`: {error}",
                parent.display()
            ))
        })?;
    }
    std::fs::write(path, rendered).map_err(|error| {
        DomainError::unavailable(format!(
            "cannot write the Wings configuration `{}`: {error}",
            path.display()
        ))
    })?;
    Ok(true)
}
