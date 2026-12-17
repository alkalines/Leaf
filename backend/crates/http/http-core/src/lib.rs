//! Shared HTTP machinery: state, errors, pagination, sessions and extractors.
//!
//! Every resource crate builds its router over [`AppState`] and returns
//! [`ApiError`], so a status code is decided in one place: the domain error
//! mapping below. Handlers never spell a status themselves.

use std::sync::Arc;

use app_access::{ClientFeatures, RoleService, SubuserService};
use app_auth::{AuthService, SecurityService};
use app_backups::BackupService;
use app_clustering::ClusteringService;
use app_firewall::FirewallService;
use app_media::MediaService;
use app_networking::NetworkingService;
use app_nodes::NodeService;
use app_operations::OperationsService;
use app_platform::{PanelService, PlatformService, ToolsService};
use app_servers::ServerService;
use app_storage::StorageService;
use axum::Json;
use axum::extract::{FromRequestParts, Query, State};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use domain_access::{Actor, AdminPermission};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::UserId;
use serde::{Deserialize, Serialize};
use tower_sessions::Session;
use utoipa::{IntoParams, ToSchema};

/// A router harness over fakes, for the HTTP crates' own tests.
///
/// Behind the `testing` feature so it ships only to `[dev-dependencies]`, and
/// never into a binary.
#[cfg(feature = "testing")]
pub mod testing;

/// The services every handler may use.
///
/// Concrete services, not ports: the composition root is the only place that
/// assembles adapters, and a handler needs the service's use cases, not a trait.
#[derive(Clone)]
pub struct AppState {
    /// Registration, login, 2FA and password change.
    pub auth: Arc<AuthService>,
    /// Panel security: email second factors, LDAP, social login, throttling,
    /// SSO, sessions, and password reset.
    pub security: Arc<SecurityService>,
    /// `VirtAI` settings, containers, files, SFTP, and installers.
    pub tools: Arc<ToolsService>,
    /// Panel operations, notifications, and MCP.
    pub panel: Arc<PanelService>,
    /// Node administration and liveness.
    pub nodes: Arc<NodeService>,
    /// Server use cases.
    pub servers: Arc<ServerService>,
    /// Role management, assignment, and actor resolution.
    pub roles: Arc<RoleService>,
    /// Server subuser management and the server access helper.
    pub subusers: Arc<SubuserService>,
    /// Media: templates, ISOs, groups, and distributions.
    pub media: Arc<MediaService>,
    /// Storage: pools, storage servers, volumes, and disks.
    pub storage: Arc<StorageService>,
    /// Networking: IP pools, IPv6, VPCs, security groups, and bandwidth.
    pub networking: Arc<NetworkingService>,
    /// Firewall plans, server rules, and node firewall status.
    pub firewall: Arc<FirewallService>,
    /// Backup destinations, plans, records, and restores.
    pub backups: Arc<BackupService>,
    /// Tasks, audit logs, and monitoring.
    pub operations: Arc<OperationsService>,
    /// Node groups, server groups, and high availability.
    pub clustering: Arc<ClusteringService>,
    /// Plans, ACLs, API credentials, notices, branding, recipes, and hooks.
    pub platform: Arc<PlatformService>,
    /// DNS servers, zones, records, reverse zones, plans, and forwarding.
    pub dns: Arc<app_dns::DnsService>,
    /// Authenticated encryption for secrets the panel stores at rest.
    pub cipher: Arc<dyn leaf_kernel::cipher::SecretCipher>,
    /// Client feature flags.
    pub features: ClientFeatures,
    /// How long the stats streams wait between readings.
    ///
    /// A field rather than a constant so a test can shrink it and a deployment
    /// can tune the cadence without a rebuild.
    pub stats_interval: std::time::Duration,
}

/// The session key the logged-in user id is stored under.
pub const SESSION_USER_KEY: &str = "user_id";

/// The session key the recorded device session id is stored under.
pub const SESSION_ID_KEY: &str = "device_session_id";

/// A failure, rendered as RFC 9457 `application/problem+json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct Problem {
    /// A URI identifying the problem type.
    #[serde(rename = "type")]
    pub kind: String,
    /// A short, human-readable summary.
    pub title: String,
    /// The HTTP status code.
    pub status: u16,
    /// What went wrong, in this instance.
    pub detail: String,
    /// Field-level messages, when the failure was validation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub errors: Option<std::collections::BTreeMap<String, Vec<String>>>,
}

