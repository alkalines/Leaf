//! `/backups`: destinations, plans, records, rotation, restore, history, and
//! panel database backups.

use std::str::FromStr;

use app_backups::{NewBackupPlan, NewBackupServer};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get as route_get, post as route_post};
use axum::{Json, Router};
use domain_access::Permission;
use domain_backups::{
    Backup, BackupCredentials, BackupHistoryEntry, BackupId, BackupPlan, BackupPlanId,
    BackupServer, BackupServerId, BackupServerKind, BackupStatus, BackupType, ConnectivityResult,
    PanelDatabaseBackup,
};
use http_core::{Actor, ApiError, AppState, CurrentUser, Page, PageQuery};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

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
    /// Encrypted credentials, when needed.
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
    /// The cron schedule.
    pub frequency_cron: String,
    /// The run time.
    pub run_time: String,
    /// The rotation count.
    pub rotation: u32,
    /// Whether archives are compressed.
    pub compression: bool,
    /// The destination id.
    pub target: String,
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
    /// The cron schedule.
    pub frequency_cron: String,
    /// The run time.
    pub run_time: String,
    /// The rotation count.
    pub rotation: u32,
    /// Whether archives are compressed.
    #[serde(default)]
    pub compression: bool,
    /// The destination id.
    pub target: String,
    /// The maximum number of backups, when limited.
    pub backup_limit: Option<u32>,
    /// The maximum number of restores, when limited.
    pub restore_limit: Option<u32>,
}

/// One backup record as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BackupView {
    /// The backup id.
    pub id: String,
    /// The server id.
    pub server_id: String,
    /// The plan id, when scheduled.
    pub plan_id: Option<String>,
    /// The destination id.
    pub destination_id: String,
    /// The backup type.
    pub backup_type: String,
    /// The status.
    pub status: String,
    /// The archive path once stored.
    pub archive_path: Option<String>,
    /// The archive size in bytes.
    pub size_bytes: u64,
    /// Whether rotation must leave it alone.
    pub locked: bool,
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

