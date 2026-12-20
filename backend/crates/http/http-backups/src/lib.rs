//! `/backups`: destinations, plans, records, hosts, rotation, restore,
//! download, history, and panel database backups.

use std::collections::BTreeMap;
use std::str::FromStr;

use app_backups::{
    BackupActor, BackupCompletionReport, BackupHostChanges, NewBackupPlan, NewBackupServer,
    NewHostedBackup,
};
use axum::extract::{FromRequestParts, Path, Query, State};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get as route_get, post as route_post};
use axum::{Json, Router};
use domain_access::Permission;
use domain_backups::{
    Backup, BackupCredentials, BackupHistoryEntry, BackupHost, BackupHostId, BackupId, BackupPlan,
    BackupPlanId, BackupPriority, BackupScheme, BackupServer, BackupServerId, BackupServerKind,
    BackupSettings, BackupStatus, BackupThrottle, BackupType, ConnectivityResult,
    PanelDatabaseBackup, RestoreId, RestoreRecord, RestoreStatus,
};
use domain_nodes::{NODE_CREDENTIAL_PREFIX, NODE_READ_SCOPE};
use domain_servers::{FeatureLimits, Server, ServerConfiguration, ServerKind, ServerSpec};
use http_core::{
    Actor, ApiError, AppState, CurrentUser, Page, SearchPageQuery, SortDirection, resolve_actor,
    resolve_sort, sort_strings, text_filter, text_matches,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

/// One backup destination as the API renders it. Credentials are never
/// returned.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DestinationView {
    /// The destination id.
    pub id: String,
    /// The display name.
    pub name: String,
    /// The storage kind.
    pub kind: String,
    /// The bucket for object storage.
    pub bucket: String,
    /// The directory or prefix.
    pub directory: String,
    /// Whether credentials are stored.
    pub has_credentials: bool,
    /// Allowed node ids.
    pub nodes: Vec<String>,
    /// The remote host the destination answers on, when any.
    pub endpoint: Option<String>,
}

/// What an administrator posts to register a destination.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateDestination {
    /// The display name.
    pub name: String,
    /// The storage kind.
    pub kind: String,
    /// The bucket for object storage.
    #[serde(default)]
    pub bucket: String,
    /// The directory or prefix.
    pub directory: String,
    /// Plaintext credentials, encrypted before storage.
    pub credentials: Option<String>,
    /// Allowed node ids.
    #[serde(default)]
    pub nodes: Vec<String>,
    /// The remote host the destination answers on, when any.
    #[serde(default)]
    pub endpoint: Option<String>,
}

/// The connectivity test result.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ConnectivityView {
    /// Whether the destination answered.
    pub reachable: bool,
    /// Why it failed, when it did.
    pub reason: Option<String>,
}

/// One backup plan as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BackupPlanView {
    /// The plan id.
    pub id: String,
    /// The plan name.
    pub name: String,
    /// The backup type.
    pub backup_type: String,
    /// The backup scheme.
    pub scheme: String,
    /// The cron schedule.
    pub frequency_cron: String,
    /// The run time.
    pub run_time: String,
    /// The rotation count.
    pub rotation: u32,
    /// How many chains the chain rotation keeps, when set.
    pub chain_rotation: Option<u32>,
    /// How many incremental members each chain keeps, when set.
    pub incremental_rotation: Option<u32>,
    /// Whether archives are compressed.
    pub compression: bool,
    /// The process priority for backup work.
    pub process_priority: String,
    /// The I/O priority for backup work.
    pub io_priority: String,
    /// The I/O speed limit in KiB per second; zero is unlimited.
    pub io_speed_limit: u32,
    /// The destination id, when set.
    pub target: Option<String>,
    /// The backup host id, when set.
    pub host_id: Option<String>,
    /// The maximum number of backups, when limited.
    pub backup_limit: Option<u32>,
    /// The maximum number of restores, when limited.
    pub restore_limit: Option<u32>,
}

/// What an administrator posts to create a plan.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateBackupPlan {
    /// The plan name.
    pub name: String,
    /// The backup type: `full`, `differential`, `incremental`, or
    /// `backuply_chain`.
    pub backup_type: String,
    /// The backup scheme: `always_full`,
    /// `weekly_full_daily_incremental`,
    /// `monthly_full_weekly_differential_daily_incremental`, or
    /// `custom_cron`.
    #[serde(alias = "backup_scheme")]
    pub scheme: String,
    /// The cron schedule.
    pub frequency_cron: String,
    /// The run time.
    pub run_time: String,
    /// The rotation count.
    pub rotation: u32,
    /// How many chains the chain rotation keeps, when set.
    #[serde(default)]
    pub chain_rotation: Option<u32>,
    /// How many incremental members each chain keeps, when set.
    #[serde(default)]
    pub incremental_rotation: Option<u32>,
    /// Whether archives are compressed.
    #[serde(default)]
    pub compression: bool,
    /// The process priority: `low`, `normal`, or `high`.
    #[serde(default)]
    pub process_priority: Option<String>,
    /// The I/O priority: `low`, `normal`, or `high`.
    #[serde(default)]
    pub io_priority: Option<String>,
    /// The I/O speed limit in KiB per second; zero is unlimited.
    #[serde(default)]
    pub io_speed_limit: u32,
    /// The destination id, when targeting a legacy destination.
    #[serde(default)]
    pub target: Option<String>,
    /// The backup host id, when targeting a backup host.
    #[serde(default, alias = "backup_host_id")]
    pub host_id: Option<String>,
    /// The maximum number of backups, when limited.
    pub backup_limit: Option<u32>,
    /// The maximum number of restores, when limited.
    pub restore_limit: Option<u32>,
}

/// One backup record as the API renders it.
#[expect(
    clippy::struct_excessive_bools,
    reason = "the API renders each independent backup flag separately"
)]
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BackupView {
    /// The backup id.
    pub id: String,
    /// The server id.
    pub server_id: String,
    /// The server name, kept after deletion.
    pub server_name: Option<String>,
    /// The plan id, when scheduled.
    pub plan_id: Option<String>,
    /// The legacy destination id, when any.
    pub destination_id: Option<String>,
    /// The backup host id, when hosted.
    pub host_id: Option<String>,
    /// The backup type.
    pub backup_type: String,
    /// The display name.
    pub name: String,
    /// The status.
    pub status: String,
    /// The archive path once stored.
    pub archive_path: Option<String>,
    /// The archive size in bytes.
    pub size_bytes: u64,
    /// The archive checksum, once reported.
    pub checksum: Option<String>,
    /// When the node reported completion.
    pub completed_at: Option<String>,
    /// Whether rotation must leave it alone.
    pub locked: bool,
    /// Whether the backup survived its server's deletion.
    pub orphaned: bool,
    /// Whether a schedule created it.
    pub scheduled: bool,
    /// Files and patterns left out of the archive.
    pub ignored_files: Vec<String>,
    /// Whether the archive includes the server configuration.
    pub include_configuration: bool,
    /// When it was created.
    pub created_at: String,
}

/// One entry in the master backup history.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct HistoryView {
    /// The server name.
    pub server_name: String,
    /// The backup record.
    pub backup: BackupView,
}

/// What a caller posts to create a manual backup.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateBackup {
    /// The server id.
    pub server_id: String,
    /// The destination id.
    pub destination_id: String,
    /// The optional plan id.
    pub plan_id: Option<String>,
    /// The backup type.
    pub backup_type: String,
}

/// What a caller posts to complete a backup.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CompleteBackup {
    /// The archive path.
    pub archive_path: String,
    /// The archive size in bytes.
    pub size_bytes: u64,
    /// The archive checksum, when reported.
    #[serde(default)]
    pub checksum: Option<String>,
    /// The completion instant, RFC 3339, when reported.
    #[serde(default)]
    pub completed_at: Option<String>,
}

/// One backup host as the API renders it.
///
/// The configuration is present only for a caller with update permission, and
/// secret keys are always omitted.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BackupHostView {
    /// The host id.
    pub id: String,
    /// The display name.
    pub name: String,
    /// The storage schema.
    pub schema: String,
    /// The visible configuration, when the caller may update hosts.
    pub configuration: Option<BTreeMap<String, String>>,
    /// The associated node ids.
    pub nodes: Vec<String>,
    /// Whether the host is global.
    pub global: bool,
}

/// One backup host storage schema an administrator may select.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BackupHostSchemaView {
    /// The wire schema name.
    pub name: String,
    /// The human label shown in the host form.
    pub label: String,
    /// Whether the schema is built into the panel.
    pub builtin: bool,
}

/// What an administrator posts to register a backup host.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateBackupHost {
    /// The display name.
    pub name: String,
    /// The storage schema: `node_local`, `s3`, or an extension schema.
    pub schema: String,
    /// The plaintext configuration, encrypted before storage.
    #[serde(default)]
    pub configuration: BTreeMap<String, String>,
    /// Associated node ids; empty makes the host global.
    #[serde(default)]
    pub nodes: Vec<String>,
}

/// What an administrator changes on a backup host.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct UpdateBackupHost {
    /// A new display name.
    pub name: Option<String>,
    /// A new storage schema.
    pub schema: Option<String>,
    /// A replacement configuration.
    pub configuration: Option<BTreeMap<String, String>>,
    /// Replacement node associations.
    pub nodes: Option<Vec<String>>,
}