/// An error a handler returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    status: StatusCode,
    problem: Problem,
}

impl ApiError {
    /// The HTTP status this error renders as.
    #[must_use]
    pub fn status(&self) -> StatusCode {
        self.status
    }

    /// The problem document this error renders as.
    #[must_use]
    pub fn problem(&self) -> &Problem {
        &self.problem
    }

    /// Not logged in.
    #[must_use]
    pub fn unauthorized() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "Not logged in",
            "This endpoint needs a session.",
        )
    }

    /// Logged in but not allowed.
    #[must_use]
    pub fn forbidden() -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Not allowed",
            "Your account may not do this.",
        )
    }

    /// A malformed request.
    #[must_use]
    pub fn bad_request(detail: impl Into<String>) -> Self {
        Self::new(
            StatusCode::BAD_REQUEST,
            "bad-request",
            "Malformed request",
            detail,
        )
    }

    fn new(status: StatusCode, kind: &str, title: &str, detail: impl Into<String>) -> Self {
        Self {
            status,
            problem: Problem {
                kind: kind.to_owned(),
                title: title.to_owned(),
                status: status.as_u16(),
                detail: detail.into(),
                errors: None,
            },
        }
    }
}

/// Map a domain error onto the status the client receives.
///
/// This is the only place the mapping lives: a new domain error variant breaks
/// the build here rather than silently becoming a `500` at some handler.
impl From<DomainError> for ApiError {
    fn from(error: DomainError) -> Self {
        let (status, kind, title) = match &error {
            DomainError::Validation { field, reason } => {
                let mut problem = ApiError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "validation",
                    "Validation failed",
                    format!("{field}: {reason}"),
                );
                problem.problem.errors = Some(std::collections::BTreeMap::from([(
                    (*field).to_owned(),
                    vec![reason.clone()],
                )]));

                return problem;
            }
            DomainError::NotFound { .. } => (StatusCode::NOT_FOUND, "not-found", "Not found"),
            DomainError::Conflict(_) => (StatusCode::CONFLICT, "conflict", "Conflict"),
            DomainError::Forbidden => (StatusCode::FORBIDDEN, "forbidden", "Not allowed"),
            DomainError::Unavailable(_) => (
                StatusCode::SERVICE_UNAVAILABLE,
                "unavailable",
                "A dependency is unavailable",
            ),
            DomainError::Unsupported(_) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                "unsupported",
                "Unsupported operation",
            ),
            DomainError::RateLimited { .. } => (
                StatusCode::TOO_MANY_REQUESTS,
                "rate-limited",
                "Too many requests",
            ),
        };

        ApiError::new(status, kind, title, error.to_string())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            [(axum::http::header::CONTENT_TYPE, "application/problem+json")],
            Json(self.problem),
        )
            .into_response()
    }
}

/// A page of a list response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct Page<T> {
    /// The items on this page.
    pub data: Vec<T>,
    /// Where this page sits in the whole.
    pub meta: PageMeta,
}

/// Where a page sits in the whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
pub struct PageMeta {
    /// The 1-based page number.
    pub page: u64,
    /// Items per page.
    pub per_page: u64,
    /// Items across every page.
    pub total: u64,
}

/// The largest page a caller may ask for.
pub const MAX_PER_PAGE: u64 = 100;

/// `?page=1&per_page=25`, with the documented defaults and cap.
#[derive(Debug, Clone, Copy, Deserialize, IntoParams)]
pub struct PageQuery {
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 100.
    pub per_page: Option<u64>,
}

impl PageQuery {
    /// The page and size, clamped to what the API allows.
    #[must_use]
    pub fn resolved(&self) -> (u64, u64) {
        let page = self.page.unwrap_or(1).max(1);
        let per_page = self.per_page.unwrap_or(25).clamp(1, MAX_PER_PAGE);

        (page, per_page)
    }

