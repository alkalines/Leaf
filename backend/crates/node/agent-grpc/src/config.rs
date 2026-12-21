//! Node configuration apply over the envelope: validate the pushed desired
//! document through `node-config`, run the apply engine, and map its report to
//! the typed [`ApplyConfigResultPayload`].

use std::net::IpAddr;

use agent_core::observed_state::{AppliedConfigState, AppliedConfigStatus, ObservedChange};
use async_trait::async_trait;
use ipnet::IpNet;
use jiff::Timestamp;
use node_config::{
    ApplyEngine, ApplyReport, ApplyResult, ConfigError, DataRoot, DataRootPurpose, DesiredConfig,
    FeaturesConfig, FieldError, FieldErrorKind, FirewallConfig, FirewallToggles, NetworkSpec,
    PoolSpec, Subsystem, SubsystemStatus, UpnpConfig,
};
use node_protocol::config::{
    ApplyConfigOutcomeDto, ApplyConfigPayload, ApplyConfigResultPayload, DataRootPurposeDto,
    DesiredConfigDto, FieldErrorDto, FieldErrorKindDto, SubsystemDto, SubsystemResultDto,
    SubsystemResultStatusDto,
};
use node_protocol::{ControlKind, ControlMessage};

use crate::observed::ObservedStateSource;

/// Seam the envelope's `ApplyConfig` handler runs through.
///
/// Production uses the `node-config` [`ApplyEngine`]; tests inject a fake to
/// model a node without configuration apply wired.
#[async_trait]
pub trait NodeConfigApply: Send + Sync {
    /// Validate and apply `desired` at `now`, returning the structured report.
    async fn apply(
        &self,
        desired: DesiredConfig,
        now: Timestamp,
    ) -> Result<ApplyReport, ConfigError>;
}

#[async_trait]
impl NodeConfigApply for ApplyEngine {
    async fn apply(
        &self,
        desired: DesiredConfig,
        now: Timestamp,
    ) -> Result<ApplyReport, ConfigError> {
        ApplyEngine::apply(self, desired, now).await
    }
}

/// Handle one `ApplyConfig` control and build its `ApplyConfigResult` reply.
///
/// A malformed payload shape answers with an `Error` control; every other
/// outcome, including a node without configuration apply wired, answers with a
/// structured `ApplyConfigResult`.
pub(crate) async fn apply_config_control(
    apply: Option<&dyn NodeConfigApply>,
    observed: &ObservedStateSource,
    now: Timestamp,
    message: &ControlMessage,
) -> Result<ControlMessage, tonic::Status> {
    let payload = match message.payload_as::<ApplyConfigPayload>() {
        Ok(payload) => payload,
        Err(error) => return crate::envelope::error_control("malformed", &error.to_string()),
    };
    let result = match apply {
        Some(engine) => execute(engine, observed, now, &payload).await,
        None => refused_result(&payload),
    };
    ControlMessage::from_payload(ControlKind::ApplyConfigResult, &result)
        .map_err(|error| tonic::Status::internal(error.to_string()))
}

async fn execute(
    engine: &dyn NodeConfigApply,
    observed: &ObservedStateSource,
    now: Timestamp,
    payload: &ApplyConfigPayload,
) -> ApplyConfigResultPayload {
    let desired = match desired_from_payload(payload) {
        Ok(desired) => desired,
        Err(errors) => return rejected_result(payload, &errors),
    };
    if desired.digest() != payload.digest() {
        let error = invalid_field("digest", "pushed digest does not match the document");
        return rejected_result(payload, &[error]);
    }
    match engine.apply(desired, now).await {
        Ok(report) => {
            record_observed(observed, now, &report);
            result_from_report(payload, &report)
        }
        Err(ConfigError::RevisionConflict { current, .. }) => ApplyConfigResultPayload::new(
            payload.revision(),
            payload.digest(),
            ApplyConfigOutcomeDto::Conflict,
        )
        .with_applied_revision(current)
        .with_current_revision(current),
        Err(error) => ApplyConfigResultPayload::new(
            payload.revision(),
            payload.digest(),
            ApplyConfigOutcomeDto::Failed,
        )
        .with_field_errors(vec![FieldErrorDto::new(
            "config",
            error.to_string(),
            FieldErrorKindDto::Invalid,
        )]),
    }
}

