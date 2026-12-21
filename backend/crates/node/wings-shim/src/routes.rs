//! HTTP handlers for the Wings remote contract in `ENDPOINTS.md`.

use std::sync::PoisonError;

use agent_core::{
    ActivityReport, ArchiveCallbackEventPayload, ContainerStatusEventPayload,
    InstallLogEventPayload, ResetEventPayload, ShimEventKind, TransferStatusEventPayload,
};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{InstallScript, ServerState, Shim, TransferStatus, state_from_wings};

pub(crate) fn router(shim: Shim) -> Router {
    Router::new()
        .route("/api/remote/servers", get(list_servers))
        .route("/api/remote/servers/reset", post(reset))
        .route("/api/remote/servers/{uuid}", get(get_server))
        .route(
            "/api/remote/servers/{uuid}/install",
            get(get_install).post(post_install),
        )
        .route("/api/remote/servers/{uuid}/archive", post(post_archive))
        .route(
            "/api/remote/servers/{uuid}/transfer/{state}",
            post(post_transfer),
        )
        .route(
            "/api/remote/servers/{uuid}/container/status",
            post(post_status),
        )
        .route(
            "/api/remote/backups/{backup}",
            get(get_backup).post(post_backup),
        )
        .route("/api/remote/backups/{backup}/restore", post(post_restore))
        .route("/api/remote/activity", post(post_activity))
        .fallback(not_implemented)
        .with_state(shim)
}

async fn emit(shim: &Shim, kind: ShimEventKind, payload: Value) -> Result<(), Failure> {
    shim.emit(kind, payload)
        .await
        .map_err(|error| Failure::Upstream(error.to_string()))
}

/// A shim answer, in the shape Wings parses.
#[derive(Debug)]
enum Failure {
    /// The node credential or server ownership check refused the request.
    Forbidden,
    /// The shim does not know that server.
    NotFound,
    /// The shim does not know that backup or restore.
    BackupNotFound,
    /// The request conflicts with the server's or transfer's state.
    Conflict(String),
    /// The request body named something the shim does not understand.
    BadRequest(String),
    /// The S3 store could not answer.
    Upstream(String),
    /// The shim answers this path deliberately, naming it in the log.
    NotImplemented(String),
}

impl From<crate::BackupError> for Failure {
    fn from(error: crate::BackupError) -> Self {
        use crate::BackupError;
        match error {
            BackupError::NotFound => Self::BackupNotFound,
            BackupError::Foreign => Self::Forbidden,
            BackupError::Completed => Self::Conflict("the backup is already completed".to_owned()),
            BackupError::NotS3 => {
                Self::BadRequest("the backup is not stored on an S3 host".to_owned())
            }
            BackupError::Invalid(detail) => Self::BadRequest(detail),
            BackupError::AccessUnavailable => Self::Upstream(error.to_string()),
            BackupError::Store(detail) => Self::Upstream(detail),
        }
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let (status, detail) = match self {
            Self::Forbidden => (StatusCode::FORBIDDEN, "forbidden".to_owned()),
            Self::NotFound => (
                StatusCode::NOT_FOUND,
                "the panel does not know that server".to_owned(),
            ),
            Self::BackupNotFound => (
                StatusCode::NOT_FOUND,
                "the panel does not know that backup".to_owned(),
            ),
            Self::Conflict(detail) => (StatusCode::CONFLICT, detail),
            Self::BadRequest(detail) => (StatusCode::BAD_REQUEST, detail),
            Self::Upstream(detail) => (StatusCode::BAD_GATEWAY, detail),
            Self::NotImplemented(path) => {
                return (
                    StatusCode::NOT_FOUND,
                    Json(json!({
                        "errors": [{
                            "code": "NotImplemented",
                            "status": "404",
                            "detail": format!("wings-shim does not implement {path}"),
                        }]
                    })),
                )
                    .into_response();
            }
        };

        (
            status,
            Json(json!({
                "errors": [{ "code": "Shim", "status": status.as_str(), "detail": detail }]
            })),
        )
            .into_response()
    }
}

/// Refuse a request whose credential is unknown, wrong, or expired, and return
/// the node the credential belongs to.
fn authorize(shim: &Shim, headers: &HeaderMap) -> Result<String, Failure> {
    shim.authenticate(headers).ok_or(Failure::Forbidden)
}

