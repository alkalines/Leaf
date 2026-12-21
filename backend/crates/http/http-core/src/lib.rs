//! Shared HTTP machinery: state, errors, pagination, sessions and extractors.
//!
//! Every resource crate builds its router over [`AppState`] and returns
//! [`ApiError`], so a status code is decided in one place: the domain error
//! mapping below. Handlers never spell a status themselves.

use std::sync::Arc;

use app_access::SubuserService;
pub use app_access::{ClientFeatures, RateLimitAction, RateLimitSubject};
use app_auth::AuthService;
use app_backups::BackupService;
use app_clustering::ClusteringService;
use app_databases::DatabaseService;
use app_firewall::FirewallService;
use app_installer::InstallerService;
use app_media::MediaService;
use app_networking::NetworkingService;
use app_nodes::NodeService;
use app_operations::OperationsService;
use app_platform::{PanelService, PlatformService, ToolsService};
use app_servers::ServerService;
use app_storage::StorageService;
use axum::Json;

pub mod file_tunnel;

use axum::extract::{FromRequestParts, Query, State};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use domain_access::{Permission, PermissionSet, ServerAccess};
pub use domain_nodes::{FileGrantAction, NODE_GRANT_AUDIENCE};
use domain_servers::{Server, ServerOwner};
pub use file_tunnel::{
    DEFAULT_FILE_TRANSFER_LIMIT_BYTES, FILE_FRAME_BYTES, FileTunnelHandle, FileTunnelService,
    SignedFileUrl,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use tower_sessions::Session;
use utoipa::{IntoParams, ToSchema};

/// A router harness over fakes, for the HTTP crates' own tests.
///
/// Behind the `testing` feature so it ships only to `[dev-dependencies]`, and
/// never into a binary.
#[cfg(feature = "testing")]
pub mod testing;

/// The session key the logged-in user id is stored under.
pub const SESSION_USER_KEY: &str = "user_id";
/// The session key the tracked device-session id is stored under.
pub const SESSION_DEVICE_KEY: &str = "device_session_id";
/// The session key the active organization id is stored under.
pub const SESSION_ACTIVE_ORG_KEY: &str = "active_organization_id";

/// The services every handler may use.
///
/// Concrete services, not ports: the composition root is the only place that
/// assembles adapters, and a handler needs the service's use cases, not a trait.
#[derive(Clone)]
pub struct AppState {
    /// Registration, login, 2FA and password change.
    pub auth: Arc<AuthService>,
    /// Device sessions: tracking, expiry, renaming and revocation.
    pub session_service: Arc<app_auth::SessionService>,
    /// Panel health checks.
    pub health: Arc<app_ops::HealthService>,
    /// Panel log files and their support upload.
    pub logs: Arc<app_ops::LogService>,
    /// Optional secret that protects the public health endpoint.
    pub health_secret: Option<String>,
    /// `VirtAI` settings, containers, files, SFTP, and installers.
    pub tools: Arc<ToolsService>,
    /// Panel operations, notifications, and panel security settings.
    pub panel: Arc<PanelService>,
    /// Notification delivery and per-server preferences.
    pub notifications: Arc<app_notifications::NotificationService>,
    /// Node administration and liveness.
    pub nodes: Arc<NodeService>,
    /// Egg template administration and variables.
    pub eggs: Arc<app_eggs::EggService>,
    /// Egg catalog refresh, search, and catalog/URL install.
    pub egg_catalog: Arc<app_eggs::EggCatalogService>,
    /// Server use cases.
    pub servers: Arc<ServerService>,
    /// Database hosts and server databases.
    pub databases: Arc<DatabaseService>,
    /// Server startup selection, variable editing, and resolved commands.
    pub startup: Arc<app_servers::StartupService>,
    /// Provider-facing server configuration: environment, startup, mounts, and
    /// egg process configuration.
    pub configuration: Arc<app_servers::ConfigurationService>,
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
    /// Server schedules and their tasks.
    pub schedules: Arc<app_servers::ScheduleService>,
    /// Tasks, audit logs, and monitoring.
    pub operations: Arc<OperationsService>,
    /// Audit ledger queries, recording, integrity, and reconciliation.
    pub audit: Arc<app_audit::AuditService>,
    /// Node groups, server groups, and high availability.
    pub clustering: Arc<ClusteringService>,
    /// Whether administrator actions are hidden from member activity feeds.
    pub activity_hide_admin: Arc<std::sync::atomic::AtomicBool>,
    /// Webhook configuration and delivery.
    pub webhooks: Arc<app_operations::WebhookService>,
    /// Mount administration, associations, and server mount resolution.
    pub mounts: Arc<app_mounts::MountService>,
    /// Plans, notices, email, recipes, hooks, and panel operations.
    pub platform: Arc<PlatformService>,
    /// DNS servers, zones, records, reverse zones, plans, and forwarding.
    pub dns: Arc<app_dns::DnsService>,
    /// Authenticated encryption for secrets the panel stores at rest.
    pub cipher: Arc<dyn leaf_kernel::cipher::SecretCipher>,
    /// Client feature flags.
    pub features: ClientFeatures,
    /// Per-resource rate limits for resource-consuming actions.
    pub rate_limiter: Arc<app_access::RateLimiter>,
    /// Panel-signed file grants and bounded file tunnel streams.
    pub file_tunnels: Arc<FileTunnelService>,
    /// Whether owners may edit server descriptions.
    pub editable_descriptions: bool,
    /// Server node transfer use cases.
    pub transfers: Arc<app_servers::transfer::TransferService>,
    /// Transfer records for feeds and callbacks.
    pub transfer_repo: Arc<dyn domain_servers::TransferRepository>,
    /// Role and permission use cases.
    pub access: Arc<app_access::AccessService>,
    /// Organization use cases.
    pub organizations: Arc<app_organizations::OrganizationService>,
    /// Branding and theme settings.
    pub settings: Arc<app_settings::SettingsService>,
    /// External identity providers, linking, handoff and passkeys.
    pub sso: Arc<app_sso::SsoService>,
    /// How long the stats streams wait between readings.
    pub stats_interval: std::time::Duration,
    /// The installation's two-factor requirement.
    pub two_factor_requirement: leaf_kernel::policy::TwoFactorRequirement,
    /// API key management and bearer authentication, when enabled.
    pub api_keys: Option<Arc<app_api_keys::ApiKeyService>>,
    /// The clock, for session expiry checks.
    pub clock: Arc<dyn leaf_kernel::clock::Clock>,
    /// First-run installer flow.
    pub installer: Arc<InstallerService>,
    /// Extension points contributed by enabled extensions.
    pub extensions: Arc<domain_extensions::ExtensionPointRegistry>,
    /// Extension management, hub, and host settings.
    pub extension_service: Arc<app_extensions::ExtensionService>,
}

impl AppState {
    /// Load a server and resolve the caller's access to it.
    ///
    /// The access helper combines administrative permissions, node scope,
    /// ownership or organization membership, and any subuser grant.
    ///
    /// # Errors
    ///
    /// Returns `404` when the server does not exist or is invisible to the
    /// caller, and propagates storage failures.
    pub async fn server_access(
        &self,
        user_id: UserId,
        permissions: &PermissionSet,
        server_id: ServerId,
    ) -> Result<(Server, ServerAccess), ApiError> {
        let server = self
            .servers
            .servers()
            .find_by_id(server_id)
            .await
            .map_err(ApiError::from)?
            .ok_or_else(|| ApiError::from(DomainError::not_found("server")))?;
        let allowed_nodes = self
            .access
            .allowed_node_ids(user_id)
            .await
            .map_err(ApiError::from)?;
        let subuser_permissions = self
            .subusers
            .subuser_permissions(server.id(), user_id)
            .await
            .map_err(ApiError::from)?;
        let memberships = self
            .organizations
            .memberships_of_user(user_id)
            .await
            .map_err(ApiError::from)?;
        let actor_organizations: std::collections::BTreeSet<_> = memberships
            .iter()
            .map(domain_organizations::Membership::organization_id)
            .collect();
        let (owner_id, owner_organization) = match server.owner() {
            ServerOwner::User(owner) => (Some(owner), None),
            ServerOwner::Organization(organization) => (None, Some(organization)),
        };
        let access = ServerAccess::new(
            user_id,
            permissions.clone(),
            allowed_nodes,
            owner_id,
            server.node_id(),
            subuser_permissions,
        )
        .with_organization_owner(owner_organization, actor_organizations)
        .with_read_only(self.settings.demo_mode());
        if !access.is_visible() {
            return Err(ApiError::from(DomainError::not_found("server")));
        }

        Ok((server, access))
    }

    /// The client feature flags after applying runtime settings over the
    /// configured defaults.
    #[must_use]
    pub fn effective_features(&self) -> ClientFeatures {
        let panel = self.settings.current_panel_settings();
        self.features
            .with_allocations_enabled(
                self.features.allocations_enabled() || panel.client_allocations_enabled(),
            )
            .with_databases_enabled(
                self.features.databases_enabled() && panel.client_databases_enabled(),
            )
            .with_databases_allow_random(
                self.features.databases_allow_random() && panel.client_databases_allow_random(),
            )
    }

    /// Whether owners may edit server descriptions after runtime settings.
    #[must_use]
    pub fn editable_descriptions_enabled(&self) -> bool {
        self.editable_descriptions
            && self
                .settings
                .current_panel_settings()
                .editable_server_descriptions()
    }

    /// Apply saved runtime settings to the services that read them at run
    /// time: activity hiding and per-action rate limits.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a configured policy is invalid.
    pub fn apply_panel_settings(
        &self,
        settings: &domain_settings::PanelSettings,
    ) -> Result<(), DomainError> {
        self.activity_hide_admin.store(
            settings.activity_hide_admin(),
            std::sync::atomic::Ordering::Relaxed,
        );
        for action in domain_settings::RateLimitActionSetting::ALL {
            let mapped = match action {
                domain_settings::RateLimitActionSetting::Websocket => {
                    app_access::RateLimitAction::WebsocketConnect
                }
                domain_settings::RateLimitActionSetting::AllocationCreate => {
                    app_access::RateLimitAction::AllocationCreate
                }
                domain_settings::RateLimitActionSetting::BackupRestore => {
                    app_access::RateLimitAction::BackupRestore
                }
                domain_settings::RateLimitActionSetting::DatabaseCreate => {
                    app_access::RateLimitAction::DatabaseCreate
                }
                domain_settings::RateLimitActionSetting::ScheduleCreate => {
                    app_access::RateLimitAction::ScheduleCreate
                }
                domain_settings::RateLimitActionSetting::SubuserCreate => {
                    app_access::RateLimitAction::SubuserCreate
                }
                domain_settings::RateLimitActionSetting::FilePull => {
                    app_access::RateLimitAction::FilePull
                }
            };
            let configured = settings.rate_limit(*action);
            let policy =
                app_access::RateLimitPolicy::new(configured.limit(), configured.period_seconds())?;
            self.rate_limiter.set_policy(mapped, policy);
        }
        self.extension_service.apply_settings(
            settings.extension_safe_mode(),
            settings.extension_development_mode(),
            settings.extension_import_size_limit_bytes(),
        )?;
        Ok(())
    }

    /// Whether administrator actions are hidden from member feeds.
    #[must_use]
    pub fn hide_admin_activity(&self) -> bool {
        self.activity_hide_admin
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Admit a rate-limited request or refuse it with `429`.
    ///
    /// # Errors
    ///
    /// Returns `429` when the request exceeds its action's allowance.
    pub fn check_rate_limit(
        &self,
        action: app_access::RateLimitAction,
        subject: app_access::RateLimitSubject,
        user_id: UserId,
        authorized: bool,
    ) -> Result<(), ApiError> {
        self.rate_limiter
            .check(app_access::RateLimitRequest {
                action,
                subject,
                user_id,
                authorized,
            })
            .map_err(ApiError::from)
    }
}

/// What a valid API key resolves to.
#[derive(Debug, Clone)]
pub struct ApiKeyIdentity {
    /// The user the request runs as.
    pub user_id: UserId,
    /// The effective permission scope of the key.
    pub permissions: PermissionSet,
}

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

    /// Wrong email, username, or password.
    #[must_use]
    pub fn wrong_credentials() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "Not logged in",
            "Wrong email or password.",
        )
    }

    /// Wrong or expired two-factor code.
    #[must_use]
    pub fn invalid_code() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "Not logged in",
            "Invalid or expired code.",
        )
    }

    /// An external sign-in could not be completed.
    #[must_use]
    pub fn sign_in_failed() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "Not logged in",
            "Sign-in could not be completed.",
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

    /// An upstream node failed to answer.
    #[must_use]
    pub fn bad_gateway(detail: impl Into<String>) -> Self {
        Self::new(
            StatusCode::BAD_GATEWAY,
            "bad-gateway",
            "Bad gateway",
            detail,
        )
    }

    /// A node agent could not be reached.
    #[must_use]
    pub fn unreachable(detail: impl Into<String>) -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "unreachable",
            "Node unreachable",
            detail,
        )
    }
    /// A caller exceeded a rate limit.
    #[must_use]
    pub fn too_many_requests(detail: impl Into<String>) -> Self {
        Self::new(
            StatusCode::TOO_MANY_REQUESTS,
            "rate-limited",
            "Too many requests",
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
            DomainError::NotAcceptable(_) => (
                StatusCode::NOT_ACCEPTABLE,
                "not-acceptable",
                "Not acceptable",
            ),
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
            DomainError::RateLimited { .. } | DomainError::TooManyRequests(_) => (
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
pub const MAX_PER_PAGE: u64 = 200;

/// `?page=1&per_page=25`, with the documented defaults and cap.
#[derive(Debug, Clone, Copy, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PageQuery {
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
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
/// The direction a collection is sorted in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDirection {
    /// Smallest or earliest first.
    Asc,
    /// Largest or latest first.
    Desc,
}

impl SortDirection {
    /// Parse `asc` or `desc`; an absent value is ascending.
    ///
    /// # Errors
    ///
    /// Returns `422` for any other value.
    pub fn parse(text: Option<&str>) -> Result<Self, ApiError> {
        match text.map(str::trim).filter(|value| !value.is_empty()) {
            None | Some("asc") => Ok(Self::Asc),
            Some("desc") => Ok(Self::Desc),
            Some(other) => Err(ApiError::from(DomainError::validation(
                "direction",
                format!("unknown sort direction `{other}`"),
            ))),
        }
    }

    /// Apply the direction to an ordering.
    #[must_use]
    pub fn apply(self, ordering: std::cmp::Ordering) -> std::cmp::Ordering {
        match self {
            Self::Asc => ordering,
            Self::Desc => ordering.reverse(),
        }
    }
}

/// Resolve the sort key of a collection request.
///
/// # Errors
///
/// Returns `422` for a key outside `allowed`.
pub fn resolve_sort<'a>(
    sort: Option<&'a str>,
    default: &'a str,
    allowed: &[&'a str],
) -> Result<&'a str, ApiError> {
    let key = sort
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(default);
    if allowed.contains(&key) {
        Ok(key)
    } else {
        Err(ApiError::from(DomainError::validation(
            "sort",
            format!("unknown sort key `{key}`"),
        )))
    }
}

/// Sort items in place by a string key, honoring the direction.
pub fn sort_strings<T, F>(items: &mut [T], direction: SortDirection, mut key: F)
where
    F: FnMut(&T) -> String,
{
    items.sort_by(|left, right| direction.apply(key(left).cmp(&key(right))));
}

/// Normalize a text filter to lowercase, treating blanks as absent.
#[must_use]
pub fn text_filter(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_lowercase)
}

