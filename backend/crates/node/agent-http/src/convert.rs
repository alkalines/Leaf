//! Explicit conversions between the action contract and the provider values.

use agent_api as api;
use agent_core as core;
use agent_core::firewall::Ipv6Prefix;
use leaf_kernel::error::DomainError;

pub(crate) fn kind_to_api(kind: core::InstanceKind) -> api::InstanceKind {
    match kind {
        core::InstanceKind::Vm => api::InstanceKind::Vm,
        core::InstanceKind::Container => api::InstanceKind::Container,
        core::InstanceKind::Game => api::InstanceKind::Game,
    }
}

pub(crate) fn kind_from_api(kind: api::InstanceKind) -> core::InstanceKind {
    match kind {
        api::InstanceKind::Vm => core::InstanceKind::Vm,
        api::InstanceKind::Container => core::InstanceKind::Container,
        api::InstanceKind::Game => core::InstanceKind::Game,
    }
}

pub(crate) fn state_to_api(state: core::InstanceState) -> api::InstanceState {
    match state {
        core::InstanceState::Provisioning => api::InstanceState::Provisioning,
        core::InstanceState::Starting => api::InstanceState::Starting,
        core::InstanceState::Running => api::InstanceState::Running,
        core::InstanceState::Stopping => api::InstanceState::Stopping,
        core::InstanceState::Stopped => api::InstanceState::Stopped,
        core::InstanceState::Error => api::InstanceState::Error,
        core::InstanceState::Deleting => api::InstanceState::Deleting,
    }
}

pub(crate) fn power_from_api(action: api::PowerAction) -> core::PowerAction {
    match action {
        api::PowerAction::Start => core::PowerAction::Start,
        api::PowerAction::Stop => core::PowerAction::Stop,
        api::PowerAction::Restart => core::PowerAction::Restart,
        api::PowerAction::ForceStop => core::PowerAction::ForceStop,
    }
}

pub(crate) fn spec_from_api(spec: &api::InstanceSpec) -> Result<core::InstanceSpec, DomainError> {
    let mut parsed = core::InstanceSpec::new(
        kind_from_api(spec.kind),
        spec.cores,
        spec.memory_mb,
        spec.disk_gb,
        spec.image.clone(),
        spec.extras.clone(),
    )?;
    if let Some(template_id) = &spec.template_id {
        parsed = parsed.with_template_id(template_id.clone());
    }
    if let Some(iso_id) = &spec.iso_id {
        parsed = parsed.with_iso_id(iso_id.clone());
    }
    if let Some(pool) = &spec.pool {
        parsed = parsed.with_pool(pool.clone());
    }
    Ok(parsed)
}

pub(crate) fn instance_config_from_api(
    config: &api::InstanceConfiguration,
) -> Result<core::lifecycle::InstanceConfiguration, DomainError> {
    if config.cores == 0 {
        return Err(DomainError::validation("cores", "must be positive"));
    }
    if config.memory_mb == 0 {
        return Err(DomainError::validation("memory_mb", "must be positive"));
    }
    if config.disk_gb == 0 {
        return Err(DomainError::validation("disk_gb", "must be positive"));
    }
    if config.image.trim().is_empty() {
        return Err(DomainError::validation("image", "blank"));
    }
    Ok(core::lifecycle::InstanceConfiguration {
        cores: config.cores,
        memory_mb: config.memory_mb,
        disk_gb: config.disk_gb,
        image: config.image.clone(),
        environment: config.environment.clone(),
        startup: config.startup.clone(),
        allocations: config
            .allocations
            .iter()
            .map(|allocation| core::lifecycle::InstanceAllocation {
                id: allocation.id.clone(),
                ip: allocation.ip.clone(),
                port: allocation.port,
                primary: allocation.primary,
            })
            .collect(),
        mounts: config
            .mounts
            .iter()
            .map(|mount| core::lifecycle::InstanceMount {
                source: mount.source.clone(),
                target: mount.target.clone(),
                read_only: mount.read_only,
            })
            .collect(),
        process_configuration: config.process_configuration.clone(),
        extras: config.extras.clone(),
    })
}

pub(crate) fn rules_from_api(rules: &[api::FirewallRuleSpec]) -> Vec<core::FirewallRuleSpec> {
    rules
        .iter()
        .map(|rule| core::FirewallRuleSpec {
            action: rule.action.clone(),
            protocol: rule.protocol.clone(),
            source: rule.source.clone(),
            destination: rule.destination.clone(),
            ports: rule.ports.clone(),
        })
        .collect()
}

pub(crate) fn rules_to_api(rules: &[core::FirewallRuleSpec]) -> Vec<api::FirewallRuleSpec> {
    rules
        .iter()
        .map(|rule| api::FirewallRuleSpec {
            action: rule.action.clone(),
            protocol: rule.protocol.clone(),
            source: rule.source.clone(),
            destination: rule.destination.clone(),
            ports: rule.ports.clone(),
        })
        .collect()
}

