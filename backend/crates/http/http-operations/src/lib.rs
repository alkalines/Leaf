//! `/tasks`, `/monitoring`, `/alerts`: tasks, bulk operations, monitoring
//! samples, and alerts.

mod activity;
mod webhooks;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get as route_get, post as route_post};
use axum::{Json, Router};
use domain_access::Permission;
use domain_operations::{
    Alert, AlertId, AlertSeverity, BulkAction, BulkOperationReport, CpuAutoSuspendPolicy,
    MonitoringSample, Task, TaskFilter, TaskId, TaskStatus, TaskSubject, TaskType,
};
use http_core::{
    Actor, ApiError, AppState, CurrentUser, Page, SearchPageQuery, SortDirection, resolve_sort,
    sort_strings, text_filter, text_matches,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

/// One task as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct TaskView {
    /// The task id.
    pub id: String,
    /// The task type.
    pub task_type: String,
    /// The subject.
    pub subject: String,
    /// The actor, when a user initiated it.
    pub actor_id: Option<String>,
    /// The status.
    pub status: String,
    /// Progress percentage.
    pub progress: u8,
    /// The result payload once succeeded.
    pub result: Option<serde_json::Value>,
    /// The error once failed.
    pub error: Option<String>,
    /// When queued.
    pub created_at: String,
    /// When started.
    pub started_at: Option<String>,
    /// When finished.
    pub finished_at: Option<String>,
}

/// The list filters of `GET /tasks`.
#[derive(Debug, Clone, Deserialize)]
pub struct TaskQuery {
    /// Filter by task type.
    pub task_type: Option<String>,
    /// Filter by subject.
    pub subject: Option<String>,
    /// Filter by status.
    pub status: Option<String>,
    /// When true, return only queued and running tasks.
    pub active: Option<bool>,
    /// The page to read.
    #[serde(flatten)]
    pub page: SearchPageQuery,
}

/// What a caller posts to queue a task.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct QueueTask {
    /// The task type.
    pub task_type: String,
    /// The subject kind: `server`, `node`, `template`, `media`, or `panel`.
    pub subject_kind: String,
    /// The subject id, omitted for `panel`.
    pub subject_id: Option<String>,
}

/// What a caller posts to report task progress.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ReportProgress {
    /// Progress percentage.
    pub percent: u8,
}

/// What a caller posts to complete a task.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SucceedTask {
    /// The result payload.
    pub result: serde_json::Value,
}

/// What a caller posts to fail a task.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct FailTask {
    /// The error text.
    pub reason: String,
}

/// What an administrator posts to apply a bulk action.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct BulkActionRequest {
    /// The action: `start`, `stop`, `restart`, `poweroff`, `suspend`,
    /// `unsuspend`, `delete`, or `firewall_apply`.
    pub action: String,
    /// The server ids.
    pub servers: Vec<String>,
}

/// The outcome of a bulk action.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BulkOperationView {
    /// The action applied.
    pub action: String,
    /// One task per accepted server.
    pub tasks: Vec<BulkTaskView>,
    /// Per-server failures, with reasons.
    pub failures: Vec<BulkFailureView>,
}

/// One accepted server in a bulk action.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BulkTaskView {
    /// The server id.
    pub server_id: String,
    /// The task id.
    pub task_id: String,
}

/// One failure in a bulk action.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BulkFailureView {
    /// The server id.
    pub server_id: String,
    /// Why it failed.
    pub reason: String,
}

/// One monitoring sample as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SampleView {
    /// The sample id.
    pub id: String,
    /// The node, when any.
    pub node_id: Option<String>,
    /// The server, when any.
    pub server_id: Option<String>,
    /// The metric.
    pub metric: String,
    /// The value.
    pub value: f64,
    /// When taken.
    pub at: String,
}

/// What an administrator posts to record a node sample.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct RecordSample {
    /// The metric.
    pub metric: String,
    /// The value.
    pub value: f64,
}

/// What an administrator posts to record a server sample.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct RecordServerSample {
    /// The metric.
    pub metric: String,
    /// The value.
    pub value: f64,
    /// The CPU auto-suspend policy, when evaluating CPU.
    pub cpu_policy: Option<CpuPolicyView>,
    /// Sustained minutes, when evaluating CPU.
    pub sustained_minutes: Option<u32>,
}

