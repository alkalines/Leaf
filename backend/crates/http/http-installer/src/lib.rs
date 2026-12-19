//! `/installer`: the first-run web installer.
//!
//! Every route is unauthenticated because a fresh panel has no accounts yet.
//! The service answers `404` for every route once the panel is installed or
//! when it runs in demo mode, so an installed panel refuses a reinstall.

use app_installer::InstallerStatus;
use axum::extract::State;
use axum::routing::{get as route_get, post as route_post};
use axum::{Json, Router};
use domain_installer::{
    AdminAccount, CacheConfig, CatalogCategory, DatabaseConfig, EnvironmentConfig,
    InstallationRequest, InstallerStep, QueueConfig, RequirementsReport, SessionConfig,
};
use http_core::{ApiError, AppState};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// One installer step.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct InstallerStepView {
    /// The step's identifier.
    pub id: String,
    /// The step's title.
    pub title: String,
}

/// One requirement check.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RequirementView {
    /// The check's identifier.
    pub key: String,
    /// The check's description.
    pub label: String,
    /// Whether the check passed.
    pub passed: bool,
    /// What is missing when the check failed.
    pub detail: Option<String>,
}

/// The requirement check results.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RequirementsView {
    /// Whether every check passed.
    pub passed: bool,
    /// Every check.
    pub requirements: Vec<RequirementView>,
    /// The keys of the failing checks.
    pub missing: Vec<String>,
}

/// The installer status the first screen reads.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct InstallerStatusView {
    /// The steps, in order.
    pub steps: Vec<InstallerStepView>,
    /// The languages the installer offers.
    pub languages: Vec<String>,
    /// The requirement check results.
    pub requirements: RequirementsView,
}

/// The next step after a validated step.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct StepAdvanceView {
    /// The next step's identifier.
    pub next: String,
}

/// One catalog egg.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct EggView {
    /// The catalog's egg identifier.
    pub id: String,
    /// The egg's name.
    pub name: String,
    /// The egg's description.
    pub description: String,
}

/// A category of catalog eggs.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct EggCategoryView {
    /// The category name.
    pub name: String,
    /// The eggs in the category.
    pub eggs: Vec<EggView>,
}

/// The catalog grouped by category.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct EggCatalogView {
    /// The categories.
    pub categories: Vec<EggCategoryView>,
}

/// What the environment step posts.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct EnvironmentRequest {
    /// The panel name.
    pub panel_name: String,
    /// The panel's public URL.
    pub panel_url: String,
    /// `production` or `development`.
    pub environment: String,
    /// Whether debug mode is on.
    #[serde(default)]
    pub debug: bool,
    /// The IANA timezone.
    pub timezone: String,
    /// The installation default language.
    #[serde(default = "default_language")]
    pub language: String,
}

/// What the database step posts.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct DatabaseRequest {
    /// The database host.
    pub host: String,
    /// The database port.
    pub port: u16,
    /// The database name.
    pub database: String,
    /// The database username.
    pub username: String,
    /// The database password.
    #[serde(default)]
    pub password: String,
}

/// What the initial content step posts.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct ContentRequest {
    /// The chosen catalog egg identifiers.
    #[serde(default)]
    pub eggs: Vec<String>,
}

/// What the cache step posts.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CacheRequest {
    /// `database`, `file`, `memory`, or `redis`.
    pub driver: String,
    /// The Redis host, when the driver is Redis.
    #[serde(default)]
    pub host: Option<String>,
    /// The Redis port, when the driver is Redis.
    #[serde(default)]
    pub port: Option<u16>,
}

/// What the queue step posts.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct QueueRequest {
    /// `database`, `redis`, or `sync`.
    pub driver: String,
    /// The Redis host, when the driver is Redis.
    #[serde(default)]
    pub host: Option<String>,
    /// The Redis port, when the driver is Redis.
    #[serde(default)]
    pub port: Option<u16>,
}

/// What the session step posts.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SessionRequest {
    /// `database`, `file`, `cookie`, or `redis`.
    pub driver: String,
    /// How long a session stays valid, in minutes.
    #[serde(default = "default_session_lifetime")]
    pub lifetime_minutes: u32,
}

/// The first Root Admin account.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct AdminRequest {
    /// The account's email.
    pub email: String,
    /// The account's username, when chosen.
    #[serde(default)]
    pub username: Option<String>,
    /// The account's password.
    pub password: String,
    /// The account's display name, when supplied.
    #[serde(default)]
    pub display_name: Option<String>,
}