/// The backup throttle as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BackupThrottleView {
    /// Creations allowed in the period.
    pub limit: u32,
    /// The period length, in seconds.
    pub period_seconds: u64,
}

/// The backup selection, throttle, and pruning settings.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BackupSettingsView {
    /// Whether a node without an associated host may use a global host.
    pub random_host_selection: bool,
    /// The creation throttle, when configured.
    pub throttle: Option<BackupThrottleView>,
    /// How long an in-progress backup may run before it is pruned, in seconds.
    pub prune_age_seconds: u64,
}

/// What an administrator posts to save the backup settings.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SaveBackupSettings {
    /// Whether a node without an associated host may use a global host.
    #[serde(default)]
    pub random_host_selection: bool,
    /// Creations allowed in the period; zero disables the throttle.
    #[serde(default)]
    pub throttle_limit: u32,
    /// The period length, in seconds.
    #[serde(default)]
    pub throttle_period_seconds: u64,
    /// How long an in-progress backup may run before it is pruned, in seconds.
    #[serde(default)]
    pub prune_age_seconds: Option<u64>,
}

/// What a caller posts to request a hosted backup of a server.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateHostedBackup {
    /// The display name.
    pub name: String,
    /// Files and patterns to leave out of the archive.
    #[serde(default)]
    pub ignored_files: Vec<String>,
    /// Whether the backup starts locked.
    #[serde(default)]
    pub lock: bool,
    /// Whether the archive includes the server configuration.
    #[serde(default)]
    pub include_configuration: bool,
}

/// What a caller changes on a backup record.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct UpdateBackup {
    /// A new display name.
    pub name: Option<String>,
    /// Lock or unlock the backup.
    pub locked: Option<bool>,
}

/// What a caller posts to restore a hosted backup.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct RestoreHostedBackup {
    /// Whether to remove existing files before extracting.
    #[serde(default)]
    pub truncate: bool,
}

/// What an administrator posts to restore a server from a public URL.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct RestoreFromUrl {
    /// The public archive URL.
    pub url: String,
    /// Whether to remove existing files before extracting.
    #[serde(default)]
    pub truncate: bool,
}

/// What an administrator posts to restore a server from an S3 object key.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct RestoreFromS3Key {
    /// The backup host holding the object.
    pub host_id: String,
    /// The object key inside the host's bucket.
    pub key: String,
    /// Whether to remove existing files before extracting.
    #[serde(default)]
    pub truncate: bool,
}

/// The feature quotas in an exported server configuration.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct FeatureLimitsView {
    /// Maximum databases.
    pub databases: u32,
    /// Maximum allocations.
    pub allocations: u32,
    /// Maximum backups.
    pub backups: u32,
}

/// One exported server configuration document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ServerConfigurationView {
    /// The server name.
    pub name: String,
    /// `vm`, `container` or `game`.
    pub kind: String,
    /// Virtual CPU cores.
    pub cores: u32,
    /// Memory, in megabytes.
    pub memory_mb: u64,
    /// Disk, in gigabytes.
    pub disk_gb: u64,
    /// The image the server runs.
    pub image: String,
    /// The selected startup command, when any.
    #[serde(default)]
    pub startup: Option<String>,
    /// The egg the server uses, when any.
    #[serde(default)]
    pub egg_id: Option<String>,
    /// The egg variable values.
    #[serde(default)]
    pub egg_variables: BTreeMap<String, String>,
    /// The feature quotas.
    #[serde(default)]
    pub feature_limits: FeatureLimitsView,
}

/// What an administrator posts to create a server from a configuration.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateServerFromConfiguration {
    /// The node to place the server on.
    pub node_id: String,
    /// A name overriding the configuration's name, when given.
    #[serde(default)]
    pub name: Option<String>,
    /// The exported configuration document.
    pub configuration: ServerConfigurationView,
}

/// What an administrator posts to create a server from a backup.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateServerFromBackup {
    /// The node to place the server on.
    pub node_id: String,
    /// A name overriding the backup configuration's name, when given.
    #[serde(default)]
    pub name: Option<String>,
}

/// A server created from a configuration or backup.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CreatedServerView {
    /// The new server id.
    pub id: String,
    /// The operator-facing name.
    pub name: String,
    /// `vm`, `container` or `game`.
    pub kind: String,
    /// Virtual CPU cores.
    pub cores: u32,
    /// Memory, in megabytes.
    pub memory_mb: u64,
    /// Disk, in gigabytes.
    pub disk_gb: u64,
    /// The image the server runs.
    pub image: String,
    /// The selected startup command, when any.
    pub startup: Option<String>,
    /// The provisioning status.
    pub status: String,
}

/// One restore lifecycle record as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RestoreView {
    /// The restore id.
    pub id: String,
    /// The server being restored.
    pub server_id: String,
    /// The backup being restored, when any.
    pub backup_id: Option<String>,
    /// The backup host, when hosted.
    pub host_id: Option<String>,
    /// The archive location, when known.
    pub archive: Option<String>,
    /// The public archive URL, when the restore downloads from a URL.
    pub source_url: Option<String>,
    /// Whether existing files are removed first.
    pub truncate: bool,
    /// `pending`, `running`, `completed` or `failed`.
    pub status: String,
    /// The failure reason, when failed.
    pub error: Option<String>,
    /// When the restore was accepted.
    pub created_at: String,
    /// When the node started restoring.
    pub started_at: Option<String>,
    /// When the restore finished.
    pub completed_at: Option<String>,
}

/// A short-lived signed download URL and its expiry.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BackupDownloadView {
    /// The URL that downloads the archive without a session.
    pub url: String,
    /// The expiry instant, RFC 3339.
    pub expires_at: String,
}

/// What a caller posts to fail a backup.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct FailBackup {
    /// The failure reason.
    pub reason: String,
}

/// One panel database backup as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PanelBackupView {
    /// The archive location.
    pub location: String,
    /// The archive size in bytes.
    pub size_bytes: u64,
    /// When it was taken.
    pub created_at: String,
}

/// What an administrator posts to record a panel database backup.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct RecordPanelBackup {
    /// The archive location.
    pub location: String,
    /// The archive size in bytes.
    pub size_bytes: u64,
}

/// The filters, sort, and page of backup lists.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct BackupListQuery {
    /// Only backups whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Only backups in this status.
    pub status: Option<String>,
    /// Sort key: `created_at`, `name`, `status`, `size_bytes`, or `id`; defaults to `created_at`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the backup's label fields.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of panel database backups.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PanelBackupQuery {
    /// Only backups whose location contains this text, ignoring case.
    pub location: Option<String>,
    /// Sort key: `created_at`, `location`, or `size_bytes`; defaults to `created_at`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the archive location.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of backup host schemas.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct BackupSchemaQuery {
    /// Only schemas whose name or label contains this text, ignoring case.
    pub name: Option<String>,
    /// Sort key: `name` or `label`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the schema name or label.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of restore lifecycle records.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RestoreListQuery {
    /// Only restores whose status contains this text, ignoring case.
    pub status: Option<String>,
    /// Sort key: `created_at`, `status`, or `id`; defaults to `created_at`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the restore's status.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of backup destinations.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct DestinationListQuery {
    /// Only destinations whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Only destinations of this storage kind.
    pub kind: Option<String>,
    /// Sort key: `name`, `kind`, or `id`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the destination's label fields.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of backup plans.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PlanListQuery {
    /// Only plans whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Only plans of this backup type.
    pub backup_type: Option<String>,
    /// Sort key: `name`, `backup_type`, `scheme`, or `id`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the plan's label fields.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of backup hosts.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct BackupHostListQuery {
    /// Only hosts whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Only hosts using this storage schema.
    pub schema: Option<String>,
    /// Sort key: `name`, `schema`, or `id`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the host's label fields.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// The filters, sort, and page of the master backup history.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct HistoryListQuery {
    /// Only entries whose server name contains this text, ignoring case.
    pub server_name: Option<String>,
    /// Only entries whose backup name contains this text, ignoring case.
    pub name: Option<String>,
    /// Only entries whose backup status contains this text, ignoring case.
    pub status: Option<String>,
    /// Sort key: `created_at`, `server_name`, `name`, `status`, or `id`; defaults to `created_at`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the entry's label fields.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// `GET /backups/servers`: every backup destination.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/backups/servers",
    operation_id = "listBackupDestinations",
    params(DestinationListQuery),
    responses((status = 200, body = http_core::PageOf<DestinationView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_destinations(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<DestinationListQuery>,
) -> Result<Json<Page<DestinationView>>, ApiError> {
    actor.require(Permission::BackupList)?;
    let name = text_filter(query.name.as_deref());
    let kind = text_filter(query.kind.as_deref());
    let sort = resolve_sort(query.sort.as_deref(), "name", &["name", "kind", "id"])?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let destinations = state
        .backups
        .list_destinations()
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<DestinationView> = destinations
        .iter()
        .map(destination_view)
        .filter(|view| text_matches(&view.name, name.as_deref()))
        .filter(|view| text_matches(&view.kind, kind.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "kind" => view.kind.clone(),
        "id" => view.id.clone(),
        _ => view.name.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {} {}", view.name, view.bucket, view.directory)
    })))
}

