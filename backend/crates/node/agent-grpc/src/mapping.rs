//! Maps between the protocol's messages and `agent-core`'s values.
//!
//! Every conversion lives here so the service layer never touches protobuf
//! types directly and a field change breaks one place.

use std::collections::BTreeMap;

use agent_core::backups::{BackupArchive, BackupStatus, BackupStore};
use agent_core::files::{FileEntry as CoreFileEntry, FileError, FileKind};
use agent_core::{
    CapabilitySnapshot as CoreCapabilitySnapshot, CapabilityState as CoreCapabilityState,
    ExternalId, InstanceKind, InstanceRef as CoreInstanceRef, InstanceSpec, InstanceState,
    PowerAction,
};
use leaf_kernel::error::DomainError;
use leaf_proto::agent::v1;

/// The protocol form of an instance kind.
#[must_use]
pub fn kind_to_proto(kind: InstanceKind) -> v1::InstanceKind {
    match kind {
        InstanceKind::Vm => v1::InstanceKind::Vm,
        InstanceKind::Container => v1::InstanceKind::Container,
        InstanceKind::Game => v1::InstanceKind::Game,
    }
}

/// Read a kind off the wire.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] for the unspecified variant or a value
/// this agent does not know.
pub fn kind_from_proto(kind: i32) -> Result<InstanceKind, DomainError> {
    match v1::InstanceKind::try_from(kind) {
        Ok(v1::InstanceKind::Vm) => Ok(InstanceKind::Vm),
        Ok(v1::InstanceKind::Container) => Ok(InstanceKind::Container),
        Ok(v1::InstanceKind::Game) => Ok(InstanceKind::Game),
        Ok(v1::InstanceKind::Unspecified) | Err(_) => Err(DomainError::validation(
            "kind",
            format!("unsupported instance kind {kind}"),
        )),
    }
}

/// Read an optional instance kind off the wire; the unspecified variant and
/// unknown values mean no kind.
#[must_use]
pub fn optional_kind_from_proto(kind: i32) -> Option<InstanceKind> {
    match v1::InstanceKind::try_from(kind) {
        Ok(v1::InstanceKind::Vm) => Some(InstanceKind::Vm),
        Ok(v1::InstanceKind::Container) => Some(InstanceKind::Container),
        Ok(v1::InstanceKind::Game) => Some(InstanceKind::Game),
        Ok(v1::InstanceKind::Unspecified) | Err(_) => None,
    }
}

/// Read an instance reference off the wire.
///
/// The kind must name a real instance kind and the provider id must not be
/// blank; the reference's constructor enforces the id rule.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] for an unspecified or unknown kind or a
/// blank provider id.
pub fn instance_ref_from_proto(instance: &v1::InstanceRef) -> Result<CoreInstanceRef, DomainError> {
    let kind = kind_from_proto(instance.kind)?;
    CoreInstanceRef::new(kind, ExternalId::new(instance.provider_id.clone()))
}

/// The error text a progress failure carries: the domain detail without the
/// `Unavailable` variant's display suffix, which the panel re-wraps.
#[must_use]
pub fn failure_message(error: &DomainError) -> String {
    match error {
        DomainError::Unavailable(detail) => detail.clone(),
        _ => error.to_string(),
    }
}

/// The protocol form of an instance state.
#[must_use]
pub fn state_to_proto(state: InstanceState) -> v1::InstanceState {
    match state {
        InstanceState::Provisioning => v1::InstanceState::Provisioning,
        InstanceState::Running => v1::InstanceState::Running,
        InstanceState::Stopped => v1::InstanceState::Stopped,
        InstanceState::Error => v1::InstanceState::Error,
        InstanceState::Deleting => v1::InstanceState::Deleting,
    }
}

/// The protocol form of a power action.
#[must_use]
pub fn power_to_proto(action: PowerAction) -> v1::PowerAction {
    match action {
        PowerAction::Start => v1::PowerAction::Start,
        PowerAction::Stop => v1::PowerAction::Stop,
        PowerAction::Restart => v1::PowerAction::Restart,
        PowerAction::ForceStop => v1::PowerAction::ForceStop,
    }
}