/// Whether `value` contains the normalized `filter`, when one is set.
#[must_use]
pub fn text_matches(value: &str, filter: Option<&str>) -> bool {
    filter.is_none_or(|needle| value.to_lowercase().contains(needle))
}

/// The largest number of rules one request may carry.
pub const MAX_FILTER_RULES: usize = 10;

/// The longest filter value one request may carry.
pub const MAX_FILTER_VALUE_LEN: usize = 200;

/// One structured advanced-search operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FilterOperator {
    /// Equal, ignoring case for text values.
    Eq,
    /// Not equal, ignoring case for text values.
    Ne,
    /// Contains the value, ignoring case.
    Contains,
    /// Starts with the value, ignoring case.
    StartsWith,
    /// Greater than the value.
    Gt,
    /// Greater than or equal to the value.
    Gte,
    /// Less than the value.
    Lt,
    /// Less than or equal to the value.
    Lte,
}

/// How a group's rules combine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FilterCombinator {
    /// Every rule must match.
    And,
    /// At least one rule must match.
    Or,
}

/// One rule in a structured advanced-search filter.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, ToSchema)]
pub struct FilterRule {
    /// The endpoint's allowlisted field key.
    pub field: String,
    /// The operator the endpoint allows for that field.
    pub op: FilterOperator,
    /// The value the rule compares against.
    pub value: String,
}

