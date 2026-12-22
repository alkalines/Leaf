//! `ConfigReconciler` for Incus: desired storage pools, networks and profiles.

use std::collections::BTreeMap;

use agent_core::reconcile::{
    ConfigReconciler, DesiredIncusConfig, NetworkDefinition, PoolDefinition, ProfileDefinition,
    ReconcileReport,
};
use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use serde_json::{Value, json};

use crate::api::IncusError;
use crate::capabilities::string_field;
use crate::provider::{IncusProvider, domain_error};

#[async_trait]
impl ConfigReconciler for IncusProvider {
    fn supports_reconcile(&self) -> bool {
        true
    }

    async fn reconcile(
        &self,
        desired: &DesiredIncusConfig,
    ) -> Result<ReconcileReport, DomainError> {
        let mut report = ReconcileReport::default();
        for pool in &desired.pools {
            self.reconcile_pool(pool, &mut report).await?;
        }
        for network in &desired.networks {
            self.reconcile_network(network, &mut report).await?;
        }
        for profile in &desired.profiles {
            self.reconcile_profile(profile, &mut report).await?;
        }
        Ok(report)
    }
}

impl IncusProvider {
    async fn reconcile_pool(
        &self,
        pool: &PoolDefinition,
        report: &mut ReconcileReport,
    ) -> Result<(), DomainError> {
        let path = format!("/storage-pools/{}", pool.name);
        let mut config = pool.configuration.clone();
        if let Some(source) = &pool.source {
            let key = if pool.driver == "zfs" {
                "zfs.pool_name"
            } else {
                "source"
            };
            config
                .entry(key.to_owned())
                .or_insert_with(|| source.clone());
        }
        let Some(existing) = self.get_optional(&path).await? else {
            let body = json!({
                "name": pool.name,
                "driver": pool.driver,
                "config": config,
            });
            self.api()
                .request("POST", "/storage-pools", Some(body))
                .await
                .map_err(|error| domain_error(&error))?;
            report.created.push(format!("pool/{}", pool.name));
            return Ok(());
        };
        let existing_config = string_map(existing.get("config"));
        let matches = string_field(&existing, "driver") == pool.driver
            && config_subset_matches(&config, &existing_config);
        if matches {
            report.unchanged.push(format!("pool/{}", pool.name));
        } else {
            self.api()
                .request("PUT", &path, Some(json!({ "config": config })))
                .await
                .map_err(|error| domain_error(&error))?;
            report.updated.push(format!("pool/{}", pool.name));
        }
        Ok(())
    }

    async fn reconcile_network(
        &self,
        network: &NetworkDefinition,
        report: &mut ReconcileReport,
    ) -> Result<(), DomainError> {
        let path = format!("/networks/{}", network.name);
        let Some(existing) = self.get_optional(&path).await? else {
            let body = json!({
                "name": network.name,
                "type": "bridge",
                "config": network.configuration,
            });
            self.api()
                .request("POST", "/networks", Some(body))
                .await
                .map_err(|error| domain_error(&error))?;
            report.created.push(format!("network/{}", network.name));
            return Ok(());
        };
        let existing_config = string_map(existing.get("config"));
        if config_subset_matches(&network.configuration, &existing_config) {
            report.unchanged.push(format!("network/{}", network.name));
        } else {
            self.api()
                .request(
                    "PUT",
                    &path,
                    Some(json!({ "config": network.configuration })),
                )
                .await
                .map_err(|error| domain_error(&error))?;
            report.updated.push(format!("network/{}", network.name));
        }
        Ok(())
    }

    async fn reconcile_profile(
        &self,
        profile: &ProfileDefinition,
        report: &mut ReconcileReport,
    ) -> Result<(), DomainError> {
        let path = format!("/profiles/{}", profile.name);
        let Some(existing) = self.get_optional(&path).await? else {
            let body = json!({
                "name": profile.name,
                "config": profile.config,
                "devices": profile.devices,
            });
            self.api()
                .request("POST", "/profiles", Some(body))
                .await
                .map_err(|error| domain_error(&error))?;
            report.created.push(format!("profile/{}", profile.name));
            return Ok(());
        };
        let existing_config = string_map(existing.get("config"));
        let existing_devices = device_map(existing.get("devices"));
        let matches = config_subset_matches(&profile.config, &existing_config)
            && existing_devices == profile.devices;
        if matches {
            report.unchanged.push(format!("profile/{}", profile.name));
        } else {
            self.api()
                .request(
                    "PUT",
                    &path,
                    Some(json!({
                        "config": profile.config,
                        "devices": profile.devices,
                    })),
                )
                .await
                .map_err(|error| domain_error(&error))?;
            report.updated.push(format!("profile/{}", profile.name));
        }
        Ok(())
    }

    /// Read a resource, treating a missing one as absent.
    async fn get_optional(&self, path: &str) -> Result<Option<Value>, DomainError> {
        match self.api().request("GET", path, None).await {
            Ok(response) => Ok(response.get("metadata").cloned()),
            Err(IncusError::Refused { status: 404, .. }) => Ok(None),
            Err(error) => Err(domain_error(&error)),
        }
    }
}

fn string_map(value: Option<&Value>) -> BTreeMap<String, String> {
    value.and_then(Value::as_object).map_or_default(|map| {
        map.iter()
            .filter_map(|(key, value)| value.as_str().map(|value| (key.clone(), value.to_owned())))
            .collect()
    })
}

fn device_map(value: Option<&Value>) -> BTreeMap<String, BTreeMap<String, String>> {
    value.and_then(Value::as_object).map_or_default(|devices| {
        devices
            .iter()
            .map(|(name, device)| (name.clone(), string_map(Some(device))))
            .collect()
    })
}

fn config_subset_matches(
    desired: &BTreeMap<String, String>,
    existing: &BTreeMap<String, String>,
) -> bool {
    desired
        .iter()
        .all(|(key, value)| existing.get(key) == Some(value))
}