/// `POST /backups/servers`: register a backup destination.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for invalid fields.
#[utoipa::path(
    post,
    path = "/api/v1/backups/servers",
    operation_id = "createBackupDestination",
    request_body = CreateDestination,
    responses((status = 201, body = DestinationView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn create_destination(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreateDestination>,
) -> Result<(StatusCode, Json<DestinationView>), ApiError> {
    actor.require(Permission::BackupCreate)?;
    let kind = BackupServerKind::from_str(&request.kind).map_err(ApiError::from)?;
    let credentials = request
        .credentials
        .map(|plaintext| {
            if plaintext.trim().is_empty() {
                return Err(ApiError::from(DomainError::validation(
                    "credentials",
                    "blank",
                )));
            }
            let ciphertext = state.cipher.encrypt(&plaintext).map_err(ApiError::from)?;
            BackupCredentials::new(ciphertext).map_err(ApiError::from)
        })
        .transpose()?;
    let nodes = request
        .nodes
        .iter()
        .map(|text| {
            text.parse::<NodeId>()
                .map_err(|_| ApiError::bad_request("malformed node id"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let destination = state
        .backups
        .create_destination(
            actor.user_id,
            actor.token_id,
            NewBackupServer {
                name: request.name,
                kind,
                bucket: request.bucket,
                directory: request.directory,
                endpoint: request.endpoint,
                credentials,
                nodes,
            },
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(destination_view(&destination))))
}

/// `DELETE /backups/servers/{id}`: delete a destination.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown destination.
#[utoipa::path(
    delete,
    path = "/api/v1/backups/servers/{id}",
    operation_id = "deleteBackupDestination",
    params(("id" = String, description = "The destination id")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn delete_destination(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::BackupDelete)?;
    let id: BackupServerId = id.parse().map_err(ApiError::from)?;
    state
        .backups
        .delete_destination(actor.user_id, actor.token_id, id)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /backups/servers/{id}/test`: test connectivity.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown destination.
#[utoipa::path(
    post,
    path = "/api/v1/backups/servers/{id}/test",
    operation_id = "testBackupDestination",
    params(("id" = String, description = "The destination id")),
    responses((status = 200, body = ConnectivityView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn test_destination(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ConnectivityView>, ApiError> {
    actor.require(Permission::BackupView)?;
    let id: BackupServerId = id.parse().map_err(ApiError::from)?;
    let result = state
        .backups
        .test_destination(id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(match result {
        ConnectivityResult::Reachable => ConnectivityView {
            reachable: true,
            reason: None,
        },
        ConnectivityResult::Failed(reason) => ConnectivityView {
            reachable: false,
            reason: Some(reason),
        },
    }))
}

/// `GET /backups/plans`: every backup plan.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/backups/plans",
    operation_id = "listBackupPlans",
    params(PlanListQuery),
    responses((status = 200, body = http_core::PageOf<BackupPlanView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_plans(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<PlanListQuery>,
) -> Result<Json<Page<BackupPlanView>>, ApiError> {
    actor.require(Permission::BackupList)?;
    let name = text_filter(query.name.as_deref());
    let backup_type = text_filter(query.backup_type.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "name",
        &["name", "backup_type", "scheme", "id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let plans = state.backups.list_plans().await.map_err(ApiError::from)?;
    let mut views: Vec<BackupPlanView> = plans
        .iter()
        .map(plan_view)
        .filter(|view| text_matches(&view.name, name.as_deref()))
        .filter(|view| text_matches(&view.backup_type, backup_type.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "backup_type" => view.backup_type.clone(),
        "scheme" => view.scheme.clone(),
        "id" => view.id.clone(),
        _ => view.name.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(
        search.filter_and_paginate(views, |view| view.name.clone()),
    ))
}

/// `POST /backups/plans`: create a backup plan.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown destination,
/// and `422` for invalid fields.
#[utoipa::path(
    post,
    path = "/api/v1/backups/plans",
    operation_id = "createBackupPlan",
    request_body = CreateBackupPlan,
    responses((status = 201, body = BackupPlanView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn create_plan(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreateBackupPlan>,
) -> Result<(StatusCode, Json<BackupPlanView>), ApiError> {
    actor.require(Permission::BackupCreate)?;
    let backup_type = parse_type(&request.backup_type)?;
    let scheme = BackupScheme::from_str(&request.scheme).map_err(ApiError::from)?;
    let process_priority = parse_priority(request.process_priority.as_deref())?;
    let io_priority = parse_priority(request.io_priority.as_deref())?;
    let target = request
        .target
        .map(|text| text.parse::<BackupServerId>())
        .transpose()
        .map_err(ApiError::from)?;
    let host_id = request
        .host_id
        .map(|text| text.parse::<BackupHostId>())
        .transpose()
        .map_err(ApiError::from)?;
    let plan = state
        .backups
        .create_plan(
            actor.user_id,
            actor.token_id,
            NewBackupPlan {
                name: request.name,
                backup_type,
                scheme,
                frequency_cron: request.frequency_cron,
                run_time: request.run_time,
                rotation: request.rotation,
                chain_rotation: request.chain_rotation,
                incremental_rotation: request.incremental_rotation,
                compression: request.compression,
                process_priority,
                io_priority,
                io_speed_limit: request.io_speed_limit,
                target,
                host_id,
                backup_limit: request.backup_limit,
                restore_limit: request.restore_limit,
            },
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(plan_view(&plan))))
}

/// `DELETE /backups/plans/{id}`: delete a plan.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown plan.
#[utoipa::path(
    delete,
    path = "/api/v1/backups/plans/{id}",
    operation_id = "deleteBackupPlan",
    params(("id" = String, description = "The plan id")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn delete_plan(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::BackupDelete)?;
    let id: BackupPlanId = id.parse().map_err(ApiError::from)?;
    state
        .backups
        .delete_plan(actor.user_id, actor.token_id, id)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /backups`: create a manual backup of a server.
///
/// # Errors
///
/// Returns `404` for an invisible server or unknown destination and `409` when
/// the destination is not allowed for the server's node.
#[utoipa::path(
    post,
    path = "/api/v1/backups",
    operation_id = "createBackup",
    request_body = CreateBackup,
    responses((status = 201, body = BackupView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn create_backup(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreateBackup>,
) -> Result<(StatusCode, Json<BackupView>), ApiError> {
    let server: ServerId = request
        .server_id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))?;
    let _ = state
        .servers
        .get(
            server_actor(&state, actor.user_id, actor.is_admin(), actor.token_id).await?,
            server,
        )
        .await
        .map_err(ApiError::from)?;
    let settings = state.settings.current_panel_settings();
    let throttle_limit = settings.backup_throttle_limit();
    if throttle_limit > 0 {
        let period_minutes = i64::from(settings.backup_throttle_period_minutes().max(1));
        let cutoff = state.clock.now() - jiff::SignedDuration::from_secs(period_minutes * 60);
        let recent = state
            .backups
            .server_history(server)
            .await
            .map_err(ApiError::from)?
            .into_iter()
            .filter(|backup| backup.created_at() >= cutoff)
            .count();
        if recent >= usize::try_from(throttle_limit).unwrap_or(usize::MAX) {
            return Err(ApiError::from(DomainError::rate_limited(
                u64::try_from(period_minutes * 60).unwrap_or(60),
            )));
        }
    }
    let destination: BackupServerId = request.destination_id.parse().map_err(ApiError::from)?;
    let plan = request
        .plan_id
        .map(|text| text.parse::<BackupPlanId>())
        .transpose()
        .map_err(ApiError::from)?;
    let backup_type = parse_type(&request.backup_type)?;
    let backup = state
        .backups
        .create_backup(
            server,
            destination,
            plan,
            backup_type,
            Some(actor.user_id),
            actor.token_id,
            state.clock.now(),
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(backup_view(&backup))))
}

/// Who reports a backup outcome: an administrator or the node daemon.
pub enum BackupCaller {
    /// An authenticated user session or API key.
    User(Box<Actor>),
    /// A node credential presented as a bearer token.
    NodeCredential(String),
}

impl BackupCaller {
    /// The audit context for a report from this caller.
    fn audit(&self) -> domain_audit::AuditContext {
        match self {
            Self::User(actor) => actor.audit(),
            Self::NodeCredential(_) => domain_audit::AuditContext::system("node", None),
        }
    }
}

impl FromRequestParts<AppState> for BackupCaller {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        if let Some(token) = parts
            .headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            && token.starts_with(NODE_CREDENTIAL_PREFIX)
        {
            return Ok(Self::NodeCredential(token.to_owned()));
        }
        Ok(Self::User(Box::new(resolve_actor(parts, state).await?)))
    }
}

/// Allow an administrator with backup update permission or the node that
/// hosts the backup's server.
async fn authorize_backup_report(
    state: &AppState,
    caller: &BackupCaller,
    record: &Backup,
) -> Result<(), ApiError> {
    match caller {
        BackupCaller::User(actor) => {
            actor.require(Permission::BackupUpdate)?;
            Ok(())
        }
        BackupCaller::NodeCredential(token) => {
            let server = state
                .servers
                .servers()
                .find_by_id(record.server_id())
                .await
                .map_err(ApiError::from)?
                .ok_or_else(|| ApiError::from(DomainError::not_found("server")))?;
            let grant = state
                .nodes
                .verify_credential(server.node_id(), token)
                .await
                .map_err(|error| match error {
                    DomainError::Forbidden => ApiError::unauthorized(),
                    other => ApiError::from(other),
                })?;
            if !grant.allows(NODE_READ_SCOPE) {
                return Err(ApiError::unauthorized());
            }
            Ok(())
        }
    }
}

/// `POST /backups/{id}/complete`: record a completed backup and rotate.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown backup.
#[utoipa::path(
    post,
    path = "/api/v1/backups/{id}/complete",
    operation_id = "completeBackup",
    request_body = CompleteBackup,
    params(("id" = String, description = "The backup id")),
    responses((status = 200, body = BackupView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn complete_backup(
    caller: BackupCaller,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<CompleteBackup>,
) -> Result<Json<BackupView>, ApiError> {
    let id: BackupId = id.parse().map_err(ApiError::from)?;
    let record = state
        .backups
        .backup_record(id)
        .await
        .map_err(ApiError::from)?;
    authorize_backup_report(&state, &caller, &record).await?;
    let backup = if record.host_id().is_some() {
        let completed_at = request
            .completed_at
            .as_deref()
            .map(str::parse::<jiff::Timestamp>)
            .transpose()
            .map_err(|error| {
                ApiError::from(DomainError::validation("completed_at", error.to_string()))
            })?;
        state
            .backups
            .report_completion(
                id,
                BackupCompletionReport {
                    success: true,
                    size_bytes: request.size_bytes,
                    checksum: request.checksum.unwrap_or_default(),
                    location: request.archive_path,
                    completed_at,
                    reason: None,
                },
            )
            .await
            .map_err(ApiError::from)?
    } else {
        state
            .backups
            .complete_backup(id, request.archive_path, request.size_bytes, caller.audit())
            .await
            .map_err(ApiError::from)?
    };
    Ok(Json(backup_view(&backup)))
}

/// `POST /backups/{id}/fail`: record a failed backup.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown backup.
#[utoipa::path(
    post,
    path = "/api/v1/backups/{id}/fail",
    operation_id = "failBackup",
    request_body = FailBackup,
    params(("id" = String, description = "The backup id")),
    responses((status = 200, body = BackupView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn fail_backup(
    caller: BackupCaller,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<FailBackup>,
) -> Result<Json<BackupView>, ApiError> {
    let id: BackupId = id.parse().map_err(ApiError::from)?;
    let record = state
        .backups
        .backup_record(id)
        .await
        .map_err(ApiError::from)?;
    authorize_backup_report(&state, &caller, &record).await?;
    let backup = if record.host_id().is_some() {
        state
            .backups
            .report_completion(
                id,
                BackupCompletionReport {
                    success: false,
                    size_bytes: 0,
                    checksum: String::new(),
                    location: String::new(),
                    completed_at: None,
                    reason: Some(request.reason),
                },
            )
            .await
            .map_err(ApiError::from)?
    } else {
        state
            .backups
            .fail_backup(id, request.reason, caller.audit())
            .await
            .map_err(ApiError::from)?
    };
    Ok(Json(backup_view(&backup)))
}

/// `POST /backups/{id}/restore`: restore a backup.
///
/// # Errors
///
/// Returns `404` for an unknown backup, `409` when it did not succeed, and
/// `429` when the server exceeds its backup restore allowance.
#[utoipa::path(
    post,
    path = "/api/v1/backups/{id}/restore",
    operation_id = "restoreBackup",
    params(("id" = String, description = "The backup id")),
    responses((status = 200, body = BackupView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 429, description = "rate limited"))
)]
pub async fn restore_backup(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> Result<Json<BackupView>, ApiError> {
    let id: BackupId = id.parse().map_err(ApiError::from)?;
    let record = state
        .backups
        .backup_record(id)
        .await
        .map_err(ApiError::from)?;
    let authorized = if record.host_id().is_some() {
        actor.is_admin()
            || state
                .server_access(actor.user_id, &actor.permissions, record.server_id())
                .await
                .is_ok_and(|(_, access)| {
                    access.allows(domain_access::ServerPermission::BackupRestore)
                })
    } else {
        match state
            .servers
            .servers()
            .find_by_id(record.server_id())
            .await
            .map_err(ApiError::from)?
        {
            Some(server) => {
                server.owner() == domain_servers::ServerOwner::User(actor.user_id)
                    || actor.allows(Permission::BackupUpdate)
            }
            None => false,
        }
    };
    state.check_rate_limit(
        http_core::RateLimitAction::BackupRestore,
        http_core::RateLimitSubject::Server(record.server_id()),
        actor.user_id,
        authorized,
    )?;
    if record.host_id().is_some() {
        let request: RestoreHostedBackup = if body.is_empty() {
            RestoreHostedBackup::default()
        } else {
            serde_json::from_slice(&body)
                .map_err(|_| ApiError::bad_request("malformed restore request"))?
        };
        let backup_actor = backup_actor_for(
            &state,
            actor.user_id,
            actor.is_admin(),
            actor.token_id,
            &actor.permissions,
            record.server_id(),
        )
        .await?;
        let backup = state
            .backups
            .restore_hosted_backup(&backup_actor, id, request.truncate)
            .await
            .map_err(ApiError::from)?;
        return Ok(Json(backup_view(&backup)));
    }
    let record = state
        .backups
        .ensure_restorable(id)
        .await
        .map_err(ApiError::from)?;
    // Only the owner or an administrator may restore; the server lookup
    // answers 404 for a stranger.
    let server = state
        .servers
        .get(
            server_actor(&state, actor.user_id, actor.is_admin(), actor.token_id).await?,
            record.server_id(),
        )
        .await
        .map_err(ApiError::from)?;
    if server.owner() != domain_servers::ServerOwner::User(actor.user_id) {
        actor.require(Permission::BackupUpdate)?;
    }
    let backup = state
        .backups
        .restore(id, actor.audit())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(backup_view(&backup)))
}

/// `POST /servers/{id}/backups/restore-url`: restore a server from a public
/// archive URL.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an invisible server,
/// `409` when the server cannot be restored, `422` for a malformed or
/// non-public URL, and `429` when the server exceeds its backup restore
/// allowance.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/backups/restore-url",
    operation_id = "restoreServerFromUrl",
    request_body = RestoreFromUrl,
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = RestoreView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "validation"), (status = 429, description = "rate limited"))
)]
pub async fn restore_server_from_url(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<RestoreFromUrl>,
) -> Result<Json<RestoreView>, ApiError> {
    let server_id: ServerId = id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))?;
    state.check_rate_limit(
        http_core::RateLimitAction::BackupRestore,
        http_core::RateLimitSubject::Server(server_id),
        user.id,
        user.is_admin,
    )?;
    let backup_actor = backup_actor_for(
        &state,
        user.id,
        user.is_admin,
        user.token_id,
        &user.permissions,
        server_id,
    )
    .await?;
    let record = state
        .backups
        .restore_from_url(&backup_actor, server_id, request.url, request.truncate)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(restore_view(&record)))
}