/// A group of structured advanced-search rules.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, ToSchema)]
pub struct FilterGroup {
    /// Whether every rule or any rule must match.
    pub combinator: FilterCombinator,
    /// The rules to apply.
    pub rules: Vec<FilterRule>,
}

impl FilterRule {
    /// Whether this rule matches a text value, ignoring case.
    #[must_use]
    pub fn matches_text(&self, actual: &str) -> bool {
        let actual = actual.to_lowercase();
        let expected = self.value.to_lowercase();

        match self.op {
            FilterOperator::Eq => actual == expected,
            FilterOperator::Ne => actual != expected,
            FilterOperator::Contains => actual.contains(&expected),
            FilterOperator::StartsWith => actual.starts_with(&expected),
            FilterOperator::Gt => actual > expected,
            FilterOperator::Gte => actual >= expected,
            FilterOperator::Lt => actual < expected,
            FilterOperator::Lte => actual <= expected,
        }
    }

    /// Whether this rule matches a serialized JSON value.
    #[must_use]
    pub fn matches_json(&self, value: &Value) -> bool {
        match value {
            Value::Null => false,
            Value::String(text) => self.matches_text(text),
            Value::Bool(flag) => self.matches_text(if *flag { "true" } else { "false" }),
            Value::Number(number) => self.matches_text(&number.to_string()),
            Value::Array(items) => items.iter().any(|item| self.matches_json(item)),
            Value::Object(map) => map.values().any(|item| self.matches_json(item)),
        }
    }
}