/// `GET /backups/servers`: every backup destination.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/backups/servers",
    operation_id = "listBackupDestinations",
    responses((status = 200, body = http_core::PageOf<DestinationView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_destinations(
    actor: Actor,
    State(state): State<AppState>,
    query: Query<PageQuery>,
) -> Result<Json<Page<DestinationView>>, ApiError> {
    actor.require(Permission::BackupList)?;
    let destinations = state
        .backups
        .list_destinations()
        .await
        .map_err(ApiError::from)?;
    Ok(Json(query.0.paginate(
        destinations.iter().map(destination_view).collect(),
    )))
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
        .map(BackupCredentials::new)
        .transpose()
        .map_err(ApiError::from)?;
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
        .create_destination(NewBackupServer {
            name: request.name,
            kind,
            bucket: request.bucket,
            directory: request.directory,
            endpoint: request.endpoint,
            credentials,
            nodes,
        })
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
        .delete_destination(id)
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
    responses((status = 200, body = http_core::PageOf<BackupPlanView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_plans(
    actor: Actor,
    State(state): State<AppState>,
    query: Query<PageQuery>,
) -> Result<Json<Page<BackupPlanView>>, ApiError> {
    actor.require(Permission::BackupList)?;
    let plans = state.backups.list_plans().await.map_err(ApiError::from)?;
    Ok(Json(
        query.0.paginate(plans.iter().map(plan_view).collect()),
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
    let target: BackupServerId = request.target.parse().map_err(ApiError::from)?;
    let plan = state
        .backups
        .create_plan(NewBackupPlan {
            name: request.name,
            backup_type,
            frequency_cron: request.frequency_cron,
            run_time: request.run_time,
            rotation: request.rotation,
            compression: request.compression,
            target,
            backup_limit: request.backup_limit,
            restore_limit: request.restore_limit,
        })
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
        .delete_plan(id)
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
            server_actor(&state, actor.user_id, actor.is_admin()).await?,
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
            state.clock.now(),
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(backup_view(&backup))))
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
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<CompleteBackup>,
) -> Result<Json<BackupView>, ApiError> {
    actor.require(Permission::BackupUpdate)?;
    let id: BackupId = id.parse().map_err(ApiError::from)?;
    let backup = state
        .backups
        .complete_backup(id, request.archive_path, request.size_bytes)
        .await
        .map_err(ApiError::from)?;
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
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<FailBackup>,
) -> Result<Json<BackupView>, ApiError> {
    actor.require(Permission::BackupUpdate)?;
    let id: BackupId = id.parse().map_err(ApiError::from)?;
    let backup = state
        .backups
        .fail_backup(id, request.reason)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(backup_view(&backup)))
}

/// `POST /backups/{id}/restore`: restore a backup.
///
/// # Errors
///
/// Returns `404` for an unknown backup and `409` when it did not succeed.
#[utoipa::path(
    post,
    path = "/api/v1/backups/{id}/restore",
    operation_id = "restoreBackup",
    params(("id" = String, description = "The backup id")),
    responses((status = 200, body = BackupView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn restore_backup(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<BackupView>, ApiError> {
    let id: BackupId = id.parse().map_err(ApiError::from)?;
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
            server_actor(&state, actor.user_id, actor.is_admin()).await?,
            record.server_id(),
        )
        .await
        .map_err(ApiError::from)?;
    if server.owner() != domain_servers::ServerOwner::User(actor.user_id) {
        actor.require(Permission::BackupUpdate)?;
    }
    let backup = state.backups.restore(id).await.map_err(ApiError::from)?;
    Ok(Json(backup_view(&backup)))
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
    responses((status = 200, body = http_core::PageOf<HistoryView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn master_history(
    actor: Actor,
    State(state): State<AppState>,
    query: Query<PageQuery>,
) -> Result<Json<Page<HistoryView>>, ApiError> {
    actor.require(Permission::BackupList)?;
    let entries = state
        .backups
        .master_history()
        .await
        .map_err(ApiError::from)?;
    Ok(Json(
        query.0.paginate(entries.iter().map(history_view).collect()),
    ))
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
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = Vec<BackupView>), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn server_history(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<BackupView>>, ApiError> {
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
    Ok(Json(backups.iter().map(backup_view).collect()))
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
    responses((status = 200, body = Vec<PanelBackupView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn panel_backups(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<Vec<PanelBackupView>>, ApiError> {
    actor.require(Permission::BackupList)?;
    let backups = state
        .backups
        .panel_backups()
        .await
        .map_err(ApiError::from)?;
    Ok(Json(backups.iter().map(panel_view).collect()))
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
        .record_panel_backup(request.location, request.size_bytes, jiff::Timestamp::now())
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(panel_view(&record))))
}

async fn server_actor(
    state: &AppState,
    user_id: leaf_kernel::id::UserId,
    is_admin: bool,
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
        frequency_cron: plan.frequency_cron().to_owned(),
        run_time: plan.run_time().to_owned(),
        rotation: plan.rotation(),
        compression: plan.compression(),
        target: plan.target().to_string(),
        backup_limit: plan.backup_limit(),
        restore_limit: plan.restore_limit(),
    }
}

fn backup_view(backup: &Backup) -> BackupView {
    BackupView {
        id: backup.id().to_string(),
        server_id: backup.server_id().to_string(),
        plan_id: backup.plan_id().map(|id| id.to_string()),
        destination_id: backup.destination_id().to_string(),
        backup_type: backup.backup_type().as_str().to_owned(),
        status: match backup.status() {
            BackupStatus::Pending => "pending".to_owned(),
            BackupStatus::Successful => "successful".to_owned(),
            BackupStatus::Failed(reason) => format!("failed: {reason}"),
            BackupStatus::Skipped(reason) => format!("skipped: {reason}"),
            BackupStatus::Restored => "restored".to_owned(),
        },
        archive_path: backup.archive_path().map(ToOwned::to_owned),
        size_bytes: backup.size_bytes(),
        locked: backup.is_locked(),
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
        .route("/api/v1/backups", route_post(create_backup))
        .route("/api/v1/backups/history", route_get(master_history))
        .route(
            "/api/v1/backups/panel",
            route_get(panel_backups).post(record_panel_backup),
        )
        .route("/api/v1/backups/{id}/complete", route_post(complete_backup))
        .route("/api/v1/backups/{id}/fail", route_post(fail_backup))
        .route("/api/v1/backups/{id}/restore", route_post(restore_backup))
        .route("/api/v1/servers/{id}/backups", route_get(server_history))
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
            master_history,
            server_history,
            panel_backups,
            record_panel_backup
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
            RecordPanelBackup
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
