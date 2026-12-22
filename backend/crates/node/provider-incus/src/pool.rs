//! Storage pool parsing over the Incus REST API.

use std::collections::BTreeMap;

use agent_core::storage::{PoolConfig, PoolInfo, PoolSource};
use leaf_kernel::error::DomainError;
use serde_json::Value;

use crate::api::IncusError;
use crate::capabilities::string_field;
use crate::provider::domain_error;

/// Turn an Incus failure into the domain's vocabulary for pool operations.
pub(crate) fn pool_error(error: &IncusError) -> DomainError {
    match error {
        IncusError::Refused { status: 404, .. } => DomainError::not_found("storage pool"),
        other => domain_error(other),
    }
}

/// Read a pool's configuration map as strings.
pub(crate) fn string_map(value: Option<&Value>) -> BTreeMap<String, String> {
    value.and_then(Value::as_object).map_or_default(|map| {
        map.iter()
            .filter_map(|(key, value)| value.as_str().map(|value| (key.clone(), value.to_owned())))
            .collect()
    })
}

/// The source text a pool's configuration names, when it has one.
fn pool_source_text(driver: &str, config: &BTreeMap<String, String>) -> Option<String> {
    config
        .get("source")
        .or_else(|| config.get("zfs.pool_name"))
        .or_else(|| config.get("lvm.vg_name"))
        .or_else(|| {
            (driver == "ceph")
                .then(|| config.get("ceph.pool"))
                .flatten()
        })
        .cloned()
}

/// Build the reported pool inventory entry from one Incus pool object.
pub(crate) fn parse_pool_info(metadata: &Value) -> PoolInfo {
    let driver = string_field(metadata, "driver");
    let configuration = string_map(metadata.get("config"));
    let source = pool_source_text(&driver, &configuration);
    PoolInfo {
        name: string_field(metadata, "name"),
        kind: driver,
        source,
        total_bytes: metadata
            .get("total")
            .and_then(Value::as_u64)
            .filter(|total| *total > 0),
        used_bytes: metadata.get("used").and_then(Value::as_u64),
        configuration,
    }
}

/// Build the pool definition from one Incus pool object.
pub(crate) fn parse_pool_config(metadata: &Value) -> PoolConfig {
    let driver = string_field(metadata, "driver");
    let configuration = string_map(metadata.get("config"));
    let source = pool_source_text(&driver, &configuration)
        .map(|source| PoolSource::from_driver(&driver, source));
    PoolConfig {
        name: string_field(metadata, "name"),
        driver,
        source,
        configuration,
        total_bytes: metadata
            .get("total")
            .and_then(Value::as_u64)
            .filter(|total| *total > 0),
        used_bytes: metadata.get("used").and_then(Value::as_u64),
    }
}