impl FilterGroup {
    /// Reject rules outside the endpoint's field and operator allowlist.
    ///
    /// # Errors
    ///
    /// Returns a validation error for an unknown field, a disallowed operator,
    /// an empty value, or a value that is too long.
    pub fn validate(&self, fields: &[(&str, &[FilterOperator])]) -> Result<(), ApiError> {
        if self.rules.len() > MAX_FILTER_RULES {
            return Err(ApiError::from(DomainError::validation(
                "filter",
                format!("at most {MAX_FILTER_RULES} rules are allowed"),
            )));
        }

        for rule in &self.rules {
            let Some((_, operators)) = fields.iter().find(|(field, _)| *field == rule.field) else {
                return Err(ApiError::from(DomainError::validation(
                    "filter",
                    format!("unknown field {}", rule.field),
                )));
            };

            if !operators.contains(&rule.op) {
                return Err(ApiError::from(DomainError::validation(
                    "filter",
                    format!("unsupported operator for {}", rule.field),
                )));
            }

            if rule.value.trim().is_empty() || rule.value.len() > MAX_FILTER_VALUE_LEN {
                return Err(ApiError::from(DomainError::validation(
                    "filter",
                    format!("invalid value for {}", rule.field),
                )));
            }
        }

        Ok(())
    }

    /// Whether the extracted field values satisfy the group.
    #[must_use]
    pub fn matches(&self, value: impl Fn(&FilterRule) -> Option<String>) -> bool {
        let matches =
            |rule: &FilterRule| value(rule).is_some_and(|actual| rule.matches_text(&actual));

        match self.combinator {
            FilterCombinator::And => self.rules.iter().all(matches),
            FilterCombinator::Or => self.rules.iter().any(matches),
        }
    }

    /// Whether a serialized view satisfies the group.
    ///
    /// Field keys are dotted paths into the serialized view, so nested values
    /// such as `resources.cores` can be filtered without exposing SQL.
    #[must_use]
    pub fn matches_value(&self, value: &Value) -> bool {
        let matches = |rule: &FilterRule| {
            let actual = rule
                .field
                .split('.')
                .try_fold(value, |current, part| current.get(part));
            actual.is_some_and(|actual| rule.matches_json(actual))
        };

        match self.combinator {
            FilterCombinator::And => self.rules.iter().all(matches),
            FilterCombinator::Or => self.rules.iter().any(matches),
        }
    }
}

/// Deserialize an optional query number, treating a blank value as absent.
///
/// # Errors
///
/// Returns a serde error when the value is present and not a `u64`.
fn deserialize_optional_u64<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<String>::deserialize(deserializer)?;
    match raw.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(text) => text
            .parse::<u64>()
            .map(Some)
            .map_err(serde::de::Error::custom),
    }
}

/// `?page=1&per_page=25&search=text&filter=...`: a page request with an optional
/// search term and structured advanced-search rules.
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchPageQuery {
    /// The 1-based page number.
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub page: Option<u64>,
    /// Items per page, at most 200.
    #[serde(default, deserialize_with = "deserialize_optional_u64")]
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the resource's label fields.
    pub search: Option<String>,
    /// URL-encoded JSON describing a [`FilterGroup`].
    pub filter: Option<String>,
}