fn refused_result(payload: &ApplyConfigPayload) -> ApplyConfigResultPayload {
    ApplyConfigResultPayload::new(
        payload.revision(),
        payload.digest(),
        ApplyConfigOutcomeDto::Failed,
    )
    .with_field_errors(vec![FieldErrorDto::new(
        "config",
        "node configuration apply is not available on this node",
        FieldErrorKindDto::Invalid,
    )])
}

fn rejected_result(
    payload: &ApplyConfigPayload,
    errors: &[FieldError],
) -> ApplyConfigResultPayload {
    let restart_required_fields = errors
        .iter()
        .filter(|error| error.kind == FieldErrorKind::RestartRequired)
        .map(|error| error.field.clone())
        .collect();
    let field_errors = errors.iter().cloned().map(field_error_dto).collect();
    ApplyConfigResultPayload::new(
        payload.revision(),
        payload.digest(),
        ApplyConfigOutcomeDto::Rejected,
    )
    .with_field_errors(field_errors)
    .with_restart_required_fields(restart_required_fields)
}

fn result_from_report(
    payload: &ApplyConfigPayload,
    report: &ApplyReport,
) -> ApplyConfigResultPayload {
    let outcome = match report.outcome() {
        ApplyResult::Applied => ApplyConfigOutcomeDto::Applied,
        ApplyResult::Unchanged => ApplyConfigOutcomeDto::Unchanged,
        ApplyResult::Rejected { .. } => ApplyConfigOutcomeDto::Rejected,
        ApplyResult::Failed { .. } => ApplyConfigOutcomeDto::Failed,
    };
    let field_errors = match report.outcome() {
        ApplyResult::Rejected { errors } => errors.iter().cloned().map(field_error_dto).collect(),
        ApplyResult::Applied | ApplyResult::Unchanged | ApplyResult::Failed { .. } => Vec::new(),
    };
    let restart_required_fields = report
        .restart_required_fields()
        .iter()
        .map(|error| error.field.clone())
        .collect();
    let mut result = ApplyConfigResultPayload::new(payload.revision(), payload.digest(), outcome)
        .with_field_errors(field_errors)
        .with_restart_required_fields(restart_required_fields)
        .with_new_exposure_refused(report.new_exposure_refused());
    if report.applied_revision() > 0 {
        result = result.with_applied_revision(report.applied_revision());
    }
    if !matches!(outcome, ApplyConfigOutcomeDto::Rejected) {
        let failed = match report.outcome() {
            ApplyResult::Failed {
                subsystem, reason, ..
            } => Some((*subsystem, reason.as_str())),
            _ => None,
        };
        result = result.with_subsystems(subsystems_from_report(report, failed));
    }
    result
}

fn subsystems_from_report(
    report: &ApplyReport,
    failed: Option<(Subsystem, &str)>,
) -> Vec<SubsystemResultDto> {
    Subsystem::ALL
        .into_iter()
        .map(|subsystem| {
            if let Some((failed_subsystem, reason)) = failed
                && failed_subsystem == subsystem
            {
                return SubsystemResultDto::new(
                    subsystem_dto(subsystem),
                    SubsystemResultStatusDto::Failed,
                    Some(reason.to_owned()),
                );
            }
            match report.subsystem_statuses().status(subsystem) {
                SubsystemStatus::Applied => SubsystemResultDto::new(
                    subsystem_dto(subsystem),
                    SubsystemResultStatusDto::Applied,
                    None,
                ),
                SubsystemStatus::Failed { reason } => SubsystemResultDto::new(
                    subsystem_dto(subsystem),
                    SubsystemResultStatusDto::Failed,
                    Some(reason.clone()),
                ),
                SubsystemStatus::Degraded { reason } => SubsystemResultDto::new(
                    subsystem_dto(subsystem),
                    SubsystemResultStatusDto::Degraded,
                    Some(reason.clone()),
                ),
            }
        })
        .collect()
}

