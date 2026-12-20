//! `/servers/{id}/schedules`: per-server cron schedules and their tasks.

use app_servers::{NewTask, ScheduleDocument, ScheduleEntry, ScheduleTaskDocument};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::{Json, Router};
use domain_access::ServerPermission;
use domain_servers::{NewSchedule, Schedule, ScheduleChanges, ScheduleTask, ScheduleTaskChanges};
use http_core::{
    ApiError, AppState, CurrentUser, Page, SearchPageQuery, SortDirection, resolve_sort,
    sort_strings, text_filter, text_matches,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ScheduleId, ScheduleTaskId, ServerId};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

/// What a caller posts to create a schedule.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateSchedule {
    /// The display name.
    pub name: String,
    /// The cron minute field.
    pub minute: String,
    /// The cron hour field.
    pub hour: String,
    /// The cron day-of-month field.
    pub day_of_month: String,
    /// The cron month field.
    pub month: String,
    /// The cron day-of-week field.
    pub day_of_week: String,
    /// The IANA time zone name; defaults to `UTC`.
    #[serde(default = "default_timezone")]
    pub timezone: String,
    /// Whether the schedule runs at its next run time; defaults to true.
    #[serde(default = "default_active")]
    pub active: bool,
    /// Whether the schedule skips when the server is not online.
    #[serde(default)]
    pub online_only: bool,
}

fn default_timezone() -> String {
    "UTC".to_owned()
}

fn default_active() -> bool {
    true
}

/// What a caller changes on a schedule; absent fields keep their value.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateSchedule {
    /// The replacement name.
    pub name: Option<String>,
    /// The replacement cron minute field.
    pub minute: Option<String>,
    /// The replacement cron hour field.
    pub hour: Option<String>,
    /// The replacement cron day-of-month field.
    pub day_of_month: Option<String>,
    /// The replacement cron month field.
    pub month: Option<String>,
    /// The replacement cron day-of-week field.
    pub day_of_week: Option<String>,
    /// The replacement IANA time zone name.
    pub timezone: Option<String>,
    /// The replacement active flag.
    pub active: Option<bool>,
    /// The replacement online-only flag.
    pub online_only: Option<bool>,
}

/// What a caller posts to add a task to a schedule.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateTask {
    /// The task action, such as `power`, `command`, `delete_files`, or
    /// `backup`.
    pub action: String,
    /// The action payload.
    #[serde(default)]
    pub payload: String,
    /// The 1-based position; absent appends after the last task.
    #[serde(default, alias = "sequence_id")]
    pub sequence: Option<u32>,
    /// Seconds to wait after the schedule starts, from 0 to 900.
    #[serde(default, alias = "time_offset")]
    pub offset: u32,
    /// Whether the task waits for the server's queue.
    #[serde(default)]
    pub queued: bool,
    /// Whether a failure lets the next task run.
    #[serde(default)]
    pub continue_on_failure: bool,
}

/// What a caller changes on a schedule task; absent fields keep their value.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateTask {
    /// The replacement action.
    pub action: Option<String>,
    /// The replacement payload.
    pub payload: Option<String>,
    /// The replacement 1-based position.
    #[serde(alias = "sequence_id")]
    pub sequence: Option<u32>,
    /// The replacement offset from 0 to 900 seconds.
    #[serde(alias = "time_offset")]
    pub offset: Option<u32>,
    /// The replacement queued flag.
    pub queued: Option<bool>,
    /// The replacement continue-on-failure flag.
    pub continue_on_failure: Option<bool>,
}

/// One schedule task as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ScheduleTaskView {
    /// The task id.
    pub id: String,
    /// The task action.
    pub action: String,
    /// The action payload.
    pub payload: String,
    /// The 1-based position in the schedule.
    pub sequence: u32,
    /// Seconds to wait after the schedule starts.
    pub offset: u32,
    /// Whether the task waits for the server's queue.
    pub queued: bool,
    /// Whether a failure lets the next task run.
    pub continue_on_failure: bool,
}