/// Refuse a server the calling node neither owns nor shares through an active
/// transfer.
fn authorize_server(shim: &Shim, caller: &str, uuid: &str) -> Result<(), Failure> {
    let owner = shim.server_node(uuid).ok_or(Failure::NotFound)?;
    if owner == caller || shim.transfer_involving(uuid, caller) {
        Ok(())
    } else {
        Err(Failure::Forbidden)
    }
}

/// One page of the boot list.
#[derive(Debug, Deserialize)]
struct PageQuery {
    #[serde(default)]
    page: usize,
    #[serde(default = "default_per_page")]
    per_page: usize,
}

fn default_per_page() -> usize {
    50
}

async fn list_servers(
    State(shim): State<Shim>,
    headers: HeaderMap,
    Query(query): Query<PageQuery>,
) -> Result<Json<Value>, Failure> {
    let caller = authorize(&shim, &headers)?;

    let servers = shim.servers.read().unwrap_or_else(PoisonError::into_inner);
    let own: Vec<_> = servers
        .values()
        .filter(|entry| entry.node == caller)
        .collect();
    let total = own.len();
    let per_page = query.per_page.max(1);
    let start = query.page.saturating_mul(per_page);
    let page: Vec<Value> = own
        .iter()
        .skip(start)
        .take(per_page)
        .map(|entry| {
            json!({
                "uuid": entry.record.uuid,
                "settings": entry.record.settings,
                "process_configuration": entry.record.process_configuration,
            })
        })
        .collect();

    // Wings walks `last_page`, so an empty list still reports one page.
    let last_page = if total == 0 {
        1
    } else {
        total.div_ceil(per_page)
    };

    Ok(Json(json!({
        "data": page,
        "meta": {
            "current_page": query.page,
            "from": if page.is_empty() { 0 } else { start + 1 },
            "last_page": last_page,
            "per_page": per_page,
            "to": start + page.len(),
            "total": total,
        },
    })))
}

async fn get_server(
    State(shim): State<Shim>,
    headers: HeaderMap,
    Path(uuid): Path<String>,
) -> Result<Json<Value>, Failure> {
    let caller = authorize(&shim, &headers)?;
    authorize_server(&shim, &caller, &uuid)?;

    let servers = shim.servers.read().unwrap_or_else(PoisonError::into_inner);
    let entry = servers.get(&uuid).ok_or(Failure::NotFound)?;

    Ok(Json(json!({
        "settings": entry.record.settings,
        "process_configuration": entry.record.process_configuration,
    })))
}

async fn get_install(
    State(shim): State<Shim>,
    headers: HeaderMap,
    Path(uuid): Path<String>,
) -> Result<Json<InstallScript>, Failure> {
    let caller = authorize(&shim, &headers)?;
    authorize_server(&shim, &caller, &uuid)?;

    let servers = shim.servers.read().unwrap_or_else(PoisonError::into_inner);

    Ok(Json(
        servers
            .get(&uuid)
            .ok_or(Failure::NotFound)?
            .record
            .install
            .clone(),
    ))
}

/// What Wings posts after an install.
#[derive(Debug, Deserialize)]
struct InstallReport {
    #[serde(default)]
    successful: bool,
    #[serde(default)]
    reinstall: bool,
}

async fn post_install(
    State(shim): State<Shim>,
    headers: HeaderMap,
    Path(uuid): Path<String>,
    Json(report): Json<InstallReport>,
) -> Result<StatusCode, Failure> {
    let caller = authorize(&shim, &headers)?;
    authorize_server(&shim, &caller, &uuid)?;
    let now = shim.now();

    let mut started_restore = None;
    let outcome = {
        let mut servers = shim.servers.write().unwrap_or_else(PoisonError::into_inner);
        let entry = servers.get_mut(&uuid).ok_or(Failure::NotFound)?;
        entry.reported = None;

        if report.successful {
            entry.state = entry.previous.take().unwrap_or(ServerState::Running);
            entry.installed = true;
            entry.install_time = Some(now);
            if let Some(backup) = entry.pending_restore.take() {
                entry.previous = Some(entry.state);
                entry.state = ServerState::RestoringBackup;
                started_restore = Some(backup);
            }
            if report.reinstall {
                "reinstalled"
            } else {
                "installed"
            }
        } else if report.reinstall {
            entry.state = ServerState::ReinstallFailed;
            "reinstall-failed"
        } else {
            entry.state = ServerState::InstallFailed;
            "install-failed"
        }
    };

    shim.record(
        &format!("install {uuid}"),
        if report.successful {
            "success"
        } else {
            "failure"
        },
    );
    shim.record(&uuid, outcome);
    if let Some(backup) = started_restore {
        shim.record(&format!("restore {uuid}"), &format!("started {backup}"));
    }
    let payload = serde_json::to_value(InstallLogEventPayload::new(
        uuid,
        report.successful,
        report.reinstall,
        Some(outcome.to_owned()),
    ))
    .map_err(|error| Failure::Upstream(error.to_string()))?;
    emit(&shim, ShimEventKind::InstallLog, payload).await?;

    Ok(StatusCode::NO_CONTENT)
}