impl SearchPageQuery {
    /// The page request on its own.
    #[must_use]
    pub fn page_query(&self) -> PageQuery {
        PageQuery {
            page: self.page,
            per_page: self.per_page,
        }
    }

    /// Assemble the shared search and page view from an endpoint's own query
    /// fields.
    #[must_use]
    pub fn from_parts(
        page: Option<u64>,
        per_page: Option<u64>,
        search: Option<&str>,
        filter: Option<&str>,
    ) -> Self {
        Self {
            page,
            per_page,
            search: search.map(str::to_owned),
            filter: filter.map(str::to_owned),
        }
    }

    /// The parsed advanced-search group, when one was sent.
    ///
    /// # Errors
    ///
    /// Returns a validation error when the document is malformed, carries too
    /// many rules, or contains an empty or oversized value.
    pub fn filter_group(&self) -> Result<Option<FilterGroup>, ApiError> {
        let Some(raw) = self
            .filter
            .as_deref()
            .map(str::trim)
            .filter(|raw| !raw.is_empty())
        else {
            return Ok(None);
        };
        let group: FilterGroup = serde_json::from_str(raw).map_err(|_| {
            ApiError::from(DomainError::validation(
                "filter",
                "malformed filter document",
            ))
        })?;

        if group.rules.len() > MAX_FILTER_RULES {
            return Err(ApiError::from(DomainError::validation(
                "filter",
                format!("at most {MAX_FILTER_RULES} rules are allowed"),
            )));
        }
        for rule in &group.rules {
            if rule.value.trim().is_empty() || rule.value.len() > MAX_FILTER_VALUE_LEN {
                return Err(ApiError::from(DomainError::validation(
                    "filter",
                    format!("invalid value for {}", rule.field),
                )));
            }
        }

        Ok(Some(group))
    }

    /// The trimmed lowercase search term, absent when empty.
    #[must_use]
    pub fn term(&self) -> Option<String> {
        self.search
            .as_deref()
            .map(str::trim)
            .filter(|term| !term.is_empty())
            .map(str::to_lowercase)
    }

    /// Keep the items whose label contains the search term, ignoring case.
    #[must_use]
    pub fn matching<T>(&self, items: Vec<T>, label: impl Fn(&T) -> String) -> Vec<T> {
        let Some(term) = self.term() else {
            return items;
        };

        items
            .into_iter()
            .filter(|item| label(item).to_lowercase().contains(&term))
            .collect()
    }

    /// Keep the matching items and cut the result down to this page.
    ///
    /// A structured filter is matched against each serialized view, so the
    /// filter can only narrow the rows the endpoint already authorized.
    #[must_use]
    pub fn filter_and_paginate<T: Serialize>(
        &self,
        items: Vec<T>,
        label: impl Fn(&T) -> String,
    ) -> Page<T> {
        let matching = self.matching(items, label);
        let filtered = match self.filter_group() {
            Ok(Some(group)) => matching
                .into_iter()
                .filter(|item| {
                    serde_json::to_value(item).is_ok_and(|value| group.matches_value(&value))
                })
                .collect(),
            Ok(None) => matching,
            Err(_) => Vec::new(),
        };

        self.page_query().paginate(filtered)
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
///
/// Carries the resolved permission set and whether the account administers the
/// installation, so handlers gate on a permission without a second lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrentUser {
    /// The account id.
    pub id: UserId,
    /// Whether the account administers the installation: Root Admin or
    /// holding at least one role permission.
    pub is_admin: bool,
    /// The account's effective permissions.
    pub permissions: PermissionSet,
    /// The API key used, when the identity came from one.
    pub token_id: Option<leaf_kernel::id::ApiKeyId>,
    /// The organization the token belongs to, when organization-owned.
    pub token_organization_id: Option<leaf_kernel::id::OrganizationId>,
    /// The audit actor, client details, and correlation for this request.
    pub audit: domain_audit::AuditContext,
}

impl CurrentUser {
    /// Whether the caller holds `permission`.
    #[must_use]
    pub fn allows(&self, permission: Permission) -> bool {
        self.permissions.allows(permission)
    }

    /// Require `permission`, refusing with `403` when absent.
    ///
    /// # Errors
    ///
    /// Returns `403` when the caller lacks the permission.
    pub fn require(&self, permission: Permission) -> Result<(), ApiError> {
        if self.allows(permission) {
            Ok(())
        } else {
            Err(ApiError::forbidden())
        }
    }

    /// Load a server and resolve this caller's access to it.
    ///
    /// # Errors
    ///
    /// Returns `404` when the server does not exist or is invisible.
    pub async fn server_access(
        &self,
        state: &AppState,
        server_id: ServerId,
    ) -> Result<(Server, ServerAccess), ApiError> {
        state
            .server_access(self.id, &self.permissions, server_id)
            .await
    }
}

/// The identity a handler acts as, resolved from a session cookie or a bearer
/// API key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    /// The acting user.
    pub user_id: UserId,
    /// The acting permissions.
    pub permissions: PermissionSet,
    /// Whether the identity came from an API key.
    pub from_api_key: bool,
    /// The API key used, when the identity came from one.
    pub token_id: Option<leaf_kernel::id::ApiKeyId>,
    /// The organization the token belongs to, when organization-owned.
    pub token_organization_id: Option<leaf_kernel::id::OrganizationId>,
    /// The audit actor, client details, and correlation for this request.
    pub audit: domain_audit::AuditContext,
}