/// One schedule as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ScheduleView {
    /// The schedule id.
    pub id: String,
    /// The server the schedule belongs to.
    pub server_id: String,
    /// The display name.
    pub name: String,
    /// The cron minute field.
    pub minute: String,
    /// The cron hour field.
    pub hour: String,
    /// The cron day-of-month field.
    pub day_of_month: String,
    /// The cron month field.
    pub month: String,
    /// The cron day-of-week field.
    pub day_of_week: String,
    /// The IANA time zone name.
    pub timezone: String,
    /// Whether the schedule runs at its next run time.
    pub active: bool,
    /// Whether the schedule skips when the server is not online.
    pub online_only: bool,
    /// The next computed run.
    pub next_run_at: String,
    /// When the schedule was created.
    pub created_at: String,
    /// When the schedule last changed.
    pub updated_at: String,
    /// The schedule's tasks in sequence order.
    pub tasks: Vec<ScheduleTaskView>,
}

/// A schedule as a portable document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduleDocumentView {
    /// The document format version.
    pub version: u32,
    /// The display name.
    pub name: String,
    /// The cron minute field.
    pub minute: String,
    /// The cron hour field.
    pub hour: String,
    /// The cron day-of-month field.
    pub day_of_month: String,
    /// The cron month field.
    pub month: String,
    /// The cron day-of-week field.
    pub day_of_week: String,
    /// The IANA time zone name.
    pub timezone: String,
    /// Whether the schedule runs at its next run time.
    pub active: bool,
    /// Whether the schedule skips when the server is not online.
    pub online_only: bool,
    /// The tasks in sequence order.
    pub tasks: Vec<ScheduleTaskDocumentView>,
}

/// One task in a portable schedule document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduleTaskDocumentView {
    /// The task action.
    pub action: String,
    /// The action payload.
    pub payload: String,
    /// Seconds to wait after the schedule starts, from 0 to 900.
    pub offset: u32,
    /// Whether the task waits for the server's queue.
    pub queued: bool,
    /// Whether a failure lets the next task run.
    pub continue_on_failure: bool,
}

/// What a caller posts to import a schedule: a document or a URL serving one.
#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportScheduleRequest {
    /// The schedule document to import.
    pub document: Option<ScheduleDocumentView>,
    /// A URL that serves a schedule document.
    pub url: Option<String>,
}

/// The filters, sort, and page of `GET /servers/{id}/schedules`.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ScheduleListQuery {
    /// Only schedules whose name contains this text, ignoring case.
    pub name: Option<String>,
    /// Only active (`true`) or inactive (`false`) schedules.
    pub active: Option<bool>,
    /// Sort key: `name`, `next_run_at`, `created_at`, or `id`; defaults to `name`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the schedule name.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// `GET /servers/{id}/schedules`: every schedule of a server.
