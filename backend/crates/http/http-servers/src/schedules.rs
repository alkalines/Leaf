//! `/servers/{id}/schedules`: per-server cron schedules and their tasks.

use app_servers::{NewTask, ScheduleEntry};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Json, Router};
use domain_access::ServerPermission;
use domain_servers::{NewSchedule, Schedule, ScheduleChanges, ScheduleTask, ScheduleTaskChanges};
use http_core::{ApiError, AppState, CurrentUser};
use leaf_kernel::id::{ScheduleId, ScheduleTaskId, ServerId};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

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
    params(("id" = String, description = "The server id")),
    responses((status = 200, body = Vec<ScheduleView>), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn list(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<ScheduleView>>, ApiError> {
    let server_id = parse_server(&id)?;
    let (server, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        server_id,
        &[ServerPermission::ScheduleRead],
    )
    .await?;

    let entries = state
        .schedules
        .list(&actor, server.id())
        .await
        .map_err(ApiError::from)?;

    Ok(Json(entries.iter().map(view).collect()))
}

/// `POST /servers/{id}/schedules`: create a schedule.
///
/// # Errors
///
/// Returns `404` for an invisible server, `403` without schedule create
/// permission, and `422` for an invalid name, cron field, or time zone.
#[utoipa::path(
    post,
    path = "/api/v1/servers/{id}/schedules",
    operation_id = "createServerSchedule",
    request_body = CreateSchedule,
    params(("id" = String, description = "The server id")),
    responses((status = 201, body = ScheduleView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation"))
)]
pub async fn create(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<CreateSchedule>,
) -> Result<(StatusCode, Json<ScheduleView>), ApiError> {
    let server_id = parse_server(&id)?;
    let (server, actor) = crate::actor_for_server(
        &state,
        user.id,
        user.permissions,
        user.is_admin,
        server_id,
        &[ServerPermission::ScheduleCreate],
    )
    .await?;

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