impl Actor {
    /// Whether the actor holds `permission`.
    #[must_use]
    pub fn allows(&self, permission: Permission) -> bool {
        self.permissions.allows(permission)
    }

    /// Require `permission`, refusing with `403` when absent.
    ///
    /// # Errors
    ///
    /// Returns `403` when the permission is absent.
    pub fn require(&self, permission: Permission) -> Result<(), ApiError> {
        if self.allows(permission) {
            Ok(())
        } else {
            Err(ApiError::forbidden())
        }
    }

    /// Whether the identity came from an API key.
    #[must_use]
    pub fn from_api_key(&self) -> bool {
        self.from_api_key
    }
    /// Whether the actor is a Root Admin.
    #[must_use]
    pub fn is_root_admin(&self) -> bool {
        self.permissions.is_root_admin()
    }

    /// Whether the actor holds any administrative permission.
    #[must_use]
    pub fn is_admin(&self) -> bool {
        self.permissions.is_admin()
    }

    /// Load a server and resolve this actor's access to it.
    ///
    /// # Errors
    ///
    /// Returns `404` when the server does not exist or is invisible.
    pub async fn server_access(
        &self,
        state: &AppState,
        server_id: ServerId,
    ) -> Result<(Server, ServerAccess), ApiError> {
        state
            .server_access(self.user_id, &self.permissions, server_id)
            .await
    }
}

impl Actor {
    /// The audit context for this request.
    #[must_use]
    pub fn audit(&self) -> domain_audit::AuditContext {
        self.audit.clone()
    }
}

impl CurrentUser {
    /// The audit context for this request.
    #[must_use]
    pub fn audit(&self) -> domain_audit::AuditContext {
        self.audit.clone()
    }
}

fn audit_context(actor: domain_audit::Actor, parts: &Parts) -> domain_audit::AuditContext {
    let ip = parts
        .extensions
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|info| info.0.ip().to_string());
    let user_agent = parts
        .headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    domain_audit::AuditContext::from_actor(actor).with_client(ip, user_agent)
}

fn role_label(permissions: &PermissionSet) -> Option<&'static str> {
    if permissions.is_root_admin() {
        Some("root admin")
    } else if permissions.is_admin() {
        Some("admin")
    } else {
        None
    }
}

/// Resolve the caller from a bearer key or a session cookie.
///
/// A bearer key and a session cookie are never combined: presenting a bearer
/// credential selects the API-key path exclusively.
///
/// # Errors
///
/// Returns `401` without a valid credential, `403` for a covered account that
/// has not enrolled two-factor, and `403` for a key outside its allowlist.
#[expect(
    clippy::too_many_lines,
    reason = "the extractor resolves API-key and session credentials in one place"
)]
pub async fn resolve_actor(parts: &mut Parts, state: &AppState) -> Result<Actor, ApiError> {
    if let Some(authorization) = parts
        .headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        && let Some(secret) = authorization.strip_prefix("Bearer ")
    {
        let Some(keys) = &state.api_keys else {
            return Err(ApiError::unauthorized());
        };
        // Without a known client address a restricted key cannot match its
        // allowlist; an unrestricted key ignores the address entirely.
        let ip = parts
            .extensions
            .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
            .map_or(
                std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED),
                |info| info.0.ip(),
            );
        let authenticated = keys
            .authenticate(secret, ip)
            .await
            .map_err(|error| match error {
                app_api_keys::AuthError::Unauthenticated => ApiError::unauthorized(),
                app_api_keys::AuthError::Forbidden => ApiError::forbidden(),
                app_api_keys::AuthError::Store(error) => ApiError::from(error),
            })?;
        let user_id = match authenticated.owner {
            domain_api_keys::KeyOwner::User(id) => id,
            domain_api_keys::KeyOwner::Organization(_) => authenticated.key.created_by(),
        };
        let label = state.auth.find_user(user_id).await.ok().map_or_else(
            || user_id.to_string(),
            |user| user.email().as_str().to_owned(),
        );
        let token_organization_id = match authenticated.owner {
            domain_api_keys::KeyOwner::Organization(organization_id) => Some(organization_id),
            domain_api_keys::KeyOwner::User(_) => None,
        };
        return Ok(Actor {
            user_id,
            permissions: authenticated.effective_scope.clone(),
            from_api_key: true,
            token_id: Some(authenticated.key.id()),
            token_organization_id,
            audit: audit_context(
                domain_audit::Actor::user_with_token(
                    user_id,
                    label,
                    role_label(&authenticated.effective_scope),
                    authenticated.key.id(),
                ),
                parts,
            ),
        });
    }

    let session = Session::from_request_parts(parts, state)
        .await
        .map_err(|_| ApiError::unauthorized())?;

    let id: UserId = session
        .get(SESSION_USER_KEY)
        .await
        .map_err(|_| ApiError::unauthorized())?
        .ok_or_else(ApiError::unauthorized)?;

    let device: leaf_kernel::id::SessionId = session
        .get(SESSION_DEVICE_KEY)
        .await
        .map_err(|_| ApiError::unauthorized())?
        .ok_or_else(ApiError::unauthorized)?;

    let tracked = state
        .session_service
        .authenticate(device)
        .await
        .map_err(|_| ApiError::unauthorized())?;
    if tracked.user_id() != id {
        return Err(ApiError::unauthorized());
    }

    let user = state.auth.find_user(id).await.map_err(ApiError::from)?;
    let permissions = state
        .access
        .permissions_of(user.id())
        .await
        .map_err(ApiError::from)?;

    let covered = state.two_factor_requirement.covers(permissions.is_admin());
    let enrolled = user.totp_secret().is_some() || user.email_mfa_enabled();
    if covered && !enrolled && !two_factor_setup_path(parts) {
        return Err(ApiError::forbidden());
    }

    Ok(Actor {
        user_id: user.id(),
        permissions: permissions.clone(),
        from_api_key: false,
        token_id: None,
        token_organization_id: None,
        audit: audit_context(
            domain_audit::Actor::user(
                user.id(),
                user.email().as_str().to_owned(),
                role_label(&permissions),
                domain_audit::AuthMethod::Session,
            ),
            parts,
        ),
    })
}