///
/// # Errors
///
/// Returns `404` for an invisible server and `403` without schedule read
/// permission.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/schedules",
    operation_id = "listServerSchedules",
    params(("id" = String, description = "The server id"), ScheduleListQuery),
    responses((status = 200, body = http_core::PageOf<ScheduleView>), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn list(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ScheduleListQuery>,
) -> Result<Json<Page<ScheduleView>>, ApiError> {
    let server_id = parse_server(&id)?;
    let (server, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        server_id,
        &[ServerPermission::ScheduleRead],
    )
    .await?;

    let filter = text_filter(query.name.as_deref());
    let sort = resolve_sort(
        query.sort.as_deref(),
        "name",
        &["name", "next_run_at", "created_at", "id"],
    )?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let entries = state
        .schedules
        .list(&actor, server.id())
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<ScheduleView> = entries
        .iter()
        .map(view)
        .filter(|view| text_matches(&view.name, filter.as_deref()))
        .filter(|view| query.active.is_none_or(|active| view.active == active))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "next_run_at" => view.next_run_at.clone(),
        "created_at" => view.created_at.clone(),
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

/// `POST /servers/{id}/schedules`: create a schedule.
///
/// # Errors
///
/// Returns `404` for an invisible server, `403` without schedule create
/// permission, `422` for an invalid name, cron field, or time zone, and `429`
/// when the server exceeds its schedule creation allowance.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/schedules",
    operation_id = "createServerSchedule",
    request_body = CreateSchedule,
    params(("id" = String, description = "The server id")),
    responses((status = 201, body = ScheduleView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation"), (status = 429, description = "rate limited"))
)]
pub async fn create(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<CreateSchedule>,
) -> Result<(StatusCode, Json<ScheduleView>), ApiError> {
    let server_id = parse_server(&id)?;
    let (server, access) = state
        .server_access(user.id, &user.permissions, server_id)
        .await?;
    let authorized = access.allows(ServerPermission::ScheduleCreate);
    state.check_rate_limit(
        http_core::RateLimitAction::ScheduleCreate,
        http_core::RateLimitSubject::Server(server.id()),
        user.id,
        authorized,
    )?;
    access
        .require(ServerPermission::ScheduleCreate)
        .map_err(ApiError::from)?;
    let actor = crate::actor_for(&state, user.id, user.is_admin, user.token_id)
        .await?
        .with_server_access(access);

    let entry = state
        .schedules
        .create(&actor, server.id(), request.into())
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::CREATED, Json(view(&entry))))
}

/// `GET /servers/{id}/schedules/{schedule}`: one schedule with its tasks.
///
/// # Errors
///
/// Returns `404` for an invisible server or an unknown schedule and `403`
/// without schedule read permission.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/schedules/{schedule}",
    operation_id = "getServerSchedule",
    params(
        ("id" = String, description = "The server id"),
        ("schedule" = String, description = "The schedule id")
    ),
    responses((status = 200, body = ScheduleView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn get(
    user: CurrentUser,
    State(state): State<AppState>,
    Path((id, schedule)): Path<(String, String)>,
) -> Result<Json<ScheduleView>, ApiError> {
    let server_id = parse_server(&id)?;
    let (server, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        server_id,
        &[ServerPermission::ScheduleRead],
    )
    .await?;

    let entry = state
        .schedules
        .get(&actor, server.id(), parse_schedule(&schedule)?)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&entry)))
}

/// `PATCH /servers/{id}/schedules/{schedule}`: change a schedule.
///
/// # Errors
///
/// Returns `404` for an invisible server or an unknown schedule, `403` without
/// schedule update permission, and `422` for an invalid name, cron field, or
/// time zone.
#[utoipa::path(
    patch,
    path = "/api/v1/servers/{id}/schedules/{schedule}",
    operation_id = "updateServerSchedule",
    request_body = UpdateSchedule,
    params(
        ("id" = String, description = "The server id"),
        ("schedule" = String, description = "The schedule id")
    ),
    responses((status = 200, body = ScheduleView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn update(
    user: CurrentUser,
    State(state): State<AppState>,
    Path((id, schedule)): Path<(String, String)>,
    Json(request): Json<UpdateSchedule>,
) -> Result<Json<ScheduleView>, ApiError> {
    let server_id = parse_server(&id)?;
    let (server, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        server_id,
        &[ServerPermission::ScheduleUpdate],
    )
    .await?;

    let entry = state
        .schedules
        .update(
            &actor,
            server.id(),
            parse_schedule(&schedule)?,
            request.into(),
        )
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&entry)))
}