fn field_error_dto(error: FieldError) -> FieldErrorDto {
    let kind = match error.kind {
        FieldErrorKind::Invalid => FieldErrorKindDto::Invalid,
        FieldErrorKind::RestartRequired => FieldErrorKindDto::RestartRequired,
    };
    FieldErrorDto::new(error.field, error.reason, kind)
}

fn subsystem_dto(subsystem: Subsystem) -> SubsystemDto {
    match subsystem {
        Subsystem::DataRoots => SubsystemDto::DataRoots,
        Subsystem::Pools => SubsystemDto::Pools,
        Subsystem::Network => SubsystemDto::Network,
        Subsystem::Firewall => SubsystemDto::Firewall,
        Subsystem::Features => SubsystemDto::Features,
    }
}

fn desired_from_payload(payload: &ApplyConfigPayload) -> Result<DesiredConfig, Vec<FieldError>> {
    let document = payload.document();
    let (roots, mut errors) = data_roots_from_dto(document);
    let (pools, pool_errors) = pools_from_dto(document);
    errors.extend(pool_errors);
    let (networks, network_errors) = networks_from_dto(document);
    errors.extend(network_errors);
    let (firewall, firewall_errors) = firewall_from_dto(document);
    errors.extend(firewall_errors);
    let (features, feature_errors) = features_from_dto(document);
    errors.extend(feature_errors);
    if !errors.is_empty() {
        return Err(errors);
    }
    let (Some(firewall), Some(features)) = (firewall, features) else {
        return Err(vec![invalid_field(
            "config",
            "the desired document is incomplete",
        )]);
    };
    DesiredConfig::new(
        payload.revision(),
        roots,
        pools,
        networks,
        firewall,
        features,
    )
}

fn data_roots_from_dto(document: &DesiredConfigDto) -> (Vec<DataRoot>, Vec<FieldError>) {
    let mut roots = Vec::new();
    let mut errors = Vec::new();
    for (index, root) in document.data_roots().iter().enumerate() {
        let purposes = root
            .purposes()
            .iter()
            .map(|purpose| purpose_from_dto(*purpose))
            .collect();
        match DataRoot::new(
            root.name().to_owned(),
            root.path().to_owned(),
            purposes,
            root.reserve_bytes(),
        ) {
            Ok(root) => roots.push(root),
            Err(field_errors) => {
                errors.extend(prefixed(field_errors, &format!("data_roots[{index}]")));
            }
        }
    }
    (roots, errors)
}

fn pools_from_dto(document: &DesiredConfigDto) -> (Vec<PoolSpec>, Vec<FieldError>) {
    let mut pools = Vec::new();
    let mut errors = Vec::new();
    for (index, pool) in document.pools().iter().enumerate() {
        match PoolSpec::new(
            pool.name().to_owned(),
            pool.data_root().to_owned(),
            pool.driver().to_owned(),
        ) {
            Ok(pool) => pools.push(pool),
            Err(field_errors) => errors.extend(prefixed(field_errors, &format!("pools[{index}]"))),
        }
    }
    (pools, errors)
}

fn networks_from_dto(document: &DesiredConfigDto) -> (Vec<NetworkSpec>, Vec<FieldError>) {
    let mut networks = Vec::new();
    let mut errors = Vec::new();
    for (index, network) in document.networks().iter().enumerate() {
        let prefix = format!("networks[{index}]");
        let cidr = if let Ok(cidr) = network.cidr().parse::<IpNet>() {
            Some(cidr)
        } else {
            errors.push(invalid_field(
                format!("{prefix}.cidr"),
                format!("`{}` is not a valid CIDR", network.cidr()),
            ));
            None
        };
        let gateway = match network.gateway() {
            Some(text) => {
                if let Ok(address) = text.parse::<IpAddr>() {
                    Some(Some(address))
                } else {
                    errors.push(invalid_field(
                        format!("{prefix}.gateway"),
                        format!("`{text}` is not a valid IP address"),
                    ));
                    None
                }
            }
            None => Some(None),
        };
        let (Some(cidr), Some(gateway)) = (cidr, gateway) else {
            continue;
        };
        match NetworkSpec::new(network.name().to_owned(), cidr, gateway) {
            Ok(spec) => networks.push(spec),
            Err(field_errors) => errors.extend(prefixed(field_errors, &prefix)),
        }
    }
    (networks, errors)
}