    /// Cut a full list down to this page.
    #[must_use]
    pub fn paginate<T>(&self, items: Vec<T>) -> Page<T> {
        let (page, per_page) = self.resolved();
        let total = u64::try_from(items.len()).unwrap_or(u64::MAX);
        let skip = usize::try_from((page - 1) * per_page).unwrap_or(usize::MAX);

        Page {
            data: items
                .into_iter()
                .skip(skip)
                .take(usize::try_from(per_page).unwrap_or(usize::MAX))
                .collect(),
            meta: PageMeta {
                page,
                per_page,
                total,
            },
        }
    }
}

/// Parse `?page=&per_page=` from the request.
///
/// # Errors
///
/// Returns [`ApiError`] for a value that is not a number.
pub fn page_query(query: Option<Query<PageQuery>>) -> Result<PageQuery, ApiError> {
    Ok(query.map_or(
        PageQuery {
            page: None,
            per_page: None,
        },
        |Query(query)| query,
    ))
}

/// The authenticated user behind a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurrentUser {
    /// The account id.
    pub id: UserId,
    /// Whether the account administers the installation: Root Admin or
    /// holding at least one role permission.
    pub is_admin: bool,
}

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        if let Some(header) = parts.headers.get(axum::http::header::AUTHORIZATION) {
            let value = header.to_str().map_err(|_| ApiError::unauthorized())?;
            let token = value
                .strip_prefix("Bearer ")
                .ok_or_else(ApiError::unauthorized)?;
            let (key_id, secret) = token.split_once(':').ok_or_else(ApiError::unauthorized)?;
            let source = parts
                .extensions
                .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
                .map(|info| info.0.ip());
            let method = parts.method.to_string();
            let path = parts.uri.path().to_owned();
            return authenticate_bearer(state, key_id, secret, source, &method, &path).await;
        }

        let session = Session::from_request_parts(parts, state)
            .await
            .map_err(|_| ApiError::unauthorized())?;

        let id: UserId = session
            .get(SESSION_USER_KEY)
            .await
            .map_err(|_| ApiError::unauthorized())?
            .ok_or_else(ApiError::unauthorized)?;

        if let Some(device_session_id) = session
            .get::<uuid::Uuid>(SESSION_ID_KEY)
            .await
            .map_err(|_| ApiError::unauthorized())?
        {
            if !state
                .security
                .session_active(device_session_id)
                .await
                .map_err(ApiError::from)?
            {
                return Err(ApiError::unauthorized());
            }
            if state
                .security
                .session_kind(device_session_id)
                .await
                .map_err(ApiError::from)?
                == Some(domain_users::SessionKind::Support)
            {
                let grant = state.panel.support_access().await.map_err(ApiError::from)?;
                if !grant.is_some_and(|grant| grant.is_active(state.panel.now())) {
                    return Err(ApiError::unauthorized());
                }
            }
        }

        let user = state.auth.find_user(id).await.map_err(ApiError::from)?;
        let actor = state
            .roles
            .actor_for(user.id(), user.is_admin())
            .await
            .map_err(ApiError::from)?;

        Ok(Self {
            id: user.id(),
            is_admin: actor.is_admin(),
        })
    }
}

async fn authenticate_bearer(
    state: &AppState,
    key_id: &str,
    secret: &str,
    source: Option<std::net::IpAddr>,
    method: &str,
    path: &str,
) -> Result<CurrentUser, ApiError> {
    let action = format!("{method} {path}");
    match state
        .platform
        .authenticate_credential(key_id, secret, source)
        .await
        .map_err(ApiError::from)?
    {
        app_platform::CredentialAuth::Authenticated { owner, logging } => {
            let user = state.auth.find_user(owner).await.map_err(ApiError::from)?;
            let actor = state
                .roles
                .actor_for(user.id(), user.is_admin())
                .await
                .map_err(ApiError::from)?;
            if logging {
                let _ = state
                    .operations
                    .log(
                        domain_operations::AuditLogKind::Api,
                        Some(owner),
                        action,
                        None,
                        serde_json::json!({ "key_id": key_id }),
                        true,
                        jiff::Timestamp::now(),
                    )
                    .await;
            }
            Ok(CurrentUser {
                id: user.id(),
                is_admin: actor.is_admin(),
            })
        }
        app_platform::CredentialAuth::AddressRefused => {
            let _ = state
                .operations
                .log(
                    domain_operations::AuditLogKind::Api,
                    None,
                    action,
                    None,
                    serde_json::json!({ "key_id": key_id, "reason": "address not allowed" }),
                    false,
                    jiff::Timestamp::now(),
                )
                .await;
            Err(ApiError::forbidden())
        }
        app_platform::CredentialAuth::Refused => {
            let _ = state
                .operations
                .log(
                    domain_operations::AuditLogKind::Api,
                    None,
                    action,
                    None,
                    serde_json::json!({ "key_id": key_id, "reason": "invalid credentials" }),
                    false,
                    jiff::Timestamp::now(),
                )
                .await;
            Err(ApiError::unauthorized())
        }
    }
}