/// A body that only carries one flag.
#[derive(Debug, Deserialize, Default)]
struct SuccessFlag {
    #[serde(default)]
    successful: bool,
}

async fn post_archive(
    State(shim): State<Shim>,
    headers: HeaderMap,
    Path(uuid): Path<String>,
    Json(flag): Json<SuccessFlag>,
) -> Result<StatusCode, Failure> {
    let caller = authorize(&shim, &headers)?;
    authorize_server(&shim, &caller, &uuid)?;
    shim.record(
        &format!("archive {uuid}"),
        if flag.successful {
            "success"
        } else {
            "failure"
        },
    );
    let payload = serde_json::to_value(ArchiveCallbackEventPayload::new(uuid, flag.successful))
        .map_err(|error| Failure::Upstream(error.to_string()))?;
    emit(&shim, ShimEventKind::ArchiveCallback, payload).await?;

    Ok(StatusCode::NO_CONTENT)
}

async fn post_transfer(
    State(shim): State<Shim>,
    headers: HeaderMap,
    Path((uuid, state)): Path<(String, String)>,
) -> Result<StatusCode, Failure> {
    let caller = authorize(&shim, &headers)?;
    let success = match state.as_str() {
        "success" => true,
        "failure" => false,
        other => {
            return Err(Failure::BadRequest(format!(
                "unknown transfer state `{other}`"
            )));
        }
    };

    let record = {
        let transfers = shim
            .transfers
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let entry = transfers
            .get(&uuid)
            .ok_or_else(|| Failure::Conflict("no active transfer".to_owned()))?;
        if entry.status != TransferStatus::Active {
            return Err(Failure::Conflict("no active transfer".to_owned()));
        }
        entry.record.clone()
    };

    if success {
        // Only the new node may declare success; the old node only reports
        // failure.
        if caller != record.target_node {
            return Err(Failure::Forbidden);
        }
        if !shim.complete_transfer(&record) {
            return Err(Failure::Conflict("no active transfer".to_owned()));
        }
    } else {
        if caller != record.source_node && caller != record.target_node {
            return Err(Failure::Forbidden);
        }
        if !shim.fail_transfer(&uuid, "transfer failed") {
            return Err(Failure::Conflict("no active transfer".to_owned()));
        }
    }

    shim.record(&format!("transfer {uuid}"), &state);
    let payload = serde_json::to_value(TransferStatusEventPayload::new(
        uuid,
        state,
        success,
        record.source_node,
        record.target_node,
    ))
    .map_err(|error| Failure::Upstream(error.to_string()))?;
    emit(&shim, ShimEventKind::TransferCallback, payload).await?;

    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
struct StateChange {
    data: StateChangeBody,
}

#[derive(Debug, Deserialize)]
struct StateChangeBody {
    #[serde(default)]
    previous_state: String,
    new_state: String,
}

async fn post_status(
    State(shim): State<Shim>,
    headers: HeaderMap,
    Path(uuid): Path<String>,
    Json(change): Json<StateChange>,
) -> Result<StatusCode, Failure> {
    let caller = authorize(&shim, &headers)?;
    authorize_server(&shim, &caller, &uuid)?;

    let state = state_from_wings(&change.data.new_state);
    let now = shim.now();
    {
        let mut servers = shim.servers.write().unwrap_or_else(PoisonError::into_inner);
        let entry = servers.get_mut(&uuid).ok_or(Failure::NotFound)?;
        entry.reported = Some(crate::ReportedStatus { state, at: now });
    }
    shim.record(
        &format!("status {uuid}"),
        &format!(
            "{} -> {}",
            change.data.previous_state, change.data.new_state
        ),
    );
    let payload = serde_json::to_value(ContainerStatusEventPayload::new(
        uuid,
        change.data.previous_state,
        change.data.new_state,
        state.as_str(),
    ))
    .map_err(|error| Failure::Upstream(error.to_string()))?;
    emit(&shim, ShimEventKind::ContainerStatus, payload).await?;

    Ok(StatusCode::NO_CONTENT)
}

async fn reset(State(shim): State<Shim>, headers: HeaderMap) -> Result<StatusCode, Failure> {
    let caller = authorize(&shim, &headers)?;
    let mut outcomes = Vec::new();

    {
        let mut servers = shim.servers.write().unwrap_or_else(PoisonError::into_inner);
        for entry in servers.values_mut().filter(|entry| entry.node == caller) {
            entry.reported = None;
            match entry.state {
                ServerState::Installing => {
                    entry.state = entry.previous.take().unwrap_or(ServerState::Running);
                    outcomes.push((
                        format!("install {}", entry.record.uuid),
                        "interrupted by node restart".to_owned(),
                    ));
                }
                ServerState::RestoringBackup => {
                    entry.state = entry.previous.take().unwrap_or(ServerState::Running);
                    outcomes.push((
                        format!("restore {}", entry.record.uuid),
                        "failed: node restarted".to_owned(),
                    ));
                }
                _ => {}
            }
        }
    }

    {
        let mut transfers = shim
            .transfers
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        for entry in transfers.values_mut() {
            if entry.status == TransferStatus::Active
                && (entry.record.source_node == caller || entry.record.target_node == caller)
            {
                entry.status = TransferStatus::Failed("node restarted".to_owned());
                outcomes.push((
                    format!("transfer {}", entry.record.uuid),
                    "failed: node restarted".to_owned(),
                ));
            }
        }
    }

    for (what, outcome) in outcomes {
        shim.record(&what, &outcome);
    }
    shim.record("reset", "success");
    let payload = serde_json::to_value(ResetEventPayload::new(caller))
        .map_err(|error| Failure::Upstream(error.to_string()))?;
    emit(&shim, ShimEventKind::Reset, payload).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// One activity record Wings posts.
#[derive(Debug, Deserialize)]
struct WingsActivity {
    #[serde(default)]
    user: Option<String>,
    #[serde(default)]
    server: String,
    #[serde(default)]
    event: String,
    #[serde(default)]
    metadata: Value,
    #[serde(default)]
    ip: String,
}

/// The activity batch Wings posts.
#[derive(Debug, Deserialize)]
struct ActivityBatch {
    #[serde(default)]
    data: Vec<WingsActivity>,
}

async fn post_activity(
    State(shim): State<Shim>,
    headers: HeaderMap,
    Json(batch): Json<ActivityBatch>,
) -> Result<StatusCode, Failure> {
    let _caller = authorize(&shim, &headers)?;
    for item in batch.data {
        if item.event.is_empty() || item.server.is_empty() {
            continue;
        }
        let properties = if item.metadata.is_null() {
            json!({})
        } else {
            item.metadata
        };
        let report = ActivityReport::new(item.event, item.server, properties)
            .with_actor_id(item.user.filter(|user| !user.is_empty()))
            .with_ip((!item.ip.is_empty()).then_some(item.ip));
        let payload =
            serde_json::to_value(&report).map_err(|error| Failure::Upstream(error.to_string()))?;
        emit(&shim, ShimEventKind::Activity, payload).await?;
    }
    shim.record("activity", "recorded");

    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
struct BackupQuery {
    #[serde(default)]
    size: u64,
}

async fn get_backup(
    State(shim): State<Shim>,
    headers: HeaderMap,
    Path(backup): Path<String>,
    Query(query): Query<BackupQuery>,
) -> Result<Json<crate::UploadParts>, Failure> {
    authorize(&shim, &headers)?;
    Ok(Json(shim.backup_upload_parts(&backup, query.size).await?))
}

async fn post_backup(
    State(shim): State<Shim>,
    headers: HeaderMap,
    Path(backup): Path<String>,
    Json(report): Json<crate::BackupReport>,
) -> Result<StatusCode, Failure> {
    authorize(&shim, &headers)?;
    shim.report_backup(&backup, report).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// What Wings posts when a restore finishes.
#[derive(Debug, Deserialize, Default)]
struct RestoreReport {
    #[serde(default)]
    successful: bool,
}

async fn post_restore(
    State(shim): State<Shim>,
    headers: HeaderMap,
    Path(backup): Path<String>,
    Json(report): Json<RestoreReport>,
) -> Result<StatusCode, Failure> {
    authorize(&shim, &headers)?;
    shim.report_restore(&backup, report.successful).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn not_implemented(uri: axum::http::Uri) -> Failure {
    Failure::NotImplemented(uri.path().to_owned())
}