/// Whether the request targets an endpoint a covered, unenrolled account may
/// still use: two-factor setup, reading self, and logout.
fn two_factor_setup_path(parts: &Parts) -> bool {
    let path = parts.uri.path();
    path.starts_with("/api/v1/users/me/two-factor")
        || path == "/api/v1/sessions/current"
        || path == "/api/v1/users/me"
}

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let actor = resolve_actor(parts, state).await?;

        Ok(Self {
            id: actor.user_id,
            is_admin: actor.permissions.is_admin(),
            permissions: actor.permissions,
            token_id: actor.token_id,
            token_organization_id: actor.token_organization_id,
            audit: actor.audit,
        })
    }
}

impl FromRequestParts<AppState> for Actor {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        resolve_actor(parts, state).await
    }
}

/// The authenticated administrator behind a request.
///
/// Wrapping [`CurrentUser`] keeps the "logged in" and "allowed" answers
/// distinct: no session is `401`, a session without an administrative
/// permission is `403`.
#[derive(Debug, Clone, PartialEq, Eq)]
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

/// Requires an authenticated actor, which a handler then checks with
/// [`Actor::require`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequirePermission(pub Actor);

impl RequirePermission {
    /// Require `permission` from the wrapped actor.
    ///
    /// # Errors
    ///
    /// Returns `403` when the permission is absent.
    pub fn require(&self, permission: Permission) -> Result<(), ApiError> {
        self.0.require(permission)
    }
}

impl FromRequestParts<AppState> for RequirePermission {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        Ok(Self(resolve_actor(parts, state).await?))
    }
}

/// The health answer, which the E2E flow waits for.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Health {
    /// Always `ok` once the process is serving.
    pub status: String,
}

/// `GET /health`: whether the panel process is serving.
#[utoipa::path(
    get,
    path = "/api/v1/health",
    operation_id = "health",
    responses((status = 200, body = Health))
)]
pub async fn health() -> Json<Health> {
    Json(Health {
        status: "ok".to_owned(),
    })
}