fn firewall_from_dto(document: &DesiredConfigDto) -> (Option<FirewallConfig>, Vec<FieldError>) {
    let firewall = document.firewall();
    let toggles = firewall.toggles();
    match FirewallConfig::new(
        firewall.uplink().to_owned(),
        firewall.enabled(),
        FirewallToggles::new(toggles.nat(), toggles.forwarding()),
    ) {
        Ok(firewall) => (Some(firewall), Vec::new()),
        Err(field_errors) => (None, prefixed(field_errors, "firewall")),
    }
}

fn features_from_dto(document: &DesiredConfigDto) -> (Option<FeaturesConfig>, Vec<FieldError>) {
    let upnp = document.features().upnp();
    match UpnpConfig::new(upnp.enabled(), upnp.max_ttl_seconds()) {
        Ok(upnp) => (Some(FeaturesConfig::new(upnp)), Vec::new()),
        Err(field_errors) => (None, prefixed(field_errors, "features.upnp")),
    }
}

fn purpose_from_dto(purpose: DataRootPurposeDto) -> DataRootPurpose {
    match purpose {
        DataRootPurposeDto::Volumes => DataRootPurpose::Volumes,
        DataRootPurposeDto::Backups => DataRootPurpose::Backups,
        DataRootPurposeDto::Archives => DataRootPurpose::Archives,
        DataRootPurposeDto::Temp => DataRootPurpose::Temp,
        DataRootPurposeDto::Media => DataRootPurpose::Media,
    }
}

fn prefixed(errors: Vec<FieldError>, prefix: &str) -> Vec<FieldError> {
    errors
        .into_iter()
        .map(|error| FieldError {
            field: format!("{prefix}.{}", error.field),
            ..error
        })
        .collect()
}

fn invalid_field(field: impl Into<String>, reason: impl Into<String>) -> FieldError {
    FieldError {
        field: field.into(),
        reason: reason.into(),
        kind: FieldErrorKind::Invalid,
    }
}

fn record_observed(observed: &ObservedStateSource, now: Timestamp, report: &ApplyReport) {
    let Some(state) = applied_config_state(report) else {
        return;
    };
    let tracker = observed.current();
    if tracker.snapshot().applied_config() == Some(&state) {
        return;
    }
    tracker.record(ObservedChange::applied_config_changed(Some(state)), now);
}

fn applied_config_state(report: &ApplyReport) -> Option<AppliedConfigState> {
    let revision = report.applied_revision();
    let digest = report.digest();
    if revision == 0 || digest.trim().is_empty() {
        return None;
    }
    let status = match report.outcome() {
        ApplyResult::Applied | ApplyResult::Unchanged => AppliedConfigStatus::Applied,
        ApplyResult::Rejected { errors } => {
            if report.restart_required_fields().is_empty() {
                AppliedConfigStatus::Failed {
                    reason: describe_errors(errors),
                }
            } else {
                AppliedConfigStatus::RestartRequired {
                    reason: describe_errors(report.restart_required_fields()),
                }
            }
        }
        ApplyResult::Failed { reason, .. } => {
            let degraded = Subsystem::ALL.into_iter().find_map(|subsystem| {
                match report.subsystem_statuses().status(subsystem) {
                    SubsystemStatus::Degraded { reason } => Some(reason.clone()),
                    SubsystemStatus::Applied | SubsystemStatus::Failed { .. } => None,
                }
            });
            match degraded {
                Some(reason) => AppliedConfigStatus::Degraded { reason },
                None => AppliedConfigStatus::Failed {
                    reason: reason.clone(),
                },
            }
        }
    };
    AppliedConfigState::new(revision, digest, status).ok()
}

fn describe_errors(errors: &[FieldError]) -> String {
    if errors.is_empty() {
        return "configuration rejected".to_owned();
    }
    errors
        .iter()
        .map(|error| format!("{}: {}", error.field, error.reason))
        .collect::<Vec<_>>()
        .join("; ")
}