pub(crate) fn public_ports_from_api(ports: &[api::PublicPort]) -> Vec<core::PublicPort> {
    ports
        .iter()
        .map(|port| core::PublicPort {
            protocol: port.protocol.clone(),
            port: port.port,
        })
        .collect()
}

pub(crate) fn public_ports_to_api(ports: &[core::PublicPort]) -> Vec<api::PublicPort> {
    ports
        .iter()
        .map(|port| api::PublicPort {
            protocol: port.protocol.clone(),
            port: port.port,
        })
        .collect()
}

pub(crate) fn parse_ipv4(
    text: Option<&str>,
    field: &'static str,
) -> Result<Option<std::net::Ipv4Addr>, DomainError> {
    let Some(text) = text.map(str::trim).filter(|text| !text.is_empty()) else {
        return Ok(None);
    };
    text.parse::<std::net::Ipv4Addr>()
        .map(Some)
        .map_err(|_| DomainError::validation(field, format!("`{text}` is not an IPv4 address")))
}

pub(crate) fn parse_ipv6(
    text: Option<&str>,
    field: &'static str,
) -> Result<Option<std::net::Ipv6Addr>, DomainError> {
    let Some(text) = text.map(str::trim).filter(|text| !text.is_empty()) else {
        return Ok(None);
    };
    text.parse::<std::net::Ipv6Addr>()
        .map(Some)
        .map_err(|_| DomainError::validation(field, format!("`{text}` is not an IPv6 address")))
}

pub(crate) fn parse_ipv6_prefix(
    text: Option<&str>,
    field: &'static str,
) -> Result<Option<Ipv6Prefix>, DomainError> {
    let Some(text) = text.map(str::trim).filter(|text| !text.is_empty()) else {
        return Ok(None);
    };
    Ipv6Prefix::parse(text)
        .map(Some)
        .map_err(|_| DomainError::validation(field, format!("`{text}` is not an IPv6 prefix")))
}

pub(crate) fn firewall_target_from_api(
    request: &api::ApplyFirewallRequest,
) -> Result<core::InstanceFirewallTarget, DomainError> {
    if request.provider_id.trim().is_empty() {
        return Err(DomainError::validation("provider_id", "must not be blank"));
    }
    Ok(core::InstanceFirewallTarget {
        provider_id: request.provider_id.clone(),
        kind: kind_from_api(request.kind),
        public_ip: parse_ipv4(request.public_ip.as_deref(), "public_ip")?,
        public_ipv6: parse_ipv6(request.public_ipv6.as_deref(), "public_ipv6")?,
        public_ipv6_prefix: parse_ipv6_prefix(
            request.public_ipv6_prefix.as_deref(),
            "public_ipv6_prefix",
        )?,
        public_ports: public_ports_from_api(&request.public_ports),
    })
}

pub(crate) fn dynamic_mapping_to_api(mapping: &core::DynamicMapping) -> api::DynamicPortMapping {
    api::DynamicPortMapping {
        protocol: mapping.protocol.clone(),
        public_port: mapping.public_port,
        private_port: mapping.private_port,
        description: mapping.description.clone(),
        expires_at_unix_ms: mapping.expires_at_unix_ms,
    }
}

pub(crate) fn firewall_state_to_api(
    state: &core::firewall::InstanceFirewallState,
) -> api::InstanceFirewallState {
    api::InstanceFirewallState {
        provider_id: state.provider_id.clone(),
        kind: kind_to_api(state.kind),
        public_ip: state.public_ip.map(|address| address.to_string()),
        public_ipv6: state.public_ipv6.map(|address| address.to_string()),
        public_ipv6_prefix: state.public_ipv6_prefix.map(|prefix| prefix.cidr()),
        private_cidr: state.network.cidr(),
        private_ip: state.network.address().to_string(),
        private_cidr_v6: Some(state.network.v6_cidr()),
        private_ip_v6: Some(state.network.v6_address().to_string()),
        enabled: state.enabled,
        public_ports: public_ports_to_api(&state.public_ports),
        rules: rules_to_api(&state.rules),
        mappings: state.mappings.iter().map(dynamic_mapping_to_api).collect(),
    }
}

pub(crate) fn pool_source_from_api(source: &api::PoolSource) -> core::storage::PoolSource {
    match source {
        api::PoolSource::Directory { path } => {
            core::storage::PoolSource::Directory { path: path.clone() }
        }
        api::PoolSource::ZfsDataset { dataset } => core::storage::PoolSource::ZfsDataset {
            dataset: dataset.clone(),
        },
        api::PoolSource::LvmVolumeGroup { volume_group } => {
            core::storage::PoolSource::LvmVolumeGroup {
                volume_group: volume_group.clone(),
            }
        }
        api::PoolSource::CephPool { pool } => {
            core::storage::PoolSource::CephPool { pool: pool.clone() }
        }
    }
}