/// The complete installation the installer runs.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CompleteRequest {
    /// The environment configuration.
    pub environment: EnvironmentRequest,
    /// The database configuration.
    pub database: DatabaseRequest,
    /// The chosen catalog egg identifiers.
    #[serde(default)]
    pub eggs: Vec<String>,
    /// The cache configuration.
    pub cache: CacheRequest,
    /// The queue configuration.
    pub queue: QueueRequest,
    /// The session configuration.
    pub session: SessionRequest,
    /// The first Root Admin account.
    pub admin: AdminRequest,
}

/// What completion produced.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct InstallerCompletionView {
    /// Whether the panel is installed.
    pub installed: bool,
    /// The created Root Admin account.
    pub admin_user_id: String,
    /// The catalog eggs the installer started installing.
    pub eggs: Vec<String>,
}

fn default_language() -> String {
    leaf_kernel::language::DEFAULT_LANGUAGE.to_owned()
}

fn default_session_lifetime() -> u32 {
    120
}

fn environment_config(request: &EnvironmentRequest) -> Result<EnvironmentConfig, ApiError> {
    EnvironmentConfig::new(
        request.panel_name.clone(),
        request.panel_url.clone(),
        request.environment.clone(),
        request.debug,
        request.timezone.clone(),
        request.language.clone(),
    )
    .map_err(ApiError::from)
}

fn database_config(request: &DatabaseRequest) -> Result<DatabaseConfig, ApiError> {
    DatabaseConfig::new(
        request.host.clone(),
        request.port,
        request.database.clone(),
        request.username.clone(),
        request.password.clone(),
    )
    .map_err(ApiError::from)
}

fn cache_config(request: &CacheRequest) -> Result<CacheConfig, ApiError> {
    CacheConfig::new(request.driver.clone(), request.host.clone(), request.port)
        .map_err(ApiError::from)
}

fn queue_config(request: &QueueRequest) -> Result<QueueConfig, ApiError> {
    QueueConfig::new(request.driver.clone(), request.host.clone(), request.port)
        .map_err(ApiError::from)
}

fn session_config(request: &SessionRequest) -> Result<SessionConfig, ApiError> {
    SessionConfig::new(request.driver.clone(), request.lifetime_minutes).map_err(ApiError::from)
}

fn admin_account(request: &AdminRequest) -> Result<AdminAccount, ApiError> {
    AdminAccount::new(
        request.email.clone(),
        request.username.clone(),
        request.password.clone(),
        request.display_name.clone(),
    )
    .map_err(ApiError::from)
}

fn requirements_view(report: &RequirementsReport) -> RequirementsView {
    RequirementsView {
        passed: report.passed(),
        requirements: report
            .requirements
            .iter()
            .map(|requirement| RequirementView {
                key: requirement.key.clone(),
                label: requirement.label.clone(),
                passed: requirement.passed,
                detail: requirement.detail.clone(),
            })
            .collect(),
        missing: report.missing_keys(),
    }
}

fn status_view(status: InstallerStatus) -> InstallerStatusView {
    InstallerStatusView {
        steps: status.steps.into_iter().map(step_view).collect(),
        languages: status.languages,
        requirements: requirements_view(&status.requirements),
    }
}

fn step_view(step: InstallerStep) -> InstallerStepView {
    InstallerStepView {
        id: step.id().to_owned(),
        title: step.title().to_owned(),
    }
}

fn advance_view(step: InstallerStep) -> StepAdvanceView {
    StepAdvanceView {
        next: step.id().to_owned(),
    }
}

fn catalog_view(categories: Vec<CatalogCategory>) -> EggCatalogView {
    EggCatalogView {
        categories: categories
            .into_iter()
            .map(|category| EggCategoryView {
                name: category.name,
                eggs: category
                    .eggs
                    .into_iter()
                    .map(|egg| EggView {
                        id: egg.id,
                        name: egg.name,
                        description: egg.description,
                    })
                    .collect(),
            })
            .collect(),
    }
}

/// `GET /installer`: the installer status and first step.
///
/// # Errors
///
/// Returns `404` once the panel is installed or in demo mode.
#[utoipa::path(
    get,
    path = "/api/v1/installer",
    operation_id = "getInstaller",
    responses((status = 200, body = InstallerStatusView), (status = 404, description = "installer unavailable"))
)]
pub async fn status(State(state): State<AppState>) -> Result<Json<InstallerStatusView>, ApiError> {
    let status = state.installer.status().await.map_err(ApiError::from)?;

    Ok(Json(status_view(status)))
}