/// The CPU auto-suspend policy on the wire.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, ToSchema)]
pub struct CpuPolicyView {
    /// Whether auto-suspension is enabled.
    pub enabled: bool,
    /// The threshold percentage.
    pub threshold_percent: u8,
    /// The sustained window in minutes.
    pub window_minutes: u32,
}

/// The sample range query.
#[derive(Debug, Clone, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RangeQuery {
    /// The metric.
    pub metric: Option<String>,
    /// The start instant.
    pub from: Option<String>,
    /// The end instant.
    pub to: Option<String>,
    /// Sort key: `at`, `metric`, `value`, or `id`; defaults to `at`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the sample timestamp.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// One alert as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AlertView {
    /// The alert id.
    pub id: String,
    /// The kind.
    pub kind: String,
    /// The severity.
    pub severity: String,
    /// The node, when any.
    pub node_id: Option<String>,
    /// The server, when any.
    pub server_id: Option<String>,
    /// The message.
    pub message: String,
    /// When raised.
    pub raised_at: String,
    /// Whether the alert is active.
    pub active: bool,
    /// The administrator who acknowledged it.
    pub acknowledged_by: Option<String>,
    /// When acknowledged.
    pub acknowledged_at: Option<String>,
}

/// The alert list query.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct AlertQuery {
    /// Only alerts raised at or after this instant.
    pub since: Option<String>,
    /// Only alerts of this kind.
    pub kind: Option<String>,
    /// Only alerts with this severity.
    pub severity: Option<String>,
    /// Only active (`true`) or acknowledged (`false`) alerts.
    pub active: Option<bool>,
    /// Sort key: `raised_at`, `kind`, `severity`, or `id`; defaults to `raised_at`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the alert kind, severity, or message.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// `GET /tasks`: tasks visible to the caller.
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(
    get,
    path = "/api/v1/tasks",
    operation_id = "listTasks",
    params(
        ("task_type" = Option<String>, Query, description = "Filter by task type"),
        ("subject" = Option<String>, Query, description = "Filter by subject"),
        ("status" = Option<String>, Query, description = "Filter by status"),
        ("page" = Option<u64>, Query, description = "The 1-based page number"),
        ("per_page" = Option<u64>, Query, description = "Items per page, at most 200"),
        ("search" = Option<String>, Query, description = "Case-insensitive text matched against the task type, subject, or status")
    ),
    responses((status = 200, body = http_core::PageOf<TaskView>), (status = 401, description = "no session"))
)]
pub async fn list_tasks(
    actor: Actor,
    State(state): State<AppState>,
    query: Query<TaskQuery>,
) -> Result<Json<Page<TaskView>>, ApiError> {
    let task_type = query
        .task_type
        .as_deref()
        .map(|text| text.parse::<TaskType>().map_err(ApiError::from))
        .transpose()?;
    let subject = query.subject.as_deref().map(parse_subject).transpose()?;
    let status = query
        .status
        .as_deref()
        .map(|text| text.parse::<TaskStatus>().map_err(ApiError::from))
        .transpose()?;
    let filter = TaskFilter {
        task_type,
        subject,
        status,
        actor: if actor.is_admin() {
            None
        } else {
            Some(actor.user_id)
        },
    };
    let mut tasks = state
        .operations
        .list_tasks(&filter)
        .await
        .map_err(ApiError::from)?;
    if query.active == Some(true) {
        tasks.retain(|task| task.status().is_active());
    }
    Ok(Json(query.page.filter_and_paginate(
        tasks.iter().map(task_view).collect(),
        |view| format!("{} {} {}", view.task_type, view.subject, view.status),
    )))
}

/// `POST /tasks`: queue a task.
///
/// # Errors
///
/// Returns `422` for an invalid type or subject.
#[utoipa::path(
    post,
    path = "/api/v1/tasks",
    operation_id = "queueTask",
    request_body = QueueTask,
    responses((status = 201, body = TaskView), (status = 401, description = "no session"), (status = 422, description = "validation"))
)]
pub async fn queue_task(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<QueueTask>,
) -> Result<(StatusCode, Json<TaskView>), ApiError> {
    let task_type = request
        .task_type
        .parse::<TaskType>()
        .map_err(ApiError::from)?;
    let subject = parse_subject_parts(&request.subject_kind, request.subject_id.as_deref())?;
    let task = state
        .operations
        .queue_task(
            task_type,
            subject,
            Some(actor.user_id),
            jiff::Timestamp::now(),
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(task_view(&task))))
}