/// `DELETE /servers/{id}/schedules/{schedule}`: delete a schedule and its
/// tasks.
///
/// # Errors
///
/// Returns `404` for an invisible server or an unknown schedule and `403`
/// without schedule delete permission.
#[utoipa::path(
    delete,
    path = "/api/v1/servers/{id}/schedules/{schedule}",
    operation_id = "deleteServerSchedule",
    params(
        ("id" = String, description = "The server id"),
        ("schedule" = String, description = "The schedule id")
    ),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn remove(
    user: CurrentUser,
    State(state): State<AppState>,
    Path((id, schedule)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let server_id = parse_server(&id)?;
    let (server, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        server_id,
        &[ServerPermission::ScheduleDelete],
    )
    .await?;

    state
        .schedules
        .delete(&actor, server.id(), parse_schedule(&schedule)?)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// `POST /servers/{id}/schedules/{schedule}/tasks`: add a task.
///
/// # Errors
///
/// Returns `404` for an invisible server or an unknown schedule, `403` without
/// schedule update permission or the permission the action requires, and
/// `422` for an unregistered action, an invalid payload or offset, a full
/// schedule, or a backup task when the server's backup limit is zero.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/schedules/{schedule}/tasks",
    operation_id = "createServerScheduleTask",
    request_body = CreateTask,
    params(
        ("id" = String, description = "The server id"),
        ("schedule" = String, description = "The schedule id")
    ),
    responses((status = 201, body = ScheduleTaskView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn create_task(
    user: CurrentUser,
    State(state): State<AppState>,
    Path((id, schedule)): Path<(String, String)>,
    Json(request): Json<CreateTask>,
) -> Result<(StatusCode, Json<ScheduleTaskView>), ApiError> {
    let server_id = parse_server(&id)?;
    let (server, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        server_id,
        &[ServerPermission::ScheduleUpdate],
    )
    .await?;

    let task = state
        .schedules
        .create_task(
            &actor,
            server.id(),
            parse_schedule(&schedule)?,
            request.into(),
        )
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::CREATED, Json(task_view(&task))))
}

/// `PATCH /servers/{id}/schedules/{schedule}/tasks/{task}`: change a task.
///
/// # Errors
///
/// Returns `404` for an invisible server, an unknown schedule, or an unknown
/// task; `403` without schedule update permission or the permission the action
/// requires; and `422` for an unregistered action, an invalid payload or
/// offset, or a backup task when the server's backup limit is zero.
#[utoipa::path(
    patch,
    path = "/api/v1/servers/{id}/schedules/{schedule}/tasks/{task}",
    operation_id = "updateServerScheduleTask",
    request_body = UpdateTask,
    params(
        ("id" = String, description = "The server id"),
        ("schedule" = String, description = "The schedule id"),
        ("task" = String, description = "The task id")
    ),
    responses((status = 200, body = ScheduleTaskView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn update_task(
    user: CurrentUser,
    State(state): State<AppState>,
    Path((id, schedule, task)): Path<(String, String, String)>,
    Json(request): Json<UpdateTask>,
) -> Result<Json<ScheduleTaskView>, ApiError> {
    let server_id = parse_server(&id)?;
    let (server, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        server_id,
        &[ServerPermission::ScheduleUpdate],
    )
    .await?;

    let updated = state
        .schedules
        .update_task(
            &actor,
            server.id(),
            parse_schedule(&schedule)?,
            parse_task(&task)?,
            request.into(),
        )
        .await
        .map_err(ApiError::from)?;

    Ok(Json(task_view(&updated)))
}

/// `DELETE /servers/{id}/schedules/{schedule}/tasks/{task}`: delete a task and
/// shift later tasks down.
///
/// # Errors
///
/// Returns `404` for an invisible server, an unknown schedule, or an unknown
/// task, and `403` without schedule update permission.
#[utoipa::path(
    delete,
    path = "/api/v1/servers/{id}/schedules/{schedule}/tasks/{task}",
    operation_id = "deleteServerScheduleTask",
    params(
        ("id" = String, description = "The server id"),
        ("schedule" = String, description = "The schedule id"),
        ("task" = String, description = "The task id")
    ),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn remove_task(
    user: CurrentUser,
    State(state): State<AppState>,
    Path((id, schedule, task)): Path<(String, String, String)>,
) -> Result<StatusCode, ApiError> {
    let server_id = parse_server(&id)?;
    let (server, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        server_id,
        &[ServerPermission::ScheduleUpdate],
    )
    .await?;

    state
        .schedules
        .delete_task(
            &actor,
            server.id(),
            parse_schedule(&schedule)?,
            parse_task(&task)?,
        )
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// `GET /servers/{id}/schedules/{schedule}/export`: export a schedule as a
/// portable document.
///
/// # Errors
///
/// Returns `404` for an invisible server or an unknown schedule and `403`
/// without schedule read permission.
#[utoipa::path(
    get,
    path = "/api/v1/servers/{id}/schedules/{schedule}/export",
    operation_id = "exportServerSchedule",
    params(
        ("id" = String, description = "The server id"),
        ("schedule" = String, description = "The schedule id")
    ),
    responses((status = 200, body = ScheduleDocumentView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn export(
    user: CurrentUser,
    State(state): State<AppState>,
    Path((id, schedule)): Path<(String, String)>,
) -> Result<Json<ScheduleDocumentView>, ApiError> {
    let server_id = parse_server(&id)?;
    let (server, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        server_id,
        &[ServerPermission::ScheduleRead],
    )
    .await?;

    let document = state
        .schedules
        .export(&actor, server.id(), parse_schedule(&schedule)?)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(document.into()))
}

/// `POST /servers/{id}/schedules/import`: import a schedule from a portable
/// document or a URL that serves one.
///
/// # Errors
///
/// Returns `404` for an invisible server, `403` without schedule create
/// permission, and `422` for a malformed or invalid document.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/schedules/import",
    operation_id = "importServerSchedule",
    request_body = ImportScheduleRequest,
    params(("id" = String, description = "The server id")),
    responses((status = 201, body = ScheduleView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn import(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<ImportScheduleRequest>,
) -> Result<(StatusCode, Json<ScheduleView>), ApiError> {
    let server_id = parse_server(&id)?;
    let (server, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        server_id,
        &[ServerPermission::ScheduleCreate],
    )
    .await?;

    let entry = match (request.document, request.url) {
        (Some(document), None) => {
            state
                .schedules
                .import(&actor, server.id(), document.into())
                .await
        }
        (None, Some(url)) => {
            state
                .schedules
                .import_from_url(&actor, server.id(), &url)
                .await
        }
        (Some(_), Some(_)) => Err(DomainError::validation(
            "document",
            "provide either a document or a url, not both",
        )),
        (None, None) => Err(DomainError::validation(
            "document",
            "provide a document or a url",
        )),
    }
    .map_err(ApiError::from)?;

    Ok((StatusCode::CREATED, Json(view(&entry))))
}

/// `POST /servers/{id}/schedules/{schedule}/execute`: run a schedule now,
/// regardless of its active flag.
///
/// # Errors
///
/// Returns `404` for an invisible server or unknown schedule and `403`
/// without schedule update permission.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/schedules/{schedule}/execute",
    operation_id = "executeServerSchedule",
    params(
        ("id" = String, description = "The server id"),
        ("schedule" = String, description = "The schedule id")
    ),
    responses((status = 202, description = "accepted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn execute(
    user: CurrentUser,
    State(state): State<AppState>,
    Path((id, schedule)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let server_id = parse_server(&id)?;
    let (server, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        user.token_id,
        server_id,
        &[ServerPermission::ScheduleUpdate],
    )
    .await?;

    state
        .schedules
        .run_now(&actor, server.id(), parse_schedule(&schedule)?)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::ACCEPTED)
}

/// One registered schedule task action as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct TaskTypeView {
    /// The task action name.
    pub action: String,
    /// The server permissions that authorize the action.
    pub permissions: Vec<String>,
    /// The extension that contributed the action, when any.
    pub extension: Option<String>,
}

/// The filters, sort, and page of `GET /task-types`.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct TaskTypeQuery {
    /// Only actions whose name contains this text, ignoring case.
    pub action: Option<String>,
    /// Only actions contributed by this extension.
    pub extension: Option<String>,
    /// Sort key: `action` or `extension`; defaults to `action`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the action or extension.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// `GET /task-types`: every registered schedule task action, built-in and
/// extension-contributed.
///
/// # Errors
///
/// Returns `401` without a session.
#[utoipa::path(
    get,
    path = "/api/v1/task-types",
    operation_id = "listTaskTypes",
    params(TaskTypeQuery),
    responses((status = 200, body = http_core::PageOf<TaskTypeView>), (status = 401, description = "no session"))
)]
pub async fn task_types(
    _actor: http_core::Actor,
    State(state): State<AppState>,
    Query(query): Query<TaskTypeQuery>,
) -> Result<Json<Page<TaskTypeView>>, ApiError> {
    let action = text_filter(query.action.as_deref());
    let extension = text_filter(query.extension.as_deref());
    let sort = resolve_sort(query.sort.as_deref(), "action", &["action", "extension"])?;
    let direction = SortDirection::parse(query.direction.as_deref())?;
    let mut views: Vec<TaskTypeView> = state
        .schedules
        .task_types()
        .list()
        .into_iter()
        .map(|task| TaskTypeView {
            action: task.action,
            permissions: task
                .permissions
                .into_iter()
                .map(|permission| permission.as_str().to_owned())
                .collect(),
            extension: task.extension,
        })
        .filter(|view| text_matches(&view.action, action.as_deref()))
        .filter(|view| {
            extension.as_deref().is_none_or(|needle| {
                view.extension
                    .as_deref()
                    .is_some_and(|value| text_matches(value, Some(needle)))
            })
        })
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "extension" => view.extension.clone().unwrap_or_default(),
        _ => view.action.clone(),
    });
    let search = SearchPageQuery::from_parts(
        query.page,
        query.per_page,
        query.search.as_deref(),
        query.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!(
            "{} {}",
            view.action,
            view.extension.clone().unwrap_or_default()
        )
    })))
}
/// Build the schedule router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/servers/{id}/schedules",
            axum::routing::get(list).post(create),
        )
        .route(
            "/api/v1/servers/{id}/schedules/{schedule}",
            axum::routing::get(get).patch(update).delete(remove),
        )
        .route(
            "/api/v1/servers/{id}/schedules/{schedule}/tasks",
            axum::routing::post(create_task),
        )
        .route(
            "/api/v1/servers/{id}/schedules/{schedule}/tasks/{task}",
            axum::routing::patch(update_task).delete(remove_task),
        )
        .route(
            "/api/v1/servers/{id}/schedules/import",
            axum::routing::post(import),
        )
        .route(
            "/api/v1/servers/{id}/schedules/{schedule}/export",
            axum::routing::get(export),
        )
        .route(
            "/api/v1/servers/{id}/schedules/{schedule}/execute",
            axum::routing::post(execute),
        )
        .route("/api/v1/task-types", axum::routing::get(task_types))
}