/// Read a power action off the wire.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] for the unspecified variant or an unknown
/// value.
pub fn power_from_proto(action: i32) -> Result<PowerAction, DomainError> {
    match v1::PowerAction::try_from(action) {
        Ok(v1::PowerAction::Start) => Ok(PowerAction::Start),
        Ok(v1::PowerAction::Stop) => Ok(PowerAction::Stop),
        Ok(v1::PowerAction::Restart) => Ok(PowerAction::Restart),
        Ok(v1::PowerAction::ForceStop) => Ok(PowerAction::ForceStop),
        Ok(v1::PowerAction::Unspecified) | Err(_) => Err(DomainError::validation(
            "action",
            format!("unsupported power action {action}"),
        )),
    }
}

/// Read a spec off the wire.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] for an unknown kind or a resource the
/// spec's own constructor rejects.
pub fn spec_from_proto(spec: &v1::InstanceSpec) -> Result<InstanceSpec, DomainError> {
    let mut parsed = InstanceSpec::new(
        kind_from_proto(spec.kind)?,
        spec.cores,
        spec.memory_mb,
        spec.disk_gb,
        spec.image.clone(),
        spec.extras
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect::<BTreeMap<_, _>>(),
    )?;
    if !spec.template_id.trim().is_empty() {
        parsed = parsed.with_template_id(spec.template_id.clone());
    }
    if !spec.iso_id.trim().is_empty() {
        parsed = parsed.with_iso_id(spec.iso_id.clone());
    }
    Ok(parsed)
}

/// Read a full instance configuration off the wire.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the resources or image are
/// invalid.
pub fn instance_configuration_from_proto(
    request: &v1::UpdateInstanceConfigRequest,
) -> Result<agent_core::lifecycle::InstanceConfiguration, DomainError> {
    if request.cores == 0 {
        return Err(DomainError::validation("cores", "must be positive"));
    }
    if request.memory_mb == 0 {
        return Err(DomainError::validation("memory_mb", "must be positive"));
    }
    if request.disk_gb == 0 {
        return Err(DomainError::validation("disk_gb", "must be positive"));
    }
    if request.image.trim().is_empty() {
        return Err(DomainError::validation("image", "blank"));
    }
    Ok(agent_core::lifecycle::InstanceConfiguration {
        cores: request.cores,
        memory_mb: request.memory_mb,
        disk_gb: request.disk_gb,
        image: request.image.clone(),
        environment: request
            .environment
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
        startup: request.startup.clone(),
        allocations: request
            .allocations
            .iter()
            .map(|allocation| agent_core::lifecycle::InstanceAllocation {
                id: allocation.id.clone(),
                ip: allocation.ip.clone(),
                port: u16::try_from(allocation.port).unwrap_or(0),
                primary: allocation.primary,
            })
            .collect(),
        mounts: request
            .mounts
            .iter()
            .map(|mount| agent_core::lifecycle::InstanceMount {
                source: mount.source.clone(),
                target: mount.target.clone(),
                read_only: mount.read_only,
            })
            .collect(),
        process_configuration: request.process_configuration.clone(),
        extras: request
            .extras
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    })
}

/// Map a domain error onto the status the panel receives.
#[must_use]
pub fn status_from_error(error: &DomainError) -> tonic::Status {
    match error {
        DomainError::Validation { .. } => tonic::Status::invalid_argument(error.to_string()),
        DomainError::NotFound { .. } => tonic::Status::not_found(error.to_string()),
        DomainError::Conflict(_) | DomainError::NotAcceptable(_) => {
            tonic::Status::failed_precondition(error.to_string())
        }
        DomainError::Forbidden => tonic::Status::permission_denied(error.to_string()),
        // The panel re-wraps an unavailable reason with the same suffix, so the
        // wire carries only the dependency detail.
        DomainError::Unavailable(detail) => tonic::Status::unavailable(detail.clone()),
        // The panel rebuilds "unsupported operation: <name>" from the code.
        DomainError::Unsupported(operation) => tonic::Status::unimplemented(operation.clone()),
        DomainError::RateLimited { .. } | DomainError::TooManyRequests(_) => {
            tonic::Status::resource_exhausted(error.to_string())
        }
    }
}

/// The protocol form of a capability snapshot, in snapshot order.
#[must_use]
pub fn capability_snapshot_to_proto(snapshot: &CoreCapabilitySnapshot) -> v1::CapabilitySnapshot {
    v1::CapabilitySnapshot {
        entries: snapshot
            .iter()
            .map(|((scope, operation), state)| v1::CapabilityEntry {
                scope: scope.as_str().to_owned(),
                operation: operation.as_str().to_owned(),
                state: capability_state_to_proto(state) as i32,
                reason: state.reason().unwrap_or_default().to_owned(),
            })
            .collect(),
    }
}