/// `GET /tasks/{id}`: one task.
///
/// # Errors
///
/// Returns `404` for an unknown task.
#[utoipa::path(
    get,
    path = "/api/v1/tasks/{id}",
    operation_id = "getTask",
    params(("id" = String, description = "The task id")),
    responses((status = 200, body = TaskView), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn get_task(
    _user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<TaskView>, ApiError> {
    let id: TaskId = id.parse().map_err(ApiError::from)?;
    let task = state.operations.task(id).await.map_err(ApiError::from)?;
    Ok(Json(task_view(&task)))
}

/// `POST /tasks/{id}/start`: start a queued task.
///
/// # Errors
///
/// Returns `404` for an unknown task and `409` when not queued.
#[utoipa::path(
    post,
    path = "/api/v1/tasks/{id}/start",
    operation_id = "startTask",
    params(("id" = String, description = "The task id")),
    responses((status = 200, body = TaskView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn start_task(
    _actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<TaskView>, ApiError> {
    let id: TaskId = id.parse().map_err(ApiError::from)?;
    let task = state
        .operations
        .start_task(id, jiff::Timestamp::now())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(task_view(&task)))
}

/// `POST /tasks/{id}/progress`: report progress.
///
/// # Errors
///
/// Returns `404` for an unknown task and `409` when not running.
#[utoipa::path(
    post,
    path = "/api/v1/tasks/{id}/progress",
    operation_id = "reportTaskProgress",
    request_body = ReportProgress,
    params(("id" = String, description = "The task id")),
    responses((status = 200, body = TaskView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn report_progress(
    _actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<ReportProgress>,
) -> Result<Json<TaskView>, ApiError> {
    let id: TaskId = id.parse().map_err(ApiError::from)?;
    let task = state
        .operations
        .report_progress(id, request.percent)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(task_view(&task)))
}

/// `POST /tasks/{id}/succeed`: complete a task.
///
/// # Errors
///
/// Returns `404` for an unknown task and `409` when not running.
#[utoipa::path(
    post,
    path = "/api/v1/tasks/{id}/succeed",
    operation_id = "succeedTask",
    request_body = SucceedTask,
    params(("id" = String, description = "The task id")),
    responses((status = 200, body = TaskView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn succeed_task(
    _actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<SucceedTask>,
) -> Result<Json<TaskView>, ApiError> {
    let id: TaskId = id.parse().map_err(ApiError::from)?;
    let task = state
        .operations
        .succeed_task(id, request.result, jiff::Timestamp::now())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(task_view(&task)))
}

/// `POST /tasks/{id}/fail`: fail a task.
///
/// # Errors
///
/// Returns `404` for an unknown task and `409` when not running.
#[utoipa::path(
    post,
    path = "/api/v1/tasks/{id}/fail",
    operation_id = "failTask",
    request_body = FailTask,
    params(("id" = String, description = "The task id")),
    responses((status = 200, body = TaskView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn fail_task(
    _actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<FailTask>,
) -> Result<Json<TaskView>, ApiError> {
    let id: TaskId = id.parse().map_err(ApiError::from)?;
    let task = state
        .operations
        .fail_task(id, request.reason, jiff::Timestamp::now())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(task_view(&task)))
}

/// `POST /tasks/{id}/cancel`: cancel a queued or running task.
///
/// # Errors
///
/// Returns `404` for an unknown task and `409` when finished or uncancellable.
#[utoipa::path(
    post,
    path = "/api/v1/tasks/{id}/cancel",
    operation_id = "cancelTask",
    params(("id" = String, description = "The task id")),
    responses((status = 200, body = TaskView), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn cancel_task(
    _actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<TaskView>, ApiError> {
    let id: TaskId = id.parse().map_err(ApiError::from)?;
    let task = state
        .operations
        .cancel_task(id, jiff::Timestamp::now())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(task_view(&task)))
}

/// `POST /servers/bulk`: apply an action to several servers.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for an unknown action.
#[utoipa::path(
    post,
    path = "/api/v1/servers/bulk",
    operation_id = "bulkServerAction",
    request_body = BulkActionRequest,
    responses((status = 200, body = BulkOperationView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn bulk_action(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<BulkActionRequest>,
) -> Result<Json<BulkOperationView>, ApiError> {
    actor.require(Permission::MonitoringView)?;
    let action = parse_bulk_action(&request.action)?;
    let servers = request
        .servers
        .iter()
        .map(|text| {
            text.parse::<ServerId>()
                .map_err(|_| ApiError::bad_request("malformed server id"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let report = state
        .operations
        .bulk_action(action, &servers, actor.user_id, jiff::Timestamp::now())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(bulk_view(&report)))
}

/// `POST /nodes/{id}/samples`: record a node monitoring sample.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for an invalid metric.
#[utoipa::path(
    post,
    path = "/api/v1/nodes/{id}/samples",
    operation_id = "recordNodeSample",
    request_body = RecordSample,
    params(("id" = String, description = "The node id")),
    responses((status = 201, body = SampleView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn record_node_sample(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<RecordSample>,
) -> Result<(StatusCode, Json<SampleView>), ApiError> {
    actor.require(Permission::MonitoringView)?;
    let node = parse_node(&id)?;
    let sample = state
        .operations
        .record_node_sample(node, request.metric, request.value, jiff::Timestamp::now())
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(sample_view(&sample))))
}

/// `POST /servers/{id}/samples`: record a server sample.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for an invalid metric or
/// policy.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/samples",
    operation_id = "recordServerSample",
    request_body = RecordServerSample,
    params(("id" = String, description = "The server id")),
    responses((status = 201, body = SampleView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn record_server_sample(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<RecordServerSample>,
) -> Result<(StatusCode, Json<SampleView>), ApiError> {
    actor.require(Permission::MonitoringView)?;
    let server = parse_server(&id)?;
    let policy = match request.cpu_policy {
        Some(policy) => CpuAutoSuspendPolicy::new(
            policy.enabled,
            policy.threshold_percent,
            policy.window_minutes,
        )
        .map_err(ApiError::from)?,
        None => CpuAutoSuspendPolicy::new(false, 100, 1).map_err(ApiError::from)?,
    };
    let sample = state
        .operations
        .record_server_sample(
            server,
            request.metric,
            request.value,
            &policy,
            request.sustained_minutes.unwrap_or(0),
            jiff::Timestamp::now(),
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(sample_view(&sample))))
}

/// `GET /nodes/{id}/samples`: node samples in a time range.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for a malformed range.
#[utoipa::path(
    get,
    path = "/api/v1/nodes/{id}/samples",
    operation_id = "listNodeSamples",
    params(("id" = String, description = "The node id"), RangeQuery),
    responses((status = 200, body = http_core::PageOf<SampleView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_node_samples(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<RangeQuery>,
) -> Result<Json<Page<SampleView>>, ApiError> {
    actor.require(Permission::MonitoringView)?;
    let node = parse_node(&id)?;
    let (metric, from, to) = resolve_range(&query)?;
    let samples = state
        .operations
        .node_samples(node, &metric, from, to)
        .await
        .map_err(ApiError::from)?;
    paged_samples(&samples, &query)
}

/// `GET /servers/{id}/samples`: server samples in a time range.
///
/// # Errors
///
/// Returns `404` for an invisible server and `422` for a malformed range.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/samples",
    operation_id = "listServerSamples",
    params(("id" = String, description = "The server id"), RangeQuery),
    responses((status = 200, body = http_core::PageOf<SampleView>), (status = 401, description = "no session"), (status = 404, description = "not found"))
)]
pub async fn list_server_samples(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<RangeQuery>,
) -> Result<Json<Page<SampleView>>, ApiError> {
    let server = parse_server(&id)?;
    let _ = user.server_access(&state, server).await?;
    let (metric, from, to) = resolve_range(&query)?;
    let samples = state
        .operations
        .server_samples(server, &metric, from, to)
        .await
        .map_err(ApiError::from)?;
    paged_samples(&samples, &query)
}

/// `GET /alerts`: alerts, optionally since an instant.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for an invalid instant.
#[utoipa::path(
    get,
    path = "/api/v1/alerts",
    operation_id = "listAlerts",
    params(AlertQuery),
    responses((status = 200, body = http_core::PageOf<AlertView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_alerts(
    actor: Actor,
    State(state): State<AppState>,
    Query(query): Query<AlertQuery>,
) -> Result<Json<Page<AlertView>>, ApiError> {
    actor.require(Permission::MonitoringView)?;
    let since = query.since.as_deref().map(parse_time).transpose()?;
    let kind = text_filter(query.kind.as_deref());
    let severity = text_filter(query.severity.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "raised_at",
        &["raised_at", "kind", "severity", "id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let alerts = state
        .operations
        .alerts(since)
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<AlertView> = alerts
        .iter()
        .map(alert_view)
        .filter(|view| text_matches(&view.kind, kind.as_deref()))
        .filter(|view| text_matches(&view.severity, severity.as_deref()))
        .filter(|view| query.active.is_none_or(|active| view.active == active))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "kind" => view.kind.clone(),
        "severity" => view.severity.clone(),
        "id" => view.id.clone(),
        _ => view.raised_at.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {} {}", view.kind, view.severity, view.message)
    })))
}

fn paged_samples(
    samples: &[MonitoringSample],
    query: &RangeQuery,
) -> Result<Json<Page<SampleView>>, ApiError> {
    let sort = resolve_sort(
        query.sort.as_deref(),
        "at",
        &["at", "metric", "value", "id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let mut views: Vec<SampleView> = samples.iter().map(sample_view).collect();
    sort_strings(&mut views, direction, |view| match sort {
        "metric" => view.metric.clone(),
        "value" => format!("{:020.4}", view.value),
        "id" => view.id.clone(),
        _ => view.at.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(
        search.filter_and_paginate(views, |view| view.at.clone()),
    ))
}

/// `POST /alerts/{id}/acknowledge`: acknowledge an alert.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown alert, and
/// `409` when already acknowledged.
#[utoipa::path(
    post,
    path = "/api/v1/alerts/{id}/acknowledge",
    operation_id = "acknowledgeAlert",
    params(("id" = String, description = "The alert id")),
    responses((status = 200, body = AlertView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"))
)]
pub async fn acknowledge_alert(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<AlertView>, ApiError> {
    actor.require(Permission::MonitoringView)?;
    let id: AlertId = id.parse().map_err(ApiError::from)?;
    let alert = state
        .operations
        .acknowledge_alert(id, actor.user_id, jiff::Timestamp::now())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(alert_view(&alert)))
}

fn parse_node(id: &str) -> Result<NodeId, ApiError> {
    id.parse()
        .map_err(|_| ApiError::bad_request("malformed node id"))
}

fn parse_server(id: &str) -> Result<ServerId, ApiError> {
    id.parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))
}

fn parse_time(text: &str) -> Result<jiff::Timestamp, ApiError> {
    text.parse()
        .map_err(|_| ApiError::from(DomainError::validation("instant", "not a timestamp")))
}

fn resolve_range(
    query: &RangeQuery,
) -> Result<(String, jiff::Timestamp, jiff::Timestamp), ApiError> {
    let metric = query
        .metric
        .clone()
        .filter(|text| !text.trim().is_empty())
        .ok_or_else(|| ApiError::from(DomainError::validation("metric", "missing")))?;
    let now = jiff::Timestamp::now();
    let to = query
        .to
        .as_deref()
        .map(parse_time)
        .transpose()?
        .unwrap_or(now);
    let from = query
        .from
        .as_deref()
        .map(parse_time)
        .transpose()?
        .unwrap_or_else(|| to.checked_sub(jiff::Span::new().days(1)).unwrap_or(to));
    Ok((metric, from, to))
}

fn parse_subject(text: &str) -> Result<TaskSubject, ApiError> {
    if text == "panel" {
        return Ok(TaskSubject::Panel);
    }
    if let Some(rest) = text.strip_prefix("server:") {
        let id: ServerId = rest
            .parse()
            .map_err(|_| ApiError::bad_request("malformed server id"))?;
        return Ok(TaskSubject::Server(id));
    }
    if let Some(rest) = text.strip_prefix("node:") {
        let id: NodeId = rest
            .parse()
            .map_err(|_| ApiError::bad_request("malformed node id"))?;
        return Ok(TaskSubject::Node(id));
    }
    if let Some(rest) = text.strip_prefix("template:") {
        let id = uuid::Uuid::parse_str(rest)
            .map_err(|_| ApiError::bad_request("malformed template id"))?;
        return Ok(TaskSubject::Template(id));
    }
    if let Some(rest) = text.strip_prefix("media:") {
        let id =
            uuid::Uuid::parse_str(rest).map_err(|_| ApiError::bad_request("malformed media id"))?;
        return Ok(TaskSubject::Media(id));
    }
    if let Some(rest) = text.strip_prefix("volume:") {
        let id = uuid::Uuid::parse_str(rest)
            .map_err(|_| ApiError::bad_request("malformed volume id"))?;
        return Ok(TaskSubject::Volume(id));
    }
    Err(DomainError::validation(
        "subject",
        "use `panel`, `server:<id>`, `node:<id>`, `template:<id>`, `media:<id>`, or `volume:<id>`",
    )
    .into())
}

fn parse_subject_parts(kind: &str, id: Option<&str>) -> Result<TaskSubject, ApiError> {
    match (kind, id) {
        ("panel", _) => Ok(TaskSubject::Panel),
        ("server", Some(text)) => {
            Ok(TaskSubject::Server(text.parse().map_err(|_| {
                ApiError::bad_request("malformed server id")
            })?))
        }
        ("node", Some(text)) => Ok(TaskSubject::Node(
            text.parse()
                .map_err(|_| ApiError::bad_request("malformed node id"))?,
        )),
        ("template", Some(text)) => Ok(TaskSubject::Template(
            uuid::Uuid::parse_str(text)
                .map_err(|_| ApiError::bad_request("malformed template id"))?,
        )),
        ("media", Some(text)) => Ok(TaskSubject::Media(
            uuid::Uuid::parse_str(text).map_err(|_| ApiError::bad_request("malformed media id"))?,
        )),
        ("volume", Some(text)) => Ok(TaskSubject::Volume(
            uuid::Uuid::parse_str(text)
                .map_err(|_| ApiError::bad_request("malformed volume id"))?,
        )),
        (other, _) => Err(DomainError::validation(
            "subject_kind",
            format!("unknown subject kind `{other}`"),
        )
        .into()),
    }
}
fn parse_bulk_action(text: &str) -> Result<BulkAction, ApiError> {
    match text {
        "start" => Ok(BulkAction::Start),
        "stop" => Ok(BulkAction::Stop),
        "restart" => Ok(BulkAction::Restart),
        "poweroff" => Ok(BulkAction::Poweroff),
        "suspend" => Ok(BulkAction::Suspend),
        "unsuspend" => Ok(BulkAction::Unsuspend),
        "delete" => Ok(BulkAction::Delete),
        "firewall_apply" => Ok(BulkAction::FirewallApply),
        other => {
            Err(DomainError::validation("action", format!("unknown bulk action `{other}`")).into())
        }
    }
}

fn task_view(task: &Task) -> TaskView {
    TaskView {
        id: task.id().to_string(),
        task_type: task.task_type().as_str().to_owned(),
        subject: match task.subject() {
            TaskSubject::Server(id) => format!("server:{id}"),
            TaskSubject::Node(id) => format!("node:{id}"),
            TaskSubject::Template(id) => format!("template:{id}"),
            TaskSubject::Media(id) => format!("media:{id}"),
            TaskSubject::Volume(id) => format!("volume:{id}"),
            TaskSubject::Panel => "panel".to_owned(),
        },
        actor_id: task.actor().map(|id| id.to_string()),
        status: task.status().as_str().to_owned(),
        progress: task.progress(),
        result: task.result().cloned(),
        error: task.error().map(ToOwned::to_owned),
        created_at: task.created_at().to_string(),
        started_at: task.started_at().map(|at| at.to_string()),
        finished_at: task.finished_at().map(|at| at.to_string()),
    }
}

fn bulk_view(report: &BulkOperationReport) -> BulkOperationView {
    BulkOperationView {
        action: report.action.as_str().to_owned(),
        tasks: report
            .tasks
            .iter()
            .map(|(server_id, task_id)| BulkTaskView {
                server_id: server_id.to_string(),
                task_id: task_id.to_string(),
            })
            .collect(),
        failures: report
            .failures
            .iter()
            .map(|(server_id, reason)| BulkFailureView {
                server_id: server_id.to_string(),
                reason: reason.clone(),
            })
            .collect(),
    }
}

fn sample_view(sample: &MonitoringSample) -> SampleView {
    SampleView {
        id: sample.id().to_string(),
        node_id: sample.node_id().map(|id| id.to_string()),
        server_id: sample.server_id().map(|id| id.to_string()),
        metric: sample.metric().to_owned(),
        value: sample.value(),
        at: sample.at().to_string(),
    }
}

fn alert_view(alert: &Alert) -> AlertView {
    AlertView {
        id: alert.id().to_string(),
        kind: alert.kind().as_str().to_owned(),
        severity: match alert.severity() {
            AlertSeverity::Info => "info",
            AlertSeverity::Warning => "warning",
            AlertSeverity::Critical => "critical",
        }
        .to_owned(),
        node_id: alert.node_id().map(|id| id.to_string()),
        server_id: alert.server_id().map(|id| id.to_string()),
        message: alert.message().to_owned(),
        raised_at: alert.raised_at().to_string(),
        active: alert.is_active(),
        acknowledged_by: alert.acknowledged_by().map(|id| id.to_string()),
        acknowledged_at: alert.acknowledged_at().map(|at| at.to_string()),
    }
}

/// Build the operations router.
pub fn router(state: &AppState) -> Router<AppState> {
    let node_activity = Router::new()
        .route(
            "/api/v1/nodes/{id}/activity",
            route_post(activity::ingest_node_activity),
        )
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            http_core::e2ee::authenticate,
        ));
    Router::new()
        .route("/api/v1/tasks", route_get(list_tasks).post(queue_task))
        .route("/api/v1/tasks/{id}", route_get(get_task))
        .route("/api/v1/tasks/{id}/start", route_post(start_task))
        .route("/api/v1/tasks/{id}/progress", route_post(report_progress))
        .route("/api/v1/tasks/{id}/succeed", route_post(succeed_task))
        .route("/api/v1/tasks/{id}/fail", route_post(fail_task))
        .route("/api/v1/tasks/{id}/cancel", route_post(cancel_task))
        .route("/api/v1/servers/bulk", route_post(bulk_action))
        .route(
            "/api/v1/nodes/{id}/samples",
            route_get(list_node_samples).post(record_node_sample),
        )
        .route(
            "/api/v1/servers/{id}/samples",
            route_get(list_server_samples).post(record_server_sample),
        )
        .route("/api/v1/alerts", route_get(list_alerts))
        .route(
            "/api/v1/alerts/{id}/acknowledge",
            route_post(acknowledge_alert),
        )
        .route(
            "/api/v1/activity",
            route_get(activity::list_account_activity),
        )
        .route(
            "/api/v1/admin/activity",
            route_get(activity::list_admin_activity),
        )
        .route(
            "/api/v1/servers/{id}/activity",
            route_get(activity::list_server_activity),
        )
        .merge(node_activity)
        .route(
            "/api/v1/webhooks",
            route_get(webhooks::list).post(webhooks::create),
        )
        .route("/api/v1/webhooks/types", route_get(webhooks::list_types))
        .route("/api/v1/webhooks/events", route_get(webhooks::list_events))
        .route(
            "/api/v1/webhooks/{id}",
            route_get(webhooks::get)
                .patch(webhooks::update)
                .delete(webhooks::remove),
        )
        .route(
            "/api/v1/webhooks/{id}/restore",
            route_post(webhooks::restore),
        )
        .route(
            "/api/v1/webhooks/{id}/replicate",
            route_post(webhooks::replicate),
        )
        .route(
            "/api/v1/webhooks/{id}/test",
            route_post(webhooks::test_delivery),
        )
        .route(
            "/api/v1/webhooks/{id}/deliveries",
            route_get(webhooks::list_deliveries),
        )
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            list_tasks,
            queue_task,
            get_task,
            start_task,
            report_progress,
            succeed_task,
            fail_task,
            cancel_task,
            bulk_action,
            record_node_sample,
            record_server_sample,
            list_node_samples,
            list_server_samples,
            list_alerts,
            acknowledge_alert,
            activity::list_account_activity,
            activity::list_admin_activity,
            activity::list_server_activity,
            activity::ingest_node_activity,
            webhooks::list_types,
            webhooks::list_events,
            webhooks::list,
            webhooks::create,
            webhooks::get,
            webhooks::update,
            webhooks::remove,
            webhooks::restore,
            webhooks::replicate,
            webhooks::test_delivery,
            webhooks::list_deliveries,
        ),
        components(schemas(
            TaskView,
            QueueTask,
            ReportProgress,
            SucceedTask,
            FailTask,
            BulkActionRequest,
            BulkOperationView,
            BulkTaskView,
            BulkFailureView,
            SampleView,
            RecordSample,
            RecordServerSample,
            CpuPolicyView,
            AlertView
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