/// The health route, which the E2E flow and compose wait for.
pub fn health_router() -> axum::Router<AppState> {
    axum::Router::new().route("/api/v1/health", axum::routing::get(health))
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(paths(health), components(schemas(Health)))]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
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
    let bypass = parts
        .headers
        .get("x-maintenance-bypass")
        .and_then(|value| value.to_str().ok())
        .map(ToOwned::to_owned);
    if let Some(token) = bypass
        && state
            .platform
            .maintenance_bypass_valid(&token)
            .await
            .is_ok_and(|valid| valid)
    {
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

/// Record an administrative audit entry for `actor` with `event`, `subject`,
/// optional `changes`, and `properties`.
///
/// # Errors
///
/// Propagates storage failures.
pub async fn record_admin_audit(
    state: &AppState,
    actor: &Actor,
    event: domain_audit::AuditEvent,
    subject: domain_audit::AuditSubject,
    changes: Vec<domain_audit::FieldChange>,
    properties: serde_json::Value,
) -> Result<(), ApiError> {
    let draft = actor
        .audit()
        .draft(event, state.clock.now())
        .with_outcome(domain_audit::AuditOutcome::Success)
        .with_subject(subject)
        .with_changes(changes)
        .with_properties(properties);
    state.audit.record(&draft).await.map_err(ApiError::from)?;
    Ok(())
}

/// Record an operational activity entry for a server action.
///
/// # Errors
///
/// Propagates storage failures.
pub async fn record_server_activity(
    state: &AppState,
    audit: &domain_audit::AuditContext,
    event: domain_audit::AuditEvent,
    server_id: ServerId,
    properties: serde_json::Value,
) -> Result<(), ApiError> {
    let draft = audit
        .activity(event, state.clock.now())
        .with_server(server_id)
        .with_subject(domain_audit::AuditSubject::server(server_id, None))
        .with_properties(properties);
    state
        .audit
        .record_activity(&draft)
        .await
        .map_err(ApiError::from)?;
    Ok(())
}

/// Build the server service actor for an authenticated request.
///
/// # Errors
///
/// Propagates organization membership and node-visibility lookup failures.
pub async fn server_actor_for(
    state: &AppState,
    user_id: UserId,
    is_admin: bool,
    access_token: Option<leaf_kernel::id::ApiKeyId>,
) -> Result<app_servers::service::Actor, ApiError> {
    let memberships = state
        .organizations
        .memberships_of_user(user_id)
        .await
        .map_err(ApiError::from)?;
    let audit = match access_token {
        Some(token) => domain_audit::AuditContext::from_actor(
            domain_audit::Actor::user_with_token(user_id, user_id.to_string(), None, token),
        ),
        None => domain_audit::AuditContext::user(user_id),
    };
    Ok(app_servers::service::Actor {
        user_id,
        is_admin,
        organizations: memberships
            .into_iter()
            .map(|membership| (membership.organization_id(), membership.role()))
            .collect(),
        allowed_nodes: state
            .access
            .allowed_node_ids(user_id)
            .await
            .map_err(ApiError::from)?,
        server_access: None,
        access_token,
        audit,
    })
}

/// Build the server service actor for a request actor.
///
/// # Errors
///
/// Propagates organization membership and node-visibility lookup failures.
pub async fn server_actor(
    state: &AppState,
    actor: &Actor,
) -> Result<app_servers::service::Actor, ApiError> {
    server_actor_for(state, actor.user_id, actor.is_admin(), actor.token_id).await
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
            (
                DomainError::TooManyRequests("slow down".to_owned()),
                StatusCode::TOO_MANY_REQUESTS,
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

    #[test]
    fn a_search_term_filters_before_paging_and_counts_matches() {
        let query = SearchPageQuery {
            page: Some(1),
            per_page: Some(1),
            search: Some("  WEB  ".to_owned()),
            filter: None,
        };

        let page = query.filter_and_paginate(
            vec!["web-1".to_owned(), "db-1".to_owned(), "web-2".to_owned()],
            std::clone::Clone::clone,
        );

        assert_eq!(page.data, ["web-1"]);
        assert_eq!(page.meta.total, 2);
    }

    #[test]
    fn a_blank_search_term_keeps_every_item() {
        let query = SearchPageQuery {
            search: Some("   ".to_owned()),
            ..SearchPageQuery::default()
        };

        let matching = query.matching(vec![1, 2, 3], std::string::ToString::to_string);

        assert_eq!(matching, [1, 2, 3]);
    }
    #[test]
    fn a_structured_filter_validates_its_fields_and_operators() {
        let query = SearchPageQuery {
            filter: Some(
                r#"{"combinator":"and","rules":[{"field":"state","op":"eq","value":"running"}]}"#
                    .to_owned(),
            ),
            ..SearchPageQuery::default()
        };
        let group = query
            .filter_group()
            .expect("a valid document")
            .expect("a group");
        let fields: &[(&str, &[FilterOperator])] = &[("state", &[FilterOperator::Eq])];

        group
            .validate(fields)
            .expect("the allowlisted field is accepted");

        let unknown = FilterGroup {
            combinator: FilterCombinator::And,
            rules: vec![FilterRule {
                field: "password".to_owned(),
                op: FilterOperator::Eq,
                value: "secret".to_owned(),
            }],
        };
        assert_eq!(
            unknown
                .validate(fields)
                .expect_err("unknown fields fail")
                .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );

        let wrong_operator = FilterGroup {
            combinator: FilterCombinator::And,
            rules: vec![FilterRule {
                field: "state".to_owned(),
                op: FilterOperator::Contains,
                value: "run".to_owned(),
            }],
        };
        assert_eq!(
            wrong_operator
                .validate(fields)
                .expect_err("disallowed operators fail")
                .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }

    #[test]
    fn a_structured_filter_matches_values_and_combines_rules() {
        let group = FilterGroup {
            combinator: FilterCombinator::Or,
            rules: vec![
                FilterRule {
                    field: "state".to_owned(),
                    op: FilterOperator::Eq,
                    value: "RUNNING".to_owned(),
                },
                FilterRule {
                    field: "state".to_owned(),
                    op: FilterOperator::Eq,
                    value: "stopped".to_owned(),
                },
            ],
        };

        assert!(group.matches(|rule| { (rule.field == "state").then(|| "running".to_owned()) }));
        assert!(
            !group.matches(|rule| { (rule.field == "state").then(|| "provisioning".to_owned()) })
        );
    }

    #[test]
    fn a_malformed_filter_document_is_rejected() {
        let query = SearchPageQuery {
            filter: Some("not json".to_owned()),
            ..SearchPageQuery::default()
        };

        assert_eq!(
            query
                .filter_group()
                .expect_err("malformed JSON fails")
                .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    #[test]
    fn a_structured_filter_matches_serialized_views() {
        let group = FilterGroup {
            combinator: FilterCombinator::And,
            rules: vec![
                FilterRule {
                    field: "resources.cores".to_owned(),
                    op: FilterOperator::Eq,
                    value: "4".to_owned(),
                },
                FilterRule {
                    field: "roles".to_owned(),
                    op: FilterOperator::Contains,
                    value: "admin".to_owned(),
                },
            ],
        };
        let value = serde_json::json!({
            "name": "plan",
            "resources": { "cores": 4 },
            "roles": ["user", "admin"],
        });

        assert!(group.matches_value(&value));
        assert!(!group.matches_value(&serde_json::json!({
            "name": "plan",
            "resources": { "cores": 2 },
            "roles": ["user"],
        })));
    }

    #[test]
    fn a_structured_filter_pages_serialized_items() {
        let query = SearchPageQuery {
            page: Some(1),
            per_page: Some(10),
            filter: Some(
                r#"{"combinator":"and","rules":[{"field":"status","op":"eq","value":"running"}]}"#
                    .to_owned(),
            ),
            ..SearchPageQuery::default()
        };
        let page = query.filter_and_paginate(
            vec![
                serde_json::json!({"name": "one", "status": "running"}),
                serde_json::json!({"name": "two", "status": "stopped"}),
            ],
            |item| item["name"].as_str().unwrap_or_default().to_owned(),
        );

        assert_eq!(page.meta.total, 1);
        assert_eq!(page.data[0]["name"], "one");
    }
}