fn parse_server(text: &str) -> Result<ServerId, ApiError> {
    text.parse()
        .map_err(|_| ApiError::bad_request("malformed server id"))
}

fn parse_schedule(text: &str) -> Result<ScheduleId, ApiError> {
    text.parse()
        .map_err(|_| ApiError::bad_request("malformed schedule id"))
}

fn parse_task(text: &str) -> Result<ScheduleTaskId, ApiError> {
    text.parse()
        .map_err(|_| ApiError::bad_request("malformed task id"))
}

impl From<CreateSchedule> for NewSchedule {
    fn from(request: CreateSchedule) -> Self {
        Self {
            name: request.name,
            minute: request.minute,
            hour: request.hour,
            day_of_month: request.day_of_month,
            month: request.month,
            day_of_week: request.day_of_week,
            timezone: request.timezone,
            active: request.active,
            online_only: request.online_only,
        }
    }
}

impl From<UpdateSchedule> for ScheduleChanges {
    fn from(request: UpdateSchedule) -> Self {
        Self {
            name: request.name,
            minute: request.minute,
            hour: request.hour,
            day_of_month: request.day_of_month,
            month: request.month,
            day_of_week: request.day_of_week,
            timezone: request.timezone,
            active: request.active,
            online_only: request.online_only,
        }
    }
}