pub(crate) fn pool_source_to_api(source: &core::storage::PoolSource) -> api::PoolSource {
    match source {
        core::storage::PoolSource::Directory { path } => {
            api::PoolSource::Directory { path: path.clone() }
        }
        core::storage::PoolSource::ZfsDataset { dataset } => api::PoolSource::ZfsDataset {
            dataset: dataset.clone(),
        },
        core::storage::PoolSource::LvmVolumeGroup { volume_group } => {
            api::PoolSource::LvmVolumeGroup {
                volume_group: volume_group.clone(),
            }
        }
        core::storage::PoolSource::CephPool { pool } => {
            api::PoolSource::CephPool { pool: pool.clone() }
        }
    }
}

pub(crate) fn pool_config_to_api(pool: core::storage::PoolConfig) -> api::PoolConfig {
    let source = pool.source.as_ref().map_or_else(
        || api::PoolSource::Directory {
            path: String::new(),
        },
        pool_source_to_api,
    );
    api::PoolConfig {
        name: pool.name,
        driver: pool.driver,
        source,
        configuration: pool.configuration,
        total_bytes: pool.total_bytes,
        used_bytes: pool.used_bytes,
    }
}

pub(crate) fn pool_info_to_api(pool: core::storage::PoolInfo) -> api::PoolInfo {
    api::PoolInfo {
        name: pool.name,
        kind: pool.kind,
        total_bytes: pool.total_bytes,
        used_bytes: pool.used_bytes,
    }
}

pub(crate) fn volume_to_api(volume: core::storage::VolumeInfo) -> api::VolumeInfo {
    api::VolumeInfo {
        name: volume.name,
        pool: volume.pool,
        size_gb: volume.size_gb,
        attached_to: volume.attached_to.map(|id| id.as_str().to_owned()),
    }
}

pub(crate) fn media_kind_from_api(kind: api::MediaKind) -> core::MediaKind {
    match kind {
        api::MediaKind::Template => core::MediaKind::Template,
        api::MediaKind::Iso => core::MediaKind::Iso,
    }
}

pub(crate) fn media_kind_to_api(kind: core::MediaKind) -> api::MediaKind {
    match kind {
        core::MediaKind::Template => api::MediaKind::Template,
        core::MediaKind::Iso => api::MediaKind::Iso,
    }
}

pub(crate) fn backup_store_from_api(
    store: &api::BackupStore,
) -> Result<core::backups::BackupStore, DomainError> {
    core::backups::BackupStore::new(
        store.schema.clone(),
        store.configuration.clone(),
        store.location.clone(),
    )
}

pub(crate) fn file_kind_to_api(kind: core::files::FileKind) -> api::FileKind {
    match kind {
        core::files::FileKind::File => api::FileKind::File,
        core::files::FileKind::Directory => api::FileKind::Directory,
        core::files::FileKind::Symlink => api::FileKind::Symlink,
    }
}

pub(crate) fn file_entry_to_api(entry: core::files::FileEntry) -> api::FileEntry {
    api::FileEntry {
        path: entry.path,
        name: entry.name,
        kind: file_kind_to_api(entry.kind),
        size_bytes: entry.size_bytes,
        permissions: entry.permissions,
        modified_at_unix_ms: entry.modified_at_unix_ms,
        editable: entry.editable,
    }
}

pub(crate) fn stats_to_api(stats: core::InstanceStats) -> api::InstanceStats {
    api::InstanceStats {
        provider_id: stats.provider_id,
        cpu_percent: stats.cpu_percent,
        memory_used_mb: stats.memory_used_mb,
        memory_limit_mb: stats.memory_limit_mb,
        disk_used_bytes: stats.disk_used_bytes,
        rx_bytes: stats.rx_bytes,
        tx_bytes: stats.tx_bytes,
        guest_ip: stats.guest_ip,
    }
}

pub(crate) fn backup_archive_to_api(archive: core::backups::BackupArchive) -> api::BackupArchive {
    api::BackupArchive {
        backup_id: archive.backup_id,
        status: match archive.status {
            core::backups::BackupStatus::InProgress => api::BackupStatus::InProgress,
            core::backups::BackupStatus::Successful => api::BackupStatus::Successful,
            core::backups::BackupStatus::Failed => api::BackupStatus::Failed,
        },
        size_bytes: archive.size_bytes,
        checksum: archive.checksum,
        location: archive.location,
        completed_at_unix_ms: archive.completed_at_unix_ms,
    }
}