/// `GET /installer/requirements`: run the requirement checks.
///
/// # Errors
///
/// Returns `404` once the panel is installed or in demo mode.
#[utoipa::path(
    get,
    path = "/api/v1/installer/requirements",
    operation_id = "getInstallerRequirements",
    responses((status = 200, body = RequirementsView), (status = 404, description = "installer unavailable"))
)]
pub async fn requirements(
    State(state): State<AppState>,
) -> Result<Json<RequirementsView>, ApiError> {
    let report = state
        .installer
        .requirements()
        .await
        .map_err(ApiError::from)?;

    Ok(Json(requirements_view(&report)))
}

/// `GET /installer/eggs`: the egg catalog grouped by category.
///
/// # Errors
///
/// Returns `404` once the panel is installed or in demo mode.
#[utoipa::path(
    get,
    path = "/api/v1/installer/eggs",
    operation_id = "getInstallerEggs",
    responses((status = 200, body = EggCatalogView), (status = 404, description = "installer unavailable"))
)]
pub async fn eggs(State(state): State<AppState>) -> Result<Json<EggCatalogView>, ApiError> {
    let categories = state.installer.catalog().await.map_err(ApiError::from)?;

    Ok(Json(catalog_view(categories)))
}

/// `POST /installer/steps/requirements`: advance past the requirements step.
///
/// # Errors
///
/// Returns `404` when unavailable and `422` listing the missing requirements.
#[utoipa::path(
    post,
    path = "/api/v1/installer/steps/requirements",
    operation_id = "advanceInstallerRequirements",
    responses((status = 200, body = StepAdvanceView), (status = 404, description = "installer unavailable"), (status = 422, description = "missing requirements"))
)]
pub async fn advance_requirements(
    State(state): State<AppState>,
) -> Result<Json<StepAdvanceView>, ApiError> {
    let next = state
        .installer
        .advance_requirements()
        .await
        .map_err(ApiError::from)?;

    Ok(Json(advance_view(next)))
}

/// `POST /installer/steps/environment`: validate the environment step.
///
/// # Errors
///
/// Returns `404` when unavailable and `422` for invalid configuration.
#[utoipa::path(
    post,
    path = "/api/v1/installer/steps/environment",
    operation_id = "validateInstallerEnvironment",
    request_body = EnvironmentRequest,
    responses((status = 200, body = StepAdvanceView), (status = 404, description = "installer unavailable"), (status = 422, description = "invalid configuration"))
)]
pub async fn validate_environment(
    State(state): State<AppState>,
    Json(request): Json<EnvironmentRequest>,
) -> Result<Json<StepAdvanceView>, ApiError> {
    let config = environment_config(&request)?;
    let next = state
        .installer
        .validate_environment(&config)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(advance_view(next)))
}

/// `POST /installer/steps/database`: validate the database connection.
///
/// # Errors
///
/// Returns `404` when unavailable and `422` when the connection fails.
#[utoipa::path(
    post,
    path = "/api/v1/installer/steps/database",
    operation_id = "validateInstallerDatabase",
    request_body = DatabaseRequest,
    responses((status = 200, body = StepAdvanceView), (status = 404, description = "installer unavailable"), (status = 422, description = "connection failed"))
)]
pub async fn validate_database(
    State(state): State<AppState>,
    Json(request): Json<DatabaseRequest>,
) -> Result<Json<StepAdvanceView>, ApiError> {
    let config = database_config(&request)?;
    let next = state
        .installer
        .validate_database(&config)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(advance_view(next)))
}

/// `POST /installer/steps/content`: validate the chosen catalog eggs.
///
/// # Errors
///
/// Returns `404` when unavailable and `422` for an unknown egg.
#[utoipa::path(
    post,
    path = "/api/v1/installer/steps/content",
    operation_id = "validateInstallerContent",
    request_body = ContentRequest,
    responses((status = 200, body = StepAdvanceView), (status = 404, description = "installer unavailable"), (status = 422, description = "unknown egg"))
)]
pub async fn validate_content(
    State(state): State<AppState>,
    Json(request): Json<ContentRequest>,
) -> Result<Json<StepAdvanceView>, ApiError> {
    let next = state
        .installer
        .validate_content(&request.eggs)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(advance_view(next)))
}

/// `POST /installer/steps/cache`: validate the cache configuration.
///
/// # Errors
///
/// Returns `404` when unavailable and `422` for invalid configuration.
#[utoipa::path(
    post,
    path = "/api/v1/installer/steps/cache",
    operation_id = "validateInstallerCache",
    request_body = CacheRequest,
    responses((status = 200, body = StepAdvanceView), (status = 404, description = "installer unavailable"), (status = 422, description = "invalid configuration"))
)]
pub async fn validate_cache(
    State(state): State<AppState>,
    Json(request): Json<CacheRequest>,
) -> Result<Json<StepAdvanceView>, ApiError> {
    let config = cache_config(&request)?;
    let next = state
        .installer
        .validate_cache(&config)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(advance_view(next)))
}