fn capability_state_to_proto(state: &CoreCapabilityState) -> v1::CapabilityState {
    match state {
        CoreCapabilityState::Ready => v1::CapabilityState::Ready,
        CoreCapabilityState::Unavailable { .. } => v1::CapabilityState::Unavailable,
        CoreCapabilityState::Unsupported => v1::CapabilityState::Unsupported,
    }
}

/// The protocol form of a file entry kind.
#[must_use]
pub fn file_kind_to_proto(kind: FileKind) -> v1::FileKind {
    match kind {
        FileKind::File => v1::FileKind::File,
        FileKind::Directory => v1::FileKind::Directory,
        FileKind::Symlink => v1::FileKind::Symlink,
    }
}

/// The protocol form of a file entry.
#[must_use]
pub fn file_entry_to_proto(entry: CoreFileEntry) -> v1::FileEntry {
    v1::FileEntry {
        path: entry.path,
        name: entry.name,
        kind: file_kind_to_proto(entry.kind) as i32,
        size_bytes: entry.size_bytes,
        permissions: entry.permissions,
        modified_at_unix_ms: entry.modified_at_unix_ms,
        editable: entry.editable,
    }
}

/// The protocol form of a backup status.
#[must_use]
pub fn backup_status_to_proto(status: BackupStatus) -> v1::BackupStatus {
    match status {
        BackupStatus::InProgress => v1::BackupStatus::InProgress,
        BackupStatus::Successful => v1::BackupStatus::Successful,
        BackupStatus::Failed => v1::BackupStatus::Failed,
    }
}

/// The completion event a finished backup reports.
#[must_use]
pub fn backup_completed_to_proto(archive: BackupArchive) -> v1::backup_progress::Completed {
    v1::backup_progress::Completed {
        backup_id: archive.backup_id,
        status: backup_status_to_proto(archive.status) as i32,
        size_bytes: archive.size_bytes,
        checksum: archive.checksum,
        location: archive.location,
        completed_at_unix_ms: archive.completed_at_unix_ms,
    }
}

/// Read a backup store descriptor off the wire.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the schema is blank.
pub fn backup_store_from_proto(store: &v1::BackupStore) -> Result<BackupStore, DomainError> {
    let configuration = store
        .configuration
        .iter()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    BackupStore::new(store.schema.clone(), configuration, store.location.clone())
}

