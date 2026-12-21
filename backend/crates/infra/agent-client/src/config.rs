//! Mapping between the domain desired configuration and the node protocol's
//! configuration payloads.

use domain_nodes::{
    ConfigApplyOutcome, ConfigApplyReport, ConfigFieldError, ConfigFieldErrorKind, ConfigSubsystem,
    ConfigSubsystemStatus, ConfigSubsystemStatuses, DataRootPurpose, DesiredNodeConfig,
};
use leaf_kernel::error::DomainError;
use node_protocol::config::{
    ApplyConfigOutcomeDto, ApplyConfigPayload, ApplyConfigResultPayload, DataRootDto,
    DataRootPurposeDto, DesiredConfigDto, FeaturesConfigDto, FieldErrorKindDto, FirewallConfigDto,
    FirewallTogglesDto, NetworkSpecDto, PoolSpecDto, SubsystemDto, SubsystemResultStatusDto,
    UpnpConfigDto,
};

/// Build the protocol payload for a desired configuration revision.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when a document field is blank or a
/// data root carries no purpose, which the domain constructors already refuse.
pub(crate) fn apply_config_payload(
    desired: &DesiredNodeConfig,
) -> Result<ApplyConfigPayload, DomainError> {
    let data_roots = desired
        .data_roots()
        .iter()
        .map(|root| {
            let purposes = root
                .purposes()
                .iter()
                .map(|purpose| purpose_dto(*purpose))
                .collect();
            DataRootDto::new(
                root.name().to_owned(),
                root.path().to_string_lossy().into_owned(),
                purposes,
                root.reserve_bytes(),
            )
            .map_err(|error| DomainError::validation("config", error.to_string()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let pools = desired
        .pools()
        .iter()
        .map(|pool| {
            PoolSpecDto::new(
                pool.name().to_owned(),
                pool.data_root().to_owned(),
                pool.driver().to_owned(),
            )
            .map_err(|error| DomainError::validation("config", error.to_string()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let networks = desired
        .networks()
        .iter()
        .map(|network| {
            NetworkSpecDto::new(
                network.name().to_owned(),
                network.cidr().to_string(),
                network.gateway().map(|address| address.to_string()),
            )
            .map_err(|error| DomainError::validation("config", error.to_string()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let firewall = desired.firewall();
    let toggles = firewall.toggles();
    let firewall = FirewallConfigDto::new(
        firewall.uplink().to_owned(),
        firewall.enabled(),
        FirewallTogglesDto::new(toggles.nat(), toggles.forwarding()),
    )
    .map_err(|error| DomainError::validation("config", error.to_string()))?;
    let upnp = desired.features().upnp();
    let features =
        FeaturesConfigDto::new(UpnpConfigDto::new(upnp.enabled(), upnp.max_ttl_seconds()));
    let document = DesiredConfigDto::new(data_roots, pools, networks, firewall, features);
    Ok(ApplyConfigPayload::new(
        desired.revision(),
        desired.digest(),
        document,
    ))
}

/// Map the node's apply result into the panel's [`ConfigApplyReport`].
pub(crate) fn config_apply_report(payload: &ApplyConfigResultPayload) -> ConfigApplyReport {
    let field_errors: Vec<ConfigFieldError> = payload
        .field_errors()
        .iter()
        .map(|error| match error.kind() {
            FieldErrorKindDto::Invalid => ConfigFieldError::invalid(error.field(), error.reason()),
            FieldErrorKindDto::RestartRequired => {
                ConfigFieldError::restart_required(error.field(), error.reason())
            }
        })
        .collect();
    let mut statuses = ConfigSubsystemStatuses::all_applied();
    let mut degraded = Vec::new();
    let mut failed = None;
    for result in payload.subsystems() {
        let subsystem = subsystem_domain(result.subsystem());
        let status = match result.status() {
            SubsystemResultStatusDto::Applied => ConfigSubsystemStatus::Applied,
            SubsystemResultStatusDto::Failed => {
                let reason = result
                    .reason()
                    .unwrap_or("subsystem apply failed")
                    .to_owned();
                failed = Some((subsystem, reason.clone()));
                ConfigSubsystemStatus::Failed { reason }
            }
            SubsystemResultStatusDto::Degraded => {
                let reason = result.reason().unwrap_or("subsystem degraded").to_owned();
                degraded.push(subsystem);
                ConfigSubsystemStatus::Degraded { reason }
            }
        };
        statuses = statuses.with_status(subsystem, status);
    }
    let outcome = match payload.outcome() {
        ApplyConfigOutcomeDto::Applied => ConfigApplyOutcome::Applied,
        ApplyConfigOutcomeDto::Unchanged => ConfigApplyOutcome::Unchanged,
        ApplyConfigOutcomeDto::Rejected => ConfigApplyOutcome::Rejected {
            errors: field_errors.clone(),
        },
        ApplyConfigOutcomeDto::Failed => {
            let (subsystem, reason) = failed.unwrap_or_else(|| {
                let reason = field_errors.first().map_or_else(
                    || "configuration apply failed".to_owned(),
                    |error| error.reason().to_owned(),
                );
                (ConfigSubsystem::DataRoots, reason)
            });
            ConfigApplyOutcome::Failed {
                subsystem,
                reason,
                rolled_back: Vec::new(),
                degraded,
            }
        }
        ApplyConfigOutcomeDto::Conflict => ConfigApplyOutcome::Stale {
            pushed_revision: payload.revision(),
            current_revision: payload
                .current_revision()
                .or(payload.applied_revision())
                .unwrap_or(0),
        },
    };
    let restart_required_fields = payload
        .restart_required_fields()
        .iter()
        .map(|field| {
            let reason = field_errors
                .iter()
                .find(|error| {
                    error.field() == field && error.kind() == ConfigFieldErrorKind::RestartRequired
                })
                .map_or_else(
                    || "requires a node restart".to_owned(),
                    |error| error.reason().to_owned(),
                );
            ConfigFieldError::restart_required(field.clone(), reason)
        })
        .collect();
    ConfigApplyReport::new(
        outcome,
        payload.applied_revision().unwrap_or(0),
        payload.digest().to_owned(),
        statuses,
        restart_required_fields,
        payload.new_exposure_refused(),
    )
}

fn purpose_dto(purpose: DataRootPurpose) -> DataRootPurposeDto {
    match purpose {
        DataRootPurpose::Volumes => DataRootPurposeDto::Volumes,
        DataRootPurpose::Backups => DataRootPurposeDto::Backups,
        DataRootPurpose::Archives => DataRootPurposeDto::Archives,
        DataRootPurpose::Temp => DataRootPurposeDto::Temp,
        DataRootPurpose::Media => DataRootPurposeDto::Media,
    }
}

fn subsystem_domain(subsystem: SubsystemDto) -> ConfigSubsystem {
    match subsystem {
        SubsystemDto::DataRoots => ConfigSubsystem::DataRoots,
        SubsystemDto::Pools => ConfigSubsystem::Pools,
        SubsystemDto::Network => ConfigSubsystem::Network,
        SubsystemDto::Firewall => ConfigSubsystem::Firewall,
        SubsystemDto::Features => ConfigSubsystem::Features,
    }
}