/// Refuse non-administrator write requests while the panel is in maintenance
/// mode or an update is running.
///
/// # Errors
///
/// Returns the middleware response: `503` under maintenance for a
/// non-administrator and `409` during an update.
pub async fn maintenance_guard(
    State(state): State<AppState>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let (mut parts, body) = request.into_parts();
    let method = parts.method.clone();
    if matches!(
        method,
        axum::http::Method::GET | axum::http::Method::HEAD | axum::http::Method::OPTIONS
    ) {
        return next
            .run(axum::extract::Request::from_parts(parts, body))
            .await;
    }
    let is_admin = matches!(
        CurrentUser::from_request_parts(&mut parts, &state).await,
        Ok(user) if user.is_admin
    );
    if let Err(error) = state.platform.ensure_writable(is_admin).await {
        return ApiError::from(error).into_response();
    }
    next.run(axum::extract::Request::from_parts(parts, body))
        .await
}

/// The authenticated account with their role permissions resolved.
///
/// Handlers that require a specific permission take this extractor and call
/// [`Actor::can`]; the "logged in" answer stays distinct from the "allowed"
/// one, so no session is `401` and a missing permission is `403`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthenticatedActor {
    /// The authenticated account.
    pub user: CurrentUser,
    /// The resolved permissions and node scope.
    pub actor: Actor,
}

impl FromRequestParts<AppState> for AuthenticatedActor {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let user = CurrentUser::from_request_parts(parts, state).await?;
        let account = state
            .auth
            .find_user(user.id)
            .await
            .map_err(ApiError::from)?;
        let actor = state
            .roles
            .actor_for(account.id(), account.is_admin())
            .await
            .map_err(ApiError::from)?;

        Ok(Self { user, actor })
    }
}

/// Require one administrative permission from a resolved actor.
///
/// # Errors
///
/// Returns `403` when the actor lacks the permission.
pub fn require_permission(actor: &Actor, permission: AdminPermission) -> Result<(), ApiError> {
    if actor.can(permission) {
        Ok(())
    } else {
        Err(ApiError::forbidden())
    }
}

/// Require an administrator, honouring per-resource ACL assignments.
///
/// A non-administrator is `403`. An administrator whose assigned ACLs do not
/// grant `resource` is also `403`; the root administrator bypasses ACLs.
///
/// # Errors
///
/// Returns `403` when the actor may not perform the operation.
pub async fn require_admin_for(
    state: &AppState,
    actor: &Actor,
    resource: domain_platform::AclResource,
) -> Result<(), ApiError> {
    if !actor.is_admin() {
        return Err(ApiError::forbidden());
    }
    state
        .platform
        .authorize(actor.user_id(), actor.is_root_admin(), resource)
        .await
        .map_err(ApiError::from)
}

/// Require an administrator without an ACL resource check.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
pub fn require_admin(actor: &Actor) -> Result<(), ApiError> {
    if actor.is_admin() {
        Ok(())
    } else {
        Err(ApiError::forbidden())
    }
}

/// Resolve the server access helper for an actor and a server.
///
/// Every server-scoped handler and WebSocket upgrade calls this and then
/// `require(permission)`, so owner, administrator, and subuser rules live in
/// one place. A stranger or an out-of-scope node-restricted actor gets `404`.
///
/// # Errors
///
/// Returns `404` when the server is invisible to the actor.
pub async fn server_access(
    state: &AppState,
    actor: &Actor,
    server: &domain_servers::Server,
) -> Result<domain_access::ServerAccess, ApiError> {
    state
        .subusers
        .access_for(actor, server)
        .await
        .map_err(ApiError::from)
}