/// Map a file failure onto the status the panel receives.
#[must_use]
pub fn status_from_file_error(error: &FileError) -> tonic::Status {
    match error {
        FileError::InvalidPath(_) | FileError::InvalidPermissions(_) => {
            tonic::Status::invalid_argument(error.to_string())
        }
        FileError::NotFound(_) => tonic::Status::not_found(error.to_string()),
        FileError::AlreadyExists(_) => tonic::Status::already_exists(error.to_string()),
        FileError::NotEditable(_) => tonic::Status::failed_precondition(error.to_string()),
        FileError::TooLarge(_) => tonic::Status::resource_exhausted(error.to_string()),
        FileError::TransferRefused(_) => tonic::Status::permission_denied(error.to_string()),
        FileError::Unsupported(_) => tonic::Status::unimplemented(error.to_string()),
        FileError::Provider(_) => tonic::Status::internal(error.to_string()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_round_trips_through_the_protocol() {
        for kind in InstanceKind::all() {
            let wire = kind_to_proto(kind) as i32;

            assert_eq!(
                kind_from_proto(wire).expect("a kind this crate encoded"),
                kind
            );
        }
    }

    #[test]
    fn every_state_has_a_protocol_form() {
        for state in InstanceState::all() {
            assert_ne!(state_to_proto(state), v1::InstanceState::Unspecified);
        }
    }

    #[test]
    fn the_unspecified_kind_is_refused() {
        let error = kind_from_proto(v1::InstanceKind::Unspecified as i32)
            .expect_err("the panel must name a kind");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "kind"),
            "{error}"
        );
    }

    #[test]
    fn a_spec_carries_its_extras_across_the_wire() {
        let wire = v1::InstanceSpec {
            kind: v1::InstanceKind::Game as i32,
            cores: 2,
            memory_mb: 4096,
            disk_gb: 20,
            image: "paper".to_owned(),
            extras: [("port".to_owned(), "25565".to_owned())]
                .into_iter()
                .collect(),
            template_id: "template-1".to_owned(),
            iso_id: "iso-1".to_owned(),
        };

        let spec = spec_from_proto(&wire).expect("a valid spec");

        assert_eq!(spec.kind(), InstanceKind::Game);
        assert_eq!(spec.extras()["port"], "25565");
        assert_eq!(spec.template_id(), Some("template-1"));
        assert_eq!(spec.iso_id(), Some("iso-1"));
    }

    #[test]
    fn every_domain_error_maps_to_a_distinct_status() {
        let codes: Vec<tonic::Code> = [
            DomainError::validation("field", "reason"),
            DomainError::not_found("server"),
            DomainError::conflict("busy"),
            DomainError::Forbidden,
            DomainError::unavailable("incus"),
            DomainError::unsupported("live migrate"),
        ]
        .iter()
        .map(|error| status_from_error(error).code())
        .collect();

        let mut unique: Vec<String> = codes.iter().map(ToString::to_string).collect();
        unique.sort_unstable();
        unique.dedup();

        assert_eq!(unique.len(), codes.len(), "{codes:?}");
    }

    #[test]
    fn an_unavailable_status_carries_only_the_detail() {
        let status = status_from_error(&DomainError::unavailable("incus socket"));

        assert_eq!(status.code(), tonic::Code::Unavailable);
        assert_eq!(status.message(), "incus socket");
    }

    #[test]
    fn an_unsupported_status_carries_only_the_operation() {
        let status = status_from_error(&DomainError::unsupported("live migrate"));

        assert_eq!(status.code(), tonic::Code::Unimplemented);
        assert_eq!(status.message(), "live migrate");
    }

    #[test]
    fn every_file_error_maps_to_a_distinct_status() {
        let codes: Vec<tonic::Code> = [
            FileError::InvalidPath("/../x".to_owned()),
            FileError::NotFound("/x".to_owned()),
            FileError::AlreadyExists("/x".to_owned()),
            FileError::NotEditable("/x".to_owned()),
            FileError::TooLarge("x".to_owned()),
            FileError::TransferRefused("expired".to_owned()),
            FileError::Unsupported("file write"),
            FileError::Provider("disk full".to_owned()),
        ]
        .iter()
        .map(|error| status_from_file_error(error).code())
        .collect();

        let mut unique: Vec<String> = codes.iter().map(ToString::to_string).collect();
        unique.sort_unstable();
        unique.dedup();

        assert_eq!(unique.len(), codes.len(), "{codes:?}");
    }

    #[test]
    fn a_blank_backup_store_schema_is_refused() {
        let error = backup_store_from_proto(&v1::BackupStore {
            schema: " ".to_owned(),
            configuration: std::collections::BTreeMap::new(),
            location: String::new(),
        })
        .expect_err("a store needs a schema");

        assert!(
            matches!(error, DomainError::Validation { field, .. } if field == "schema"),
            "{error}"
        );
    }

    #[test]
    fn backup_store_configuration_crosses_the_wire() {
        let store = backup_store_from_proto(&v1::BackupStore {
            schema: "s3".to_owned(),
            configuration: [("bucket".to_owned(), "backups".to_owned())]
                .into_iter()
                .collect(),
            location: "server-1/backup-1.tar.gz".to_owned(),
        })
        .expect("a valid store");

        assert_eq!(store.schema(), "s3");
        assert_eq!(store.configuration()["bucket"], "backups");
        assert_eq!(store.location(), "server-1/backup-1.tar.gz");
    }

    #[test]
    fn a_reported_unavailable_failure_carries_only_the_provider_detail() {
        let error = DomainError::unavailable("the operation ended as Failure: boom".to_owned());

        assert_eq!(
            failure_message(&error),
            "the operation ended as Failure: boom"
        );
    }

    #[test]
    fn other_failures_keep_their_domain_message() {
        let error = DomainError::conflict("the instance is locked".to_owned());

        assert_eq!(failure_message(&error), "the instance is locked");
    }

    #[test]
    fn instance_refs_require_a_known_kind_and_a_nonblank_id() {
        let reference = instance_ref_from_proto(&v1::InstanceRef {
            kind: v1::InstanceKind::Vm as i32,
            provider_id: "leaf-1".to_owned(),
        })
        .expect("a valid reference");
        assert_eq!(reference.kind(), InstanceKind::Vm);
        assert_eq!(reference.id().as_str(), "leaf-1");

        let unspecified = instance_ref_from_proto(&v1::InstanceRef {
            kind: v1::InstanceKind::Unspecified as i32,
            provider_id: "leaf-1".to_owned(),
        })
        .expect_err("the kind is required");
        assert!(
            matches!(unspecified, DomainError::Validation { field, .. } if field == "kind"),
            "{unspecified}"
        );

        let unknown = instance_ref_from_proto(&v1::InstanceRef {
            kind: 99,
            provider_id: "leaf-1".to_owned(),
        })
        .expect_err("the kind must be known");
        assert!(
            matches!(unknown, DomainError::Validation { field, .. } if field == "kind"),
            "{unknown}"
        );

        let blank = instance_ref_from_proto(&v1::InstanceRef {
            kind: v1::InstanceKind::Vm as i32,
            provider_id: "  ".to_owned(),
        })
        .expect_err("the provider id is required");
        assert!(
            matches!(blank, DomainError::Validation { field, .. } if field == "id"),
            "{blank}"
        );
    }

    #[test]
    fn every_domain_error_variant_maps_to_its_status_code() {
        let cases = [
            (
                DomainError::validation("field", "reason"),
                tonic::Code::InvalidArgument,
            ),
            (DomainError::not_found("server"), tonic::Code::NotFound),
            (
                DomainError::conflict("busy"),
                tonic::Code::FailedPrecondition,
            ),
            (
                DomainError::not_acceptable("cannot resize"),
                tonic::Code::FailedPrecondition,
            ),
            (DomainError::Forbidden, tonic::Code::PermissionDenied),
            (DomainError::unavailable("incus"), tonic::Code::Unavailable),
            (
                DomainError::unsupported("live migrate"),
                tonic::Code::Unimplemented,
            ),
            (
                DomainError::rate_limited(30),
                tonic::Code::ResourceExhausted,
            ),
            (
                DomainError::TooManyRequests("slow down".to_owned()),
                tonic::Code::ResourceExhausted,
            ),
        ];

        for (error, code) in cases {
            assert_eq!(status_from_error(&error).code(), code, "{error}");
        }
    }

    #[test]
    fn capability_snapshot_entries_map_scope_operation_state_and_reason() {
        let mut registry = agent_core::ProviderRegistry::new();
        registry
            .register_with_capabilities(std::sync::Arc::new(agent_core::MockProvider::every_kind()))
            .expect("a free kind");
        let overlay = agent_core::ReadinessOverlay::new().mark(
            agent_core::CapabilityScope::Instance(InstanceKind::Vm),
            agent_core::CapabilityOperation::InstanceCreate,
            "KVM is not available",
        );
        let runtime = agent_core::NodeRuntime::new(std::sync::Arc::new(registry))
            .with_readiness(std::sync::Arc::new(overlay));
        let snapshot = runtime.capabilities();
        let wire = capability_snapshot_to_proto(&snapshot);

        assert_eq!(wire.entries.len(), snapshot.len());
        let expected: Vec<(&str, &str)> = snapshot
            .iter()
            .map(|((scope, operation), _)| (scope.as_str(), operation.as_str()))
            .collect();
        let actual: Vec<(&str, &str)> = wire
            .entries
            .iter()
            .map(|entry| (entry.scope.as_str(), entry.operation.as_str()))
            .collect();
        assert_eq!(actual, expected);

        let vm_create = wire
            .entries
            .iter()
            .find(|entry| entry.scope == "vm" && entry.operation == "instance_create")
            .expect("the VM create entry");
        assert_eq!(vm_create.state, v1::CapabilityState::Unavailable as i32);
        assert_eq!(vm_create.reason, "KVM is not available");
        let container_create = wire
            .entries
            .iter()
            .find(|entry| entry.scope == "container" && entry.operation == "instance_create")
            .expect("the container create entry");
        assert_eq!(container_create.state, v1::CapabilityState::Ready as i32);
        assert_eq!(container_create.reason, "");
    }
}