impl From<CreateTask> for NewTask {
    fn from(request: CreateTask) -> Self {
        Self {
            action: request.action,
            payload: request.payload,
            sequence: request.sequence,
            offset_seconds: request.offset,
            queued: request.queued,
            continue_on_failure: request.continue_on_failure,
        }
    }
}

impl From<UpdateTask> for ScheduleTaskChanges {
    fn from(request: UpdateTask) -> Self {
        Self {
            action: request.action,
            payload: request.payload,
            sequence: request.sequence,
            offset_seconds: request.offset,
            queued: request.queued,
            continue_on_failure: request.continue_on_failure,
        }
    }
}

fn view(entry: &ScheduleEntry) -> ScheduleView {
    schedule_view(&entry.schedule, &entry.tasks)
}

fn schedule_view(schedule: &Schedule, tasks: &[ScheduleTask]) -> ScheduleView {
    ScheduleView {
        id: schedule.id().to_string(),
        server_id: schedule.server_id().to_string(),
        name: schedule.name().to_owned(),
        minute: schedule.minute().to_owned(),
        hour: schedule.hour().to_owned(),
        day_of_month: schedule.day_of_month().to_owned(),
        month: schedule.month().to_owned(),
        day_of_week: schedule.day_of_week().to_owned(),
        timezone: schedule.timezone().to_owned(),
        active: schedule.is_active(),
        online_only: schedule.is_online_only(),
        next_run_at: schedule.next_run_at().to_string(),
        created_at: schedule.created_at().to_string(),
        updated_at: schedule.updated_at().to_string(),
        tasks: tasks.iter().map(task_view).collect(),
    }
}