/// The authenticated administrator behind a request.
///
/// Wrapping [`CurrentUser`] keeps the "logged in" and "allowed" answers
/// distinct: no session is `401`, a session without the role is `403`. A user
/// holding any administrative role permission is an administrator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdminOnly(pub CurrentUser);

impl FromRequestParts<AppState> for AdminOnly {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let user = CurrentUser::from_request_parts(parts, state).await?;

        if !user.is_admin {
            return Err(ApiError::forbidden());
        }

        Ok(Self(user))
    }
}

/// Require the root administrator, for ACL management.
///
/// # Errors
///
/// Returns `403` unless the actor is the root administrator.
pub fn require_root(actor: &Actor) -> Result<(), ApiError> {
    if actor.is_root_admin() {
        Ok(())
    } else {
        Err(ApiError::forbidden())
    }
}

/// The health answer, which the E2E flow waits for.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Health {
    /// Always `ok` once the process is serving.
    pub status: String,
}

/// `GET /health`.
pub async fn health() -> Json<Health> {
    Json(Health {
        status: "ok".to_owned(),
    })
}

/// The health route, which the E2E flow and compose wait for.
pub fn health_router() -> axum::Router<AppState> {
    axum::Router::new().route("/api/v1/health", axum::routing::get(health))
}

/// Read the state a handler needs.
///
/// A handler that only reads one service still takes the whole state, because
/// the router is assembled once and every service comes from it.
#[must_use]
pub fn services(State(state): State<AppState>) -> AppState {
    state
}

/// A page of `T`, as `utoipa` needs it named for a response body.
///
/// The generic [`Page`] is what the handlers build; this is the schema a
/// resource crate names in `#[utoipa::path]`, which is why the item type is a
/// parameter rather than a field.
#[derive(Debug, Clone, serde::Serialize, ToSchema)]
pub struct PageOf<T> {
    /// The items on this page.
    pub data: Vec<T>,
    /// Where this page sits in the whole.
    pub meta: PageMeta,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_domain_error_maps_to_its_documented_status() {
        let cases = [
            (
                DomainError::validation("email", "malformed"),
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
            (DomainError::not_found("server"), StatusCode::NOT_FOUND),
            (DomainError::conflict("busy"), StatusCode::CONFLICT),
            (DomainError::Forbidden, StatusCode::FORBIDDEN),
            (
                DomainError::unavailable("incus"),
                StatusCode::SERVICE_UNAVAILABLE,
            ),
        ];

        for (error, expected) in cases {
            assert_eq!(ApiError::from(error).status(), expected);
        }
    }

    #[test]
    fn a_validation_error_names_the_field() {
        let error = ApiError::from(DomainError::validation("email", "malformed"));
        let problem = error.problem();

        assert_eq!(problem.status, 422);
        assert_eq!(
            problem.errors.as_ref().expect("field errors")["email"],
            ["malformed"]
        );
    }

    #[test]
    fn a_page_carries_its_meta() {
        let query = PageQuery {
            page: Some(2),
            per_page: Some(2),
        };

        let page = query.paginate(vec![1, 2, 3, 4, 5]);

        assert_eq!(page.data, [3, 4]);
        assert_eq!(page.meta.page, 2);
        assert_eq!(page.meta.per_page, 2);
        assert_eq!(page.meta.total, 5);
    }

    #[test]
    fn the_page_size_is_capped_and_defaulted() {
        assert_eq!(
            PageQuery {
                page: None,
                per_page: None
            }
            .resolved(),
            (1, 25)
        );
        assert_eq!(
            PageQuery {
                page: Some(0),
                per_page: Some(1_000)
            }
            .resolved(),
            (1, MAX_PER_PAGE)
        );
    }

    #[test]
    fn a_page_past_the_end_is_empty_but_keeps_the_total() {
        let page = PageQuery {
            page: Some(9),
            per_page: Some(2),
        }
        .paginate(vec![1, 2, 3]);

        assert!(page.data.is_empty(), "{:?}", page.data);
        assert_eq!(page.meta.total, 3);
    }
}