/// `POST /installer/steps/queue`: validate the queue configuration.
///
/// # Errors
///
/// Returns `404` when unavailable and `422` for invalid configuration.
#[utoipa::path(
    post,
    path = "/api/v1/installer/steps/queue",
    operation_id = "validateInstallerQueue",
    request_body = QueueRequest,
    responses((status = 200, body = StepAdvanceView), (status = 404, description = "installer unavailable"), (status = 422, description = "invalid configuration"))
)]
pub async fn validate_queue(
    State(state): State<AppState>,
    Json(request): Json<QueueRequest>,
) -> Result<Json<StepAdvanceView>, ApiError> {
    let config = queue_config(&request)?;
    let next = state
        .installer
        .validate_queue(&config)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(advance_view(next)))
}

/// `POST /installer/steps/session`: validate the session configuration.
///
/// # Errors
///
/// Returns `404` when unavailable and `422` for invalid configuration.
#[utoipa::path(
    post,
    path = "/api/v1/installer/steps/session",
    operation_id = "validateInstallerSession",
    request_body = SessionRequest,
    responses((status = 200, body = StepAdvanceView), (status = 404, description = "installer unavailable"), (status = 422, description = "invalid configuration"))
)]
pub async fn validate_session(
    State(state): State<AppState>,
    Json(request): Json<SessionRequest>,
) -> Result<Json<StepAdvanceView>, ApiError> {
    let config = session_config(&request)?;
    let next = state
        .installer
        .validate_session(&config)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(advance_view(next)))
}

/// `POST /installer/complete`: run the complete installation.
///
/// # Errors
///
/// Returns `404` once installed or in demo mode, `422` when validation fails,
/// and propagates any step failure while leaving the panel uninstalled.
#[utoipa::path(
    post,
    path = "/api/v1/installer/complete",
    operation_id = "completeInstaller",
    request_body = CompleteRequest,
    responses((status = 200, body = InstallerCompletionView), (status = 404, description = "installer unavailable"), (status = 422, description = "invalid installation"), (status = 503, description = "step failed"))
)]
pub async fn complete(
    State(state): State<AppState>,
    Json(request): Json<CompleteRequest>,
) -> Result<Json<InstallerCompletionView>, ApiError> {
    let installation = InstallationRequest::new(
        environment_config(&request.environment)?,
        database_config(&request.database)?,
        request.eggs,
        cache_config(&request.cache)?,
        queue_config(&request.queue)?,
        session_config(&request.session)?,
        admin_account(&request.admin)?,
    )
    .map_err(ApiError::from)?;
    let outcome = state
        .installer
        .complete(&installation)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(InstallerCompletionView {
        installed: true,
        admin_user_id: outcome.admin_user_id.to_string(),
        eggs: outcome.eggs,
    }))
}

/// Build the installer router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/installer", route_get(status))
        .route("/api/v1/installer/requirements", route_get(requirements))
        .route("/api/v1/installer/eggs", route_get(eggs))
        .route(
            "/api/v1/installer/steps/requirements",
            route_post(advance_requirements),
        )
        .route(
            "/api/v1/installer/steps/environment",
            route_post(validate_environment),
        )
        .route(
            "/api/v1/installer/steps/database",
            route_post(validate_database),
        )
        .route(
            "/api/v1/installer/steps/content",
            route_post(validate_content),
        )
        .route("/api/v1/installer/steps/cache", route_post(validate_cache))
        .route("/api/v1/installer/steps/queue", route_post(validate_queue))
        .route(
            "/api/v1/installer/steps/session",
            route_post(validate_session),
        )
        .route("/api/v1/installer/complete", route_post(complete))
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            status,
            requirements,
            eggs,
            advance_requirements,
            validate_environment,
            validate_database,
            validate_content,
            validate_cache,
            validate_queue,
            validate_session,
            complete
        ),
        components(schemas(
            InstallerStepView,
            RequirementView,
            RequirementsView,
            InstallerStatusView,
            StepAdvanceView,
            EggView,
            EggCategoryView,
            EggCatalogView,
            EnvironmentRequest,
            DatabaseRequest,
            ContentRequest,
            CacheRequest,
            QueueRequest,
            SessionRequest,
            AdminRequest,
            CompleteRequest,
            InstallerCompletionView
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