fn task_view(task: &ScheduleTask) -> ScheduleTaskView {
    ScheduleTaskView {
        id: task.id().to_string(),
        action: task.action().to_owned(),
        payload: task.payload().to_owned(),
        sequence: task.sequence(),
        offset: task.offset_seconds(),
        queued: task.is_queued(),
        continue_on_failure: task.continue_on_failure(),
    }
}

impl From<ScheduleDocument> for ScheduleDocumentView {
    fn from(document: ScheduleDocument) -> Self {
        Self {
            version: document.version,
            name: document.name,
            minute: document.minute,
            hour: document.hour,
            day_of_month: document.day_of_month,
            month: document.month,
            day_of_week: document.day_of_week,
            timezone: document.timezone,
            active: document.active,
            online_only: document.online_only,
            tasks: document.tasks.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<ScheduleDocumentView> for ScheduleDocument {
    fn from(document: ScheduleDocumentView) -> Self {
        Self {
            version: document.version,
            name: document.name,
            minute: document.minute,
            hour: document.hour,
            day_of_month: document.day_of_month,
            month: document.month,
            day_of_week: document.day_of_week,
            timezone: document.timezone,
            active: document.active,
            online_only: document.online_only,
            tasks: document.tasks.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<ScheduleTaskDocument> for ScheduleTaskDocumentView {
    fn from(task: ScheduleTaskDocument) -> Self {
        Self {
            action: task.action,
            payload: task.payload,
            offset: task.offset,
            queued: task.queued,
            continue_on_failure: task.continue_on_failure,
        }
    }
}

impl From<ScheduleTaskDocumentView> for ScheduleTaskDocument {
    fn from(task: ScheduleTaskDocumentView) -> Self {
        Self {
            action: task.action,
            payload: task.payload,
            offset: task.offset,
            queued: task.queued,
            continue_on_failure: task.continue_on_failure,
        }
    }
}