/// `POST /servers/{id}/backups/restore-s3`: restore a server from an S3 object
/// key on a configured host.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an invisible server or
/// host, `409` when the server cannot be restored, `422` for a blank key or a
/// host that is not an S3 host, and `429` when the server exceeds its backup
/// restore allowance.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/backups/restore-s3",
    operation_id = "restoreServerFromS3Key",
    request_body = RestoreFromS3Key,
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = RestoreView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "validation"), (status = 429, description = "rate limited"))
)]
pub async fn restore_server_from_s3_key(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<RestoreFromS3Key>,
) -> Result<Json<RestoreView>, ApiError> {
    let server_id: ServerId = id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))?;
    let host_id: BackupHostId = request
        .host_id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed host id"))?;
    state.check_rate_limit(
        http_core::RateLimitAction::BackupRestore,
        http_core::RateLimitSubject::Server(server_id),
        user.id,
        user.is_admin,
    )?;
    let backup_actor = backup_actor_for(
        &state,
        user.id,
        user.is_admin,
        user.token_id,
        &user.permissions,
        server_id,
    )
    .await?;
    let record = state
        .backups
        .restore_from_s3_key(
            &backup_actor,
            server_id,
            host_id,
            request.key,
            request.truncate,
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(restore_view(&record)))
}
/// `GET /backups/history`: the master backup history across servers.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/backups/history",
    operation_id = "listBackupHistory",
    params(HistoryListQuery),
    responses((status = 200, body = http_core::PageOf<HistoryView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn master_history(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<HistoryListQuery>,
) -> Result<Json<Page<HistoryView>>, ApiError> {
    actor.require(Permission::BackupList)?;
    let server_name = text_filter(query.server_name.as_deref());
    let name = text_filter(query.name.as_deref());
    let status = text_filter(query.status.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "created_at",
        &["created_at", "server_name", "name", "status", "id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let entries = state
        .backups
        .master_history()
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<HistoryView> = entries
        .iter()
        .map(history_view)
        .filter(|view| text_matches(&view.server_name, server_name.as_deref()))
        .filter(|view| text_matches(&view.backup.name, name.as_deref()))
        .filter(|view| text_matches(&view.backup.status, status.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "server_name" => view.server_name.clone(),
        "name" => view.backup.name.clone(),
        "status" => view.backup.status.clone(),
        "id" => view.backup.id.clone(),
        _ => view.backup.created_at.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!(
            "{} {} {}",
            view.server_name, view.backup.backup_type, view.backup.status
        )
    })))
}

/// `GET /servers/{id}/backups`: a server's backup history.
///
/// # Errors
///
/// Returns `404` for an invisible server.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/backups",
    operation_id = "listServerBackups",
    params(("id" = String, description = "The server id"), BackupListQuery),
    responses((status = 200, body = http_core::PageOf<BackupView>), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn server_history(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<BackupListQuery>,
) -> Result<Json<Page<BackupView>>, ApiError> {
    let server: ServerId = id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))?;
    let (_, access) = user.server_access(&state, server).await?;
    access
        .require(domain_access::ServerPermission::BackupRead)
        .map_err(ApiError::from)?;
    let backups = state
        .backups
        .server_history(server)
        .await
        .map_err(ApiError::from)?;
    let views: Vec<BackupView> = backups.iter().map(backup_view).collect();
    paged_backups(views, &query)
}

/// `GET /backups/panel`: every panel database backup.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/backups/panel",
    operation_id = "listPanelBackups",
    params(PanelBackupQuery),
    responses((status = 200, body = http_core::PageOf<PanelBackupView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn panel_backups(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<PanelBackupQuery>,
) -> Result<Json<Page<PanelBackupView>>, ApiError> {
    actor.require(Permission::BackupList)?;
    let filter = text_filter(query.location.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "created_at",
        &["created_at", "location", "size_bytes"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let backups = state
        .backups
        .panel_backups()
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<PanelBackupView> = backups
        .iter()
        .map(panel_view)
        .filter(|view| text_matches(&view.location, filter.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "location" => view.location.clone(),
        "size_bytes" => format!("{:020}", view.size_bytes),
        _ => view.created_at.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(
        search.filter_and_paginate(views, |view| view.location.clone()),
    ))
}

/// `POST /backups/panel`: record a panel database backup.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for a blank location.
#[utoipa::path(
    post,
    path = "/api/v1/backups/panel",
    operation_id = "recordPanelBackup",
    request_body = RecordPanelBackup,
    responses((status = 201, body = PanelBackupView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn record_panel_backup(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<RecordPanelBackup>,
) -> Result<(StatusCode, Json<PanelBackupView>), ApiError> {
    actor.require(Permission::BackupCreate)?;
    let record = state
        .backups
        .record_panel_backup(
            actor.user_id,
            actor.token_id,
            request.location,
            request.size_bytes,
            jiff::Timestamp::now(),
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(panel_view(&record))))
}

async fn host_actor_for(state: &AppState, actor: &Actor) -> Result<BackupActor, ApiError> {
    Ok(BackupActor {
        user_id: actor.user_id,
        is_admin: actor.is_admin(),
        allowed_nodes: state
            .access
            .allowed_node_ids(actor.user_id)
            .await
            .map_err(ApiError::from)?,
        server_access: None,
        access_token: actor.token_id,
    })
}

async fn backup_actor_for(
    state: &AppState,
    user_id: leaf_kernel::id::UserId,
    is_admin: bool,
    access_token: Option<leaf_kernel::id::ApiKeyId>,
    permissions: &domain_access::PermissionSet,
    server_id: ServerId,
) -> Result<BackupActor, ApiError> {
    let allowed_nodes = state
        .access
        .allowed_node_ids(user_id)
        .await
        .map_err(ApiError::from)?;
    let server_exists = state
        .servers
        .servers()
        .find_by_id(server_id)
        .await
        .map_err(ApiError::from)?
        .is_some();
    let server_access = if server_exists && !is_admin {
        Some(
            state
                .server_access(user_id, permissions, server_id)
                .await?
                .1,
        )
    } else {
        None
    };
    Ok(BackupActor {
        user_id,
        is_admin,
        allowed_nodes,
        server_access,
        access_token,
    })
}

fn parse_nodes(nodes: &[String]) -> Result<Vec<NodeId>, ApiError> {
    nodes
        .iter()
        .map(|text| {
            text.parse::<NodeId>()
                .map_err(|_| ApiError::bad_request("malformed node id"))
        })
        .collect()
}

fn host_view(
    state: &AppState,
    host: &BackupHost,
    reveal: bool,
) -> Result<BackupHostView, ApiError> {
    let configuration = if reveal {
        Some(
            state
                .backups
                .reveal_configuration(host)
                .map_err(ApiError::from)?,
        )
    } else {
        None
    };
    Ok(BackupHostView {
        id: host.id().to_string(),
        name: host.name().to_owned(),
        schema: host.schema().as_str().to_owned(),
        configuration,
        nodes: host.nodes().iter().map(ToString::to_string).collect(),
        global: host.is_global(),
    })
}

fn settings_view(settings: BackupSettings) -> BackupSettingsView {
    BackupSettingsView {
        random_host_selection: settings.random_host_selection(),
        throttle: settings.throttle().map(|throttle| BackupThrottleView {
            limit: throttle.limit(),
            period_seconds: throttle.period_seconds(),
        }),
        prune_age_seconds: settings.prune_age_seconds(),
    }
}

/// `GET /backup-hosts/schemas`: the storage schemas an administrator may
/// select, built-ins first and extension adapters after.
///
/// # Errors
///
/// Returns `403` without backup list permission.
#[utoipa::path(
    get,
    path = "/api/v1/backup-hosts/schemas",
    operation_id = "listBackupHostSchemas",
    params(BackupSchemaQuery),
    responses((status = 200, body = http_core::PageOf<BackupHostSchemaView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_host_schemas(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<BackupSchemaQuery>,
) -> Result<Json<Page<BackupHostSchemaView>>, ApiError> {
    actor.require(Permission::BackupList)?;
    let filter = text_filter(query.name.as_deref());
    let sort = resolve_sort(query.sort.as_deref(), "name", &["name", "label"])?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let mut schemas: Vec<BackupHostSchemaView> = state
        .backups
        .host_schemas()
        .into_iter()
        .map(|schema| BackupHostSchemaView {
            name: schema.name,
            label: schema.label,
            builtin: schema.builtin,
        })
        .filter(|view| {
            text_matches(&view.name, filter.as_deref())
                || text_matches(&view.label, filter.as_deref())
        })
        .collect();
    sort_strings(&mut schemas, direction, |view| match sort {
        "label" => view.label.clone(),
        _ => view.name.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(schemas, |view| {
        format!("{} {}", view.name, view.label)
    })))
}

/// `GET /backup-hosts`: every backup host the administrator may see.
///
/// # Errors
///
/// Returns `403` without backup list permission.
#[utoipa::path(
    get,
    path = "/api/v1/backup-hosts",
    operation_id = "listBackupHosts",
    params(BackupHostListQuery),
    responses((status = 200, body = http_core::PageOf<BackupHostView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_hosts(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<BackupHostListQuery>,
) -> Result<Json<Page<BackupHostView>>, ApiError> {
    actor.require(Permission::BackupList)?;
    let name = text_filter(query.name.as_deref());
    let schema = text_filter(query.schema.as_deref());
    let sort = resolve_sort(query.sort.as_deref(), "name", &["name", "schema", "id"])?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let backup_actor = host_actor_for(&state, &actor).await?;
    let hosts = state
        .backups
        .list_hosts(&backup_actor)
        .await
        .map_err(ApiError::from)?;
    let reveal = actor.allows(Permission::BackupUpdate);
    let mut views = Vec::with_capacity(hosts.len());
    for host in &hosts {
        views.push(host_view(&state, host, reveal)?);
    }
    views.retain(|view| text_matches(&view.name, name.as_deref()));
    views.retain(|view| text_matches(&view.schema, schema.as_deref()));
    sort_strings(&mut views, direction, |view| match sort {
        "schema" => view.schema.clone(),
        "id" => view.id.clone(),
        _ => view.name.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.name, view.schema)
    })))
}

/// `POST /backup-hosts`: register a backup host.
///
/// # Errors
///
/// Returns `403` without backup create permission, `422` for invalid fields,
/// and `403` when a node-restricted administrator names an inaccessible node.
#[utoipa::path(
    post,
    path = "/api/v1/backup-hosts",
    operation_id = "createBackupHost",
    request_body = CreateBackupHost,
    responses((status = 201, body = BackupHostView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn create_host(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<CreateBackupHost>,
) -> Result<(StatusCode, Json<BackupHostView>), ApiError> {
    actor.require(Permission::BackupCreate)?;
    let backup_actor = host_actor_for(&state, &actor).await?;
    let host = state
        .backups
        .create_host(
            &backup_actor,
            app_backups::NewBackupHost {
                name: request.name,
                schema: request.schema,
                configuration: request.configuration,
                nodes: parse_nodes(&request.nodes)?,
            },
        )
        .await
        .map_err(ApiError::from)?;
    let reveal = actor.allows(Permission::BackupUpdate);
    Ok((StatusCode::CREATED, Json(host_view(&state, &host, reveal)?)))
}

/// `GET /backup-hosts/{id}`: one backup host.
///
/// # Errors
///
/// Returns `403` without backup view permission and `404` for an unknown host.
#[utoipa::path(
    get,
    path = "/api/v1/backup-hosts/{id}",
    operation_id = "getBackupHost",
    params(("id" = String, description = "The host id")),
    responses((status = 200, body = BackupHostView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn get_host(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<BackupHostView>, ApiError> {
    actor.require(Permission::BackupView)?;
    let id: BackupHostId = id.parse().map_err(ApiError::from)?;
    let backup_actor = host_actor_for(&state, &actor).await?;
    let host = state
        .backups
        .host(&backup_actor, id)
        .await
        .map_err(ApiError::from)?;
    let reveal = actor.allows(Permission::BackupUpdate);
    Ok(Json(host_view(&state, &host, reveal)?))
}

/// `PATCH /backup-hosts/{id}`: change a backup host.
///
/// # Errors
///
/// Returns `403` without backup update permission, `404` for an unknown host,
/// and `422` for invalid fields.
#[utoipa::path(
    patch,
    path = "/api/v1/backup-hosts/{id}",
    operation_id = "updateBackupHost",
    request_body = UpdateBackupHost,
    params(("id" = String, description = "The host id")),
    responses((status = 200, body = BackupHostView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn update_host(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<UpdateBackupHost>,
) -> Result<Json<BackupHostView>, ApiError> {
    actor.require(Permission::BackupUpdate)?;
    let id: BackupHostId = id.parse().map_err(ApiError::from)?;
    let backup_actor = host_actor_for(&state, &actor).await?;
    let nodes = request.nodes.as_deref().map(parse_nodes).transpose()?;
    let host = state
        .backups
        .update_host(
            &backup_actor,
            id,
            BackupHostChanges {
                name: request.name,
                schema: request.schema,
                configuration: request.configuration,
                nodes,
            },
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(host_view(&state, &host, true)?))
}

/// `DELETE /backup-hosts/{id}`: delete a backup host.
///
/// # Errors
///
/// Returns `403` without backup delete permission and `404` for an unknown
/// host.
#[utoipa::path(
    delete,
    path = "/api/v1/backup-hosts/{id}",
    operation_id = "deleteBackupHost",
    params(("id" = String, description = "The host id")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn delete_host(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::BackupDelete)?;
    let id: BackupHostId = id.parse().map_err(ApiError::from)?;
    let backup_actor = host_actor_for(&state, &actor).await?;
    state
        .backups
        .delete_host(&backup_actor, id)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /backups/settings`: the backup selection and throttle settings.
///
/// # Errors
///
/// Returns `403` without backup list permission.
#[utoipa::path(
    get,
    path = "/api/v1/backups/settings",
    operation_id = "getBackupSettings",
    responses((status = 200, body = BackupSettingsView), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn get_backup_settings(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<BackupSettingsView>, ApiError> {
    actor.require(Permission::BackupList)?;
    let settings = state
        .backups
        .backup_settings()
        .await
        .map_err(ApiError::from)?;
    Ok(Json(settings_view(settings)))
}

/// `PUT /backups/settings`: save the backup selection and throttle settings.
///
/// # Errors
///
/// Returns `403` without backup update permission and `422` for an invalid
/// throttle.
#[utoipa::path(
    put,
    path = "/api/v1/backups/settings",
    operation_id = "saveBackupSettings",
    request_body = SaveBackupSettings,
    responses((status = 200, body = BackupSettingsView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn save_backup_settings(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<SaveBackupSettings>,
) -> Result<Json<BackupSettingsView>, ApiError> {
    actor.require(Permission::BackupUpdate)?;
    let throttle = if request.throttle_limit == 0 {
        None
    } else {
        Some(
            BackupThrottle::new(request.throttle_limit, request.throttle_period_seconds)
                .map_err(ApiError::from)?,
        )
    };
    let backup_actor = host_actor_for(&state, &actor).await?;
    let mut settings = BackupSettings::new(request.random_host_selection, throttle);
    if let Some(prune_age_seconds) = request.prune_age_seconds {
        settings
            .set_prune_age_seconds(prune_age_seconds)
            .map_err(ApiError::from)?;
    }
    let settings = state
        .backups
        .save_backup_settings(&backup_actor, settings)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(settings_view(settings)))
}

/// `POST /servers/{id}/backups`: request a backup through the node's host.
///
/// # Errors
///
/// Returns `404` for an invisible server, `403` without backup create
/// permission, `409` when the limit is reached, no host is available, or the
/// server has no instance, and `429` when the throttle refuses.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/backups",
    operation_id = "createServerBackup",
    request_body = CreateHostedBackup,
    params(("id" = String, description = "The server id")),
    responses((status = 201, body = BackupView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 429, description = "throttled"))
)]
pub async fn create_hosted_backup(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<CreateHostedBackup>,
) -> Result<(StatusCode, Json<BackupView>), ApiError> {
    let server: ServerId = id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))?;
    let backup_actor = backup_actor_for(
        &state,
        user.id,
        user.is_admin,
        user.token_id,
        &user.permissions,
        server,
    )
    .await?;
    let backup = state
        .backups
        .create_hosted_backup(
            &backup_actor,
            server,
            NewHostedBackup {
                name: request.name,
                ignored_files: request.ignored_files,
                lock: request.lock,
                include_configuration: request.include_configuration,
            },
            false,
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(backup_view(&backup))))
}

/// `GET /backups/{id}`: one backup record.
///
/// # Errors
///
/// Returns `404` for an invisible backup and `403` without backup read
/// permission.
#[utoipa::path(
    get,
    path = "/api/v1/backups/{id}",
    operation_id = "getBackup",
    params(("id" = String, description = "The backup id")),
    responses((status = 200, body = BackupView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn get_backup(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<BackupView>, ApiError> {
    let id: BackupId = id.parse().map_err(ApiError::from)?;
    let record = state
        .backups
        .backup_record(id)
        .await
        .map_err(ApiError::from)?;
    let backup_actor = backup_actor_for(
        &state,
        user.id,
        user.is_admin,
        user.token_id,
        &user.permissions,
        record.server_id(),
    )
    .await?;
    let backup = state
        .backups
        .backup(&backup_actor, id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(backup_view(&backup)))
}

/// `PATCH /backups/{id}`: rename, lock, or unlock a backup.
///
/// # Errors
///
/// Returns `404` for an invisible backup, `403` without backup delete
/// permission, and `422` for a blank name.
#[utoipa::path(
    patch,
    path = "/api/v1/backups/{id}",
    operation_id = "updateBackup",
    request_body = UpdateBackup,
    params(("id" = String, description = "The backup id")),
    responses((status = 200, body = BackupView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn update_backup(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<UpdateBackup>,
) -> Result<Json<BackupView>, ApiError> {
    let id: BackupId = id.parse().map_err(ApiError::from)?;
    let record = state
        .backups
        .backup_record(id)
        .await
        .map_err(ApiError::from)?;
    let backup_actor = backup_actor_for(
        &state,
        user.id,
        user.is_admin,
        user.token_id,
        &user.permissions,
        record.server_id(),
    )
    .await?;
    let mut backup = state
        .backups
        .backup(&backup_actor, id)
        .await
        .map_err(ApiError::from)?;
    if let Some(name) = request.name {
        backup = state
            .backups
            .rename_backup(&backup_actor, id, name)
            .await
            .map_err(ApiError::from)?;
    }
    if let Some(locked) = request.locked {
        backup = state
            .backups
            .set_backup_lock(&backup_actor, id, locked)
            .await
            .map_err(ApiError::from)?;
    }
    Ok(Json(backup_view(&backup)))
}

/// `DELETE /backups/{id}`: delete a backup and its archive.
///
/// # Errors
///
/// Returns `404` for an invisible backup, `403` without backup delete
/// permission, and `409` for a locked successful backup.
#[utoipa::path(
    delete,
    path = "/api/v1/backups/{id}",
    operation_id = "deleteBackup",
    params(("id" = String, description = "The backup id")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn delete_backup(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let id: BackupId = id.parse().map_err(ApiError::from)?;
    let record = state
        .backups
        .backup_record(id)
        .await
        .map_err(ApiError::from)?;
    let backup_actor = backup_actor_for(
        &state,
        user.id,
        user.is_admin,
        user.token_id,
        &user.permissions,
        record.server_id(),
    )
    .await?;
    state
        .backups
        .delete_backup(&backup_actor, id)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /backups/{id}/download`: mint a short-lived signed download URL.
///
/// # Errors
///
/// Returns `404` for an invisible backup, `403` without backup download
/// permission, and `409` when the backup has no archive.
#[utoipa::path(
    post,
    path = "/api/v1/backups/{id}/download",
    operation_id = "createBackupDownloadUrl",
    params(("id" = String, description = "The backup id")),
    responses((status = 200, body = BackupDownloadView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn download_backup(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<BackupDownloadView>, ApiError> {
    let id: BackupId = id.parse().map_err(ApiError::from)?;
    let record = state
        .backups
        .backup_record(id)
        .await
        .map_err(ApiError::from)?;
    let backup_actor = backup_actor_for(
        &state,
        user.id,
        user.is_admin,
        user.token_id,
        &user.permissions,
        record.server_id(),
    )
    .await?;
    let link = state
        .backups
        .download_link(&backup_actor, id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(BackupDownloadView {
        url: link.url,
        expires_at: link.expires_at.to_string(),
    }))
}

/// `GET /signed/backups/{token}`: download a backup archive through a signed
/// URL.
///
/// # Errors
///
/// Returns `403` for an expired, altered, or wrong-action token and `404` for
/// an unknown backup.
#[utoipa::path(
    get,
    path = "/api/v1/signed/backups/{token}",
    operation_id = "downloadSignedBackup",
    params(("token" = String, description = "The signed download token")),
    responses((status = 200, description = "The archive bytes"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn download_signed_backup(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<Response, ApiError> {
    let bytes = state
        .backups
        .download_archive(&token)
        .await
        .map_err(ApiError::from)?;
    Ok((
        [(axum::http::header::CONTENT_TYPE, "application/octet-stream")],
        bytes,
    )
        .into_response())
}

/// `GET /backups/orphaned`: backups kept after their server was deleted.
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(
    get,
    path = "/api/v1/backups/orphaned",
    operation_id = "listOrphanedBackups",
    params(BackupListQuery),
    responses((status = 200, body = http_core::PageOf<BackupView>), (status = 401, description = "no session"))
)]
pub async fn orphaned_backups(
    user: CurrentUser,
    State(state): State<AppState>,
    Query(query): Query<BackupListQuery>,
) -> Result<Json<Page<BackupView>>, ApiError> {
    let backup_actor = BackupActor {
        user_id: user.id,
        is_admin: user.is_admin,
        allowed_nodes: state
            .access
            .allowed_node_ids(user.id)
            .await
            .map_err(ApiError::from)?,
        server_access: None,
        access_token: user.token_id,
    };
    let backups = state
        .backups
        .orphaned_backups(&backup_actor)
        .await
        .map_err(ApiError::from)?;
    let views: Vec<BackupView> = backups.iter().map(backup_view).collect();
    paged_backups(views, &query)
}

/// `GET /servers/{id}/configuration`: export a server's configuration.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown server.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/configuration",
    operation_id = "exportServerConfiguration",
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = ServerConfigurationView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn export_server_configuration(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ServerConfigurationView>, ApiError> {
    let server: ServerId = id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))?;
    let backup_actor = backup_actor_for(
        &state,
        user.id,
        user.is_admin,
        user.token_id,
        &user.permissions,
        server,
    )
    .await?;
    let configuration = state
        .backups
        .export_configuration(&backup_actor, server)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(configuration_view(&configuration)))
}

/// `POST /servers/from-configuration`: create a server from an exported
/// configuration.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for an invalid document.
#[utoipa::path(
    post,
    path = "/api/v1/servers/from-configuration",
    operation_id = "createServerFromConfiguration",
    request_body = CreateServerFromConfiguration,
    responses((status = 202, body = CreatedServerView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn create_server_from_configuration(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(request): Json<CreateServerFromConfiguration>,
) -> Result<(StatusCode, Json<CreatedServerView>), ApiError> {
    let node_id: NodeId = request
        .node_id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed node id"))?;
    let actor = server_actor(&state, user.id, user.is_admin, user.token_id).await?;
    let configuration = configuration_from_view(request.configuration)?;
    let server = state
        .servers
        .create_from_configuration(
            actor,
            app_servers::NewServerFromConfiguration {
                node_id,
                name: request.name,
                configuration,
            },
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::ACCEPTED, Json(created_server_view(&server))))
}

/// `POST /backups/{id}/create-server`: create a server from a backup and
/// schedule its restore after install.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown backup, and
/// `409` when the backup cannot be restored or lacks its configuration.
#[utoipa::path(
    post,
    path = "/api/v1/backups/{id}/create-server",
    operation_id = "createServerFromBackup",
    request_body = CreateServerFromBackup,
    params(("id" = String, description = "The backup id")),
    responses((status = 202, body = CreatedServerView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn create_server_from_backup(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<CreateServerFromBackup>,
) -> Result<(StatusCode, Json<CreatedServerView>), ApiError> {
    let backup_id: BackupId = id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed backup id"))?;
    let node_id: NodeId = request
        .node_id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed node id"))?;
    let actor = server_actor(&state, user.id, user.is_admin, user.token_id).await?;
    let server = state
        .servers
        .create_from_backup(
            actor,
            app_servers::NewServerFromBackup {
                node_id,
                name: request.name,
                backup_id,
            },
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::ACCEPTED, Json(created_server_view(&server))))
}

/// `GET /servers/{id}/restores`: a server's restore lifecycle records.
///
/// # Errors
///
/// Returns `404` for an invisible server and propagates storage failures.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/restores",
    operation_id = "listServerRestores",
    params(("id" = String, description = "The server id"), RestoreListQuery),
    responses((status = 200, body = http_core::PageOf<RestoreView>), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn server_restores(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<RestoreListQuery>,
) -> Result<Json<Page<RestoreView>>, ApiError> {
    let server: ServerId = id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))?;
    let backup_actor = backup_actor_for(
        &state,
        user.id,
        user.is_admin,
        user.token_id,
        &user.permissions,
        server,
    )
    .await?;
    let filter = text_filter(query.status.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "created_at",
        &["created_at", "status", "id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let records = state
        .backups
        .restores(&backup_actor, server)
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<RestoreView> = records
        .iter()
        .map(restore_view)
        .filter(|view| text_matches(&view.status, filter.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "status" => view.status.clone(),
        "id" => view.id.clone(),
        _ => view.created_at.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(
        search.filter_and_paginate(views, |view| view.status.clone()),
    ))
}

fn paged_backups(
    mut views: Vec<BackupView>,
    query: &BackupListQuery,
) -> Result<Json<Page<BackupView>>, ApiError> {
    let filter = text_filter(query.name.as_deref());
    let status = text_filter(query.status.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "created_at",
        &["created_at", "name", "status", "size_bytes", "id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    views.retain(|view| text_matches(&view.name, filter.as_deref()));
    views.retain(|view| text_matches(&view.status, status.as_deref()));
    sort_strings(&mut views, direction, |view| match sort {
        "name" => view.name.clone(),
        "status" => view.status.clone(),
        "size_bytes" => format!("{:020}", view.size_bytes),
        "id" => view.id.clone(),
        _ => view.created_at.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {} {}", view.name, view.backup_type, view.status)
    })))
}

/// `GET /restores/{id}`: one restore lifecycle record.
///
/// # Errors
///
/// Returns `404` for an unknown or invisible restore.
#[utoipa::path(
    get,
    path = "/api/v1/restores/{id}",
    operation_id = "getRestore",
    params(("id" = String, description = "The restore id")),
    responses((status = 200, body = RestoreView), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn get_restore(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<RestoreView>, ApiError> {
    let restore_id: RestoreId = id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed restore id"))?;
    let backup_actor = BackupActor {
        user_id: user.id,
        is_admin: user.is_admin,
        allowed_nodes: state
            .access
            .allowed_node_ids(user.id)
            .await
            .map_err(ApiError::from)?,
        server_access: None,
        access_token: user.token_id,
    };
    let record = state
        .backups
        .restore_record(&backup_actor, restore_id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(restore_view(&record)))
}

async fn server_actor(
    state: &AppState,
    user_id: leaf_kernel::id::UserId,
    is_admin: bool,
    access_token: Option<leaf_kernel::id::ApiKeyId>,
) -> Result<app_servers::Actor, ApiError> {
    let organizations = state
        .organizations
        .memberships_of_user(user_id)
        .await
        .map_err(ApiError::from)?
        .into_iter()
        .map(|membership| (membership.organization_id(), membership.role()))
        .collect();
    Ok(app_servers::Actor {
        user_id,
        is_admin,
        organizations,
        allowed_nodes: state
            .access
            .allowed_node_ids(user_id)
            .await
            .map_err(ApiError::from)?,
        server_access: None,
        access_token,
        audit: domain_audit::AuditContext::user(user_id),
    })
}

fn parse_type(text: &str) -> Result<BackupType, ApiError> {
    match text {
        "full" => Ok(BackupType::Full),
        "differential" => Ok(BackupType::Differential),
        "incremental" => Ok(BackupType::Incremental),
        "backuply_chain" => Ok(BackupType::BackuplyChain),
        other => Err(DomainError::validation(
            "backup_type",
            format!("unknown backup type `{other}`"),
        )
        .into()),
    }
}

fn parse_priority(text: Option<&str>) -> Result<BackupPriority, ApiError> {
    text.map(BackupPriority::from_str)
        .transpose()
        .map_err(ApiError::from)
        .map(Option::unwrap_or_default)
}

fn destination_view(destination: &BackupServer) -> DestinationView {
    DestinationView {
        id: destination.id().to_string(),
        name: destination.name().to_owned(),
        kind: destination.kind().as_str().to_owned(),
        bucket: destination.bucket().to_owned(),
        directory: destination.directory().to_owned(),
        has_credentials: destination.has_credentials(),
        endpoint: destination.endpoint().map(str::to_owned),
        nodes: destination
            .nodes()
            .iter()
            .map(ToString::to_string)
            .collect(),
    }
}

fn plan_view(plan: &BackupPlan) -> BackupPlanView {
    BackupPlanView {
        id: plan.id().to_string(),
        name: plan.name().to_owned(),
        backup_type: plan.backup_type().as_str().to_owned(),
        scheme: plan.scheme().as_str().to_owned(),
        frequency_cron: plan.frequency_cron().to_owned(),
        run_time: plan.run_time().to_owned(),
        rotation: plan.rotation(),
        chain_rotation: plan.chain_rotation(),
        incremental_rotation: plan.incremental_rotation(),
        compression: plan.compression(),
        process_priority: plan.process_priority().as_str().to_owned(),
        io_priority: plan.io_priority().as_str().to_owned(),
        io_speed_limit: plan.io_speed_limit(),
        target: plan.target().map(|id| id.to_string()),
        host_id: plan.host_id().map(|id| id.to_string()),
        backup_limit: plan.backup_limit(),
        restore_limit: plan.restore_limit(),
    }
}

fn backup_view(backup: &Backup) -> BackupView {
    BackupView {
        id: backup.id().to_string(),
        server_id: backup.server_id().to_string(),
        server_name: backup.server_name().map(ToOwned::to_owned),
        plan_id: backup.plan_id().map(|id| id.to_string()),
        destination_id: backup.destination_id().map(|id| id.to_string()),
        host_id: backup.host_id().map(|id| id.to_string()),
        backup_type: backup.backup_type().as_str().to_owned(),
        name: backup.name().to_owned(),
        status: match backup.status() {
            BackupStatus::Pending => "pending".to_owned(),
            BackupStatus::Successful => "successful".to_owned(),
            BackupStatus::Failed(reason) => format!("failed: {reason}"),
            BackupStatus::Skipped(reason) => format!("skipped: {reason}"),
            BackupStatus::Restored => "restored".to_owned(),
        },
        archive_path: backup.archive_path().map(ToOwned::to_owned),
        size_bytes: backup.size_bytes(),
        checksum: backup.checksum().map(ToOwned::to_owned),
        completed_at: backup.completed_at().map(|at| at.to_string()),
        locked: backup.is_locked(),
        orphaned: backup.is_orphaned(),
        scheduled: backup.is_scheduled(),
        ignored_files: backup.ignored_files().to_vec(),
        include_configuration: backup.include_configuration(),
        created_at: backup.created_at().to_string(),
    }
}

fn history_view(entry: &BackupHistoryEntry) -> HistoryView {
    HistoryView {
        server_name: entry.server_name.clone(),
        backup: backup_view(&entry.backup),
    }
}

fn panel_view(backup: &PanelDatabaseBackup) -> PanelBackupView {
    PanelBackupView {
        location: backup.location.clone(),
        size_bytes: backup.size_bytes,
        created_at: backup.created_at.to_string(),
    }
}

fn configuration_view(configuration: &ServerConfiguration) -> ServerConfigurationView {
    ServerConfigurationView {
        name: configuration.name().to_owned(),
        kind: configuration.kind().as_str().to_owned(),
        cores: configuration.spec().cores(),
        memory_mb: configuration.spec().memory_mb(),
        disk_gb: configuration.spec().disk_gb(),
        image: configuration.spec().image().to_owned(),
        startup: configuration.startup().map(ToOwned::to_owned),
        egg_id: configuration.egg_id().map(|id| id.to_string()),
        egg_variables: configuration.egg_variables().clone(),
        feature_limits: FeatureLimitsView {
            databases: configuration.feature_limits().databases(),
            allocations: configuration.feature_limits().allocations(),
            backups: configuration.feature_limits().backups(),
        },
    }
}

fn configuration_from_view(view: ServerConfigurationView) -> Result<ServerConfiguration, ApiError> {
    let kind = ServerKind::from_str(&view.kind).map_err(ApiError::from)?;
    let spec = ServerSpec::builder()
        .cores(view.cores)
        .memory_mb(view.memory_mb)
        .disk_gb(view.disk_gb)
        .image(view.image)
        .build()
        .map_err(ApiError::from)?;
    let egg_id: Option<leaf_kernel::id::EggId> = view
        .egg_id
        .map(|text| text.parse())
        .transpose()
        .map_err(ApiError::from)?;
    let feature_limits = FeatureLimits::new(
        view.feature_limits.databases,
        view.feature_limits.allocations,
        view.feature_limits.backups,
    );
    ServerConfiguration::new(
        view.name,
        kind,
        spec,
        view.startup,
        egg_id,
        view.egg_variables,
        feature_limits,
    )
    .map_err(ApiError::from)
}

fn created_server_view(server: &Server) -> CreatedServerView {
    CreatedServerView {
        id: server.id().to_string(),
        name: server.name().to_owned(),
        kind: server.kind().as_str().to_owned(),
        cores: server.spec().cores(),
        memory_mb: server.spec().memory_mb(),
        disk_gb: server.spec().disk_gb(),
        image: server.spec().image().to_owned(),
        startup: server.startup().map(ToOwned::to_owned),
        status: server.status().to_string(),
    }
}

fn restore_view(record: &RestoreRecord) -> RestoreView {
    RestoreView {
        id: record.id().to_string(),
        server_id: record.server_id().to_string(),
        backup_id: record.backup_id().map(|id| id.to_string()),
        host_id: record.host_id().map(|id| id.to_string()),
        archive: record.archive().map(ToOwned::to_owned),
        source_url: record.source_url().map(ToOwned::to_owned),
        truncate: record.truncate(),
        status: match record.status() {
            RestoreStatus::Pending => "pending",
            RestoreStatus::Running => "running",
            RestoreStatus::Completed => "completed",
            RestoreStatus::Failed => "failed",
        }
        .to_owned(),
        error: record.error().map(ToOwned::to_owned),
        created_at: record.created_at().to_string(),
        started_at: record.started_at().map(|at| at.to_string()),
        completed_at: record.completed_at().map(|at| at.to_string()),
    }
}

/// Build the backups router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/backups/servers",
            route_get(list_destinations).post(create_destination),
        )
        .route("/api/v1/backups/servers/{id}", delete(delete_destination))
        .route(
            "/api/v1/backups/servers/{id}/test",
            route_post(test_destination),
        )
        .route(
            "/api/v1/backups/plans",
            route_get(list_plans).post(create_plan),
        )
        .route("/api/v1/backups/plans/{id}", delete(delete_plan))
        .route("/api/v1/backup-hosts/schemas", route_get(list_host_schemas))
        .route(
            "/api/v1/backup-hosts",
            route_get(list_hosts).post(create_host),
        )
        .route(
            "/api/v1/backup-hosts/{id}",
            route_get(get_host).patch(update_host).delete(delete_host),
        )
        .route(
            "/api/v1/backups/settings",
            route_get(get_backup_settings).put(save_backup_settings),
        )
        .route("/api/v1/backups/orphaned", route_get(orphaned_backups))
        .route("/api/v1/backups", route_post(create_backup))
        .route("/api/v1/backups/history", route_get(master_history))
        .route(
            "/api/v1/backups/panel",
            route_get(panel_backups).post(record_panel_backup),
        )
        .route(
            "/api/v1/backups/{id}",
            route_get(get_backup)
                .patch(update_backup)
                .delete(delete_backup),
        )
        .route("/api/v1/backups/{id}/complete", route_post(complete_backup))
        .route("/api/v1/backups/{id}/fail", route_post(fail_backup))
        .route("/api/v1/backups/{id}/restore", route_post(restore_backup))
        .route("/api/v1/backups/{id}/download", route_post(download_backup))
        .route(
            "/api/v1/signed/backups/{token}",
            route_get(download_signed_backup),
        )
        .route(
            "/api/v1/servers/{id}/backups",
            route_get(server_history).post(create_hosted_backup),
        )
        .route(
            "/api/v1/servers/{id}/configuration",
            route_get(export_server_configuration),
        )
        .route(
            "/api/v1/servers/from-configuration",
            route_post(create_server_from_configuration),
        )
        .route(
            "/api/v1/backups/{id}/create-server",
            route_post(create_server_from_backup),
        )
        .route("/api/v1/servers/{id}/restores", route_get(server_restores))
        .route(
            "/api/v1/servers/{id}/backups/restore-url",
            route_post(restore_server_from_url),
        )
        .route(
            "/api/v1/servers/{id}/backups/restore-s3",
            route_post(restore_server_from_s3_key),
        )
        .route("/api/v1/restores/{id}", route_get(get_restore))
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            list_destinations,
            create_destination,
            delete_destination,
            test_destination,
            list_plans,
            create_plan,
            delete_plan,
            create_backup,
            complete_backup,
            fail_backup,
            restore_backup,
            restore_server_from_url,
            restore_server_from_s3_key,
            master_history,
            server_history,
            panel_backups,
            record_panel_backup,
            list_hosts,
            list_host_schemas,
            create_host,
            get_host,
            update_host,
            delete_host,
            get_backup_settings,
            save_backup_settings,
            create_hosted_backup,
            get_backup,
            update_backup,
            delete_backup,
            download_backup,
            download_signed_backup,
            orphaned_backups,
            export_server_configuration,
            create_server_from_configuration,
            create_server_from_backup,
            server_restores,
            get_restore
        ),
        components(schemas(
            DestinationView,
            CreateDestination,
            ConnectivityView,
            BackupPlanView,
            CreateBackupPlan,
            BackupView,
            HistoryView,
            CreateBackup,
            CompleteBackup,
            FailBackup,
            PanelBackupView,
            RecordPanelBackup,
            BackupHostView,
            BackupHostSchemaView,
            CreateBackupHost,
            UpdateBackupHost,
            BackupThrottleView,
            BackupSettingsView,
            SaveBackupSettings,
            CreateHostedBackup,
            UpdateBackup,
            RestoreHostedBackup,
            RestoreFromUrl,
            RestoreFromS3Key,
            BackupDownloadView,
            FeatureLimitsView,
            ServerConfigurationView,
            CreateServerFromConfiguration,
            CreateServerFromBackup,
            CreatedServerView,
            RestoreView
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
