//! `/templates`, `/isos`, `/media-groups`, `/distributions`: the media library.

use app_media::{NewIso, NewTemplate};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::get as route_get;
use axum::{Json, Router};
use domain_media::{
    Architecture, Distribution, DistributionId, Iso, IsoId, MediaGroup, MediaGroupId, MediaSource,
    Template, TemplateFormat, TemplateId,
};
use http_core::{ApiError, AppState, AuthenticatedActor, Page, PageQuery, require_admin_for};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// One template as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct TemplateView {
    /// The template id.
    pub id: String,
    /// The display name.
    pub name: String,
    /// The description.
    pub description: String,
    /// The distribution name.
    pub distribution: String,
    /// The version.
    pub version: String,
    /// The target architecture.
    pub architecture: String,
    /// The image format.
    pub format: String,
    /// The status.
    pub status: String,
    /// Whether the template is enabled.
    pub enabled: bool,
    /// Whether the template is available on any node.
    pub available: bool,
}

/// What an administrator posts to register a template.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateTemplate {
    /// The display name.
    pub name: String,
    /// The distribution name.
    pub distribution: String,
    /// The version.
    pub version: String,
    /// The target architecture.
    pub architecture: String,
    /// The image format.
    pub format: String,
    /// The source URL or path.
    pub source: String,
    /// Whether the source is a URL (`url`) or a file (`file`).
    pub source_kind: String,
    /// The optional description.
    #[serde(default)]
    pub description: String,
}

/// What an administrator changes about a template.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateTemplate {
    /// A new name.
    pub name: Option<String>,
    /// A new description.
    pub description: Option<String>,
    /// A new distribution.
    pub distribution: Option<String>,
    /// A new version.
    pub version: Option<String>,
    /// A new architecture.
    pub architecture: Option<String>,
}

/// One ISO as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct IsoView {
    /// The ISO id.
    pub id: String,
    /// The display name.
    pub name: String,
    /// The distribution.
    pub distribution: String,
    /// The architecture.
    pub architecture: String,
    /// The status.
    pub status: String,
    /// Whether the ISO is personal.
    pub personal: bool,
    /// The size in bytes once known.
    pub size_bytes: u64,
}

/// What a caller posts to register an ISO.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateIso {
    /// The display name.
    pub name: String,
    /// The distribution.
    pub distribution: String,
    /// The architecture.
    pub architecture: String,
    /// The source URL or path.
    pub source: String,
    /// Whether the source is a URL (`url`) or a file (`file`).
    pub source_kind: String,
}

/// One media group as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MediaGroupView {
    /// The group id.
    pub id: String,
    /// The group name.
    pub name: String,
    /// The number of members.
    pub member_count: usize,
}

/// What an administrator posts to create a media group.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateMediaGroup {
    /// The group name.
    pub name: String,
}

/// One distribution as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DistributionView {
    /// The distribution id.
    pub id: String,
    /// The display name.
    pub name: String,
    /// The version.
    pub version: String,
    /// The OS family.
    pub family: String,
    /// The architecture.
    pub architecture: String,
}

/// What an administrator posts to create a distribution.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateDistribution {
    /// The display name.
    pub name: String,
    /// The version.
    pub version: String,
    /// The OS family.
    pub family: String,
    /// The architecture.
    pub architecture: String,
}

/// `GET /templates`: the templates visible to the caller.
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(
    get,
    path = "/api/v1/templates",
    operation_id = "listTemplates",
    responses((status = 200, body = http_core::PageOf<TemplateView>), (status = 401, description = "no session"))
)]
pub async fn list_templates(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    query: Query<TemplateQuery>,
) -> Result<Json<Page<TemplateView>>, ApiError> {
    let architecture = match query.architecture.as_deref() {
        Some(text) => Some(text.parse::<Architecture>().map_err(ApiError::from)?),
        None => None,
    };
    let node = match query.node_id.as_deref() {
        Some(text) => Some(
            text.parse::<NodeId>()
                .map_err(|_| ApiError::bad_request("malformed node id"))?,
        ),
        None => None,
    };
    let viewer = if actor.is_admin() {
        None
    } else {
        Some(actor.user_id())
    };
    let templates = state
        .media
        .list_templates(viewer, query.distribution.as_deref(), architecture, node)
        .await
        .map_err(ApiError::from)?;
    let views = templates.iter().map(template_view).collect();

    Ok(Json(query.page.paginate(views)))
}

/// The list filters of `GET /templates`.
#[derive(Debug, Clone, Deserialize)]
pub struct TemplateQuery {
    /// Filter by distribution.
    pub distribution: Option<String>,
    /// Filter by architecture.
    pub architecture: Option<String>,
    /// Filter by node availability.
    pub node_id: Option<String>,
    /// The page to read.
    #[serde(flatten)]
    pub page: PageQuery,
}

/// `POST /templates`: register a template.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `409` for a duplicate filename, and
/// `422` for invalid fields.
#[utoipa::path(
    post,
    path = "/api/v1/templates",
    operation_id = "createTemplate",
    request_body = CreateTemplate,
    responses((status = 201, body = TemplateView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn create_template(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Json(request): Json<CreateTemplate>,
) -> Result<(StatusCode, Json<TemplateView>), ApiError> {
    require_admin_for(&state, &actor, domain_platform::AclResource::Media).await?;
    let template = state
        .media
        .create_template(NewTemplate {
            name: request.name,
            distribution: request.distribution,
            version: request.version,
            architecture: request.architecture.parse().map_err(ApiError::from)?,
            format: request
                .format
                .parse::<TemplateFormat>()
                .map_err(ApiError::from)?,
            source: parse_source(&request.source_kind, request.source)?,
            description: request.description,
            media_group: None,
            distribution_id: None,
        })
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::CREATED, Json(template_view(&template))))
}

/// `PATCH /templates/{id}`: edit template metadata.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown template, and
/// `422` for invalid fields.
#[utoipa::path(
    patch,
    path = "/api/v1/templates/{id}",
    operation_id = "updateTemplate",
    request_body = UpdateTemplate,
    params(("id" = String, description = "The template id")),
    responses((status = 200, body = TemplateView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn update_template(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(changes): Json<UpdateTemplate>,
) -> Result<Json<TemplateView>, ApiError> {
    require_admin_for(&state, &actor, domain_platform::AclResource::Media).await?;
    let id: TemplateId = id.parse().map_err(ApiError::from)?;
    let current = state
        .media
        .list_templates(None, None, None, None)
        .await
        .map_err(ApiError::from)?
        .into_iter()
        .find(|template| template.id() == id)
        .ok_or_else(|| ApiError::from(DomainError::not_found("template")))?;
    let architecture = match changes.architecture {
        Some(text) => text.parse().map_err(ApiError::from)?,
        None => current.architecture(),
    };
    let template = state
        .media
        .edit_template(
            id,
            changes.name.unwrap_or_else(|| current.name().to_owned()),
            changes
                .description
                .unwrap_or_else(|| current.description().to_owned()),
            changes
                .distribution
                .unwrap_or_else(|| current.distribution().to_owned()),
            changes
                .version
                .unwrap_or_else(|| current.version().to_owned()),
            architecture,
        )
        .await
        .map_err(ApiError::from)?;

    Ok(Json(template_view(&template)))
}

/// `DELETE /templates/{id}`: delete a template.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown template, and
/// `409` when in use unless `force` is set.
#[utoipa::path(
    delete,
    path = "/api/v1/templates/{id}",
    operation_id = "deleteTemplate",
    params(("id" = String, description = "The template id"), ("force" = Option<bool>, Query, description = "Delete even when in use")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 409, description = "in use"))
)]
pub async fn delete_template(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    query: Query<DeleteTemplateQuery>,
) -> Result<StatusCode, ApiError> {
    require_admin_for(&state, &actor, domain_platform::AclResource::Media).await?;
    let id: TemplateId = id.parse().map_err(ApiError::from)?;
    let servers = state
        .servers
        .servers()
        .list()
        .await
        .map_err(ApiError::from)?;
    let used_by: Vec<_> = servers
        .iter()
        .filter(|server| server.template_id() == Some(id.as_uuid()))
        .map(domain_servers::Server::id)
        .collect();
    state
        .media
        .delete_template(id, &used_by, query.force.unwrap_or(false))
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// The delete query of `DELETE /templates/{id}`.
#[derive(Debug, Clone, Deserialize)]
pub struct DeleteTemplateQuery {
    /// Delete even when a server uses it.
    pub force: Option<bool>,
}

/// `GET /isos`: the ISOs visible to the caller.
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(
    get,
    path = "/api/v1/isos",
    operation_id = "listIsos",
    responses((status = 200, body = http_core::PageOf<IsoView>), (status = 401, description = "no session"))
)]
pub async fn list_isos(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    query: Query<PageQuery>,
) -> Result<Json<Page<IsoView>>, ApiError> {
    let isos = state
        .media
        .list_isos(Some(actor.user_id()), actor.is_admin())
        .await
        .map_err(ApiError::from)?;
    let views = isos.iter().map(iso_view).collect();

    Ok(Json(query.0.paginate(views)))
}

/// `POST /isos`: register an ISO.
///
/// # Errors
///
/// Returns `422` for invalid fields.
#[utoipa::path(
    post,
    path = "/api/v1/isos",
    operation_id = "createIso",
    request_body = CreateIso,
    responses((status = 201, body = IsoView), (status = 401, description = "no session"), (status = 422, description = "validation"))
)]
pub async fn create_iso(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Json(request): Json<CreateIso>,
) -> Result<(StatusCode, Json<IsoView>), ApiError> {
    let owner = if actor.is_admin() {
        None
    } else {
        Some(actor.user_id())
    };
    let iso = state
        .media
        .create_iso(NewIso {
            name: request.name,
            source: parse_source(&request.source_kind, request.source)?,
            distribution: request.distribution,
            architecture: request.architecture.parse().map_err(ApiError::from)?,
            owner,
        })
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::CREATED, Json(iso_view(&iso))))
}

/// `DELETE /isos/{id}`: delete an ISO.
///
/// # Errors
///
/// Returns `404` for an unknown ISO and `409` when attached.
#[utoipa::path(
    delete,
    path = "/api/v1/isos/{id}",
    operation_id = "deleteIso",
    params(("id" = String, description = "The ISO id")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 404, description = "not found"), (status = 409, description = "attached"))
)]
pub async fn delete_iso(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let id: IsoId = id.parse().map_err(ApiError::from)?;
    let servers = state
        .servers
        .servers()
        .list()
        .await
        .map_err(ApiError::from)?;
    let attached_to: Vec<_> = servers
        .iter()
        .filter(|server| server.iso_id() == Some(id.as_uuid()))
        .map(domain_servers::Server::id)
        .collect();
    if !actor.is_admin() {
        let iso = state
            .media
            .list_isos(Some(actor.user_id()), false)
            .await
            .map_err(ApiError::from)?
            .into_iter()
            .find(|iso| iso.id() == id);
        if iso.is_none() {
            return Err(ApiError::from(DomainError::not_found("iso")));
        }
    }
    state
        .media
        .delete_iso(id, &attached_to)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// `GET /media-groups`: every media group.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/media-groups",
    operation_id = "listMediaGroups",
    responses((status = 200, body = http_core::PageOf<MediaGroupView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_media_groups(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    query: Query<PageQuery>,
) -> Result<Json<Page<MediaGroupView>>, ApiError> {
    require_admin_for(&state, &actor, domain_platform::AclResource::Media).await?;
    let groups = state.media.list_groups().await.map_err(ApiError::from)?;
    let views = groups.iter().map(group_view).collect();

    Ok(Json(query.0.paginate(views)))
}

/// `POST /media-groups`: create a media group.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for a blank name.
#[utoipa::path(
    post,
    path = "/api/v1/media-groups",
    operation_id = "createMediaGroup",
    request_body = CreateMediaGroup,
    responses((status = 201, body = MediaGroupView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn create_media_group(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Json(request): Json<CreateMediaGroup>,
) -> Result<(StatusCode, Json<MediaGroupView>), ApiError> {
    require_admin_for(&state, &actor, domain_platform::AclResource::Media).await?;
    let group = state
        .media
        .create_group(request.name)
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::CREATED, Json(group_view(&group))))
}

/// `DELETE /media-groups/{id}`: delete a media group.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown group.
#[utoipa::path(
    delete,
    path = "/api/v1/media-groups/{id}",
    operation_id = "deleteMediaGroup",
    params(("id" = String, description = "The media group id")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn delete_media_group(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    require_admin_for(&state, &actor, domain_platform::AclResource::Media).await?;
    let id: MediaGroupId = id.parse().map_err(ApiError::from)?;
    state.media.delete_group(id).await.map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// `GET /distributions`: every OS distribution.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(
    get,
    path = "/api/v1/distributions",
    operation_id = "listDistributions",
    responses((status = 200, body = http_core::PageOf<DistributionView>), (status = 401, description = "no session"), (status = 403, description = "refused"))
)]
pub async fn list_distributions(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    query: Query<PageQuery>,
) -> Result<Json<Page<DistributionView>>, ApiError> {
    require_admin_for(&state, &actor, domain_platform::AclResource::Media).await?;
    let distributions = state
        .media
        .list_distributions()
        .await
        .map_err(ApiError::from)?;
    let views = distributions.iter().map(distribution_view).collect();

    Ok(Json(query.0.paginate(views)))
}

/// `POST /distributions`: create an OS distribution.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for invalid fields.
#[utoipa::path(
    post,
    path = "/api/v1/distributions",
    operation_id = "createDistribution",
    request_body = CreateDistribution,
    responses((status = 201, body = DistributionView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation"))
)]
pub async fn create_distribution(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Json(request): Json<CreateDistribution>,
) -> Result<(StatusCode, Json<DistributionView>), ApiError> {
    require_admin_for(&state, &actor, domain_platform::AclResource::Media).await?;
    let distribution = state
        .media
        .create_distribution(
            request.name,
            request.version,
            request.family,
            request.architecture.parse().map_err(ApiError::from)?,
        )
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::CREATED, Json(distribution_view(&distribution))))
}

/// `DELETE /distributions/{id}`: delete a distribution.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown distribution,
/// and `409` when a template references it.
#[utoipa::path(
    delete,
    path = "/api/v1/distributions/{id}",
    operation_id = "deleteDistribution",
    params(("id" = String, description = "The distribution id")),
    responses((status = 204, description = "deleted"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 409, description = "in use"))
)]
pub async fn delete_distribution(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    require_admin_for(&state, &actor, domain_platform::AclResource::Media).await?;
    let id: DistributionId = id.parse().map_err(ApiError::from)?;
    state
        .media
        .delete_distribution(id)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

fn parse_source(kind: &str, source: String) -> Result<MediaSource, ApiError> {
    match kind {
        "url" => MediaSource::url(source).map_err(ApiError::from),
        "file" => MediaSource::file(source).map_err(ApiError::from),
        other => Err(ApiError::from(DomainError::validation(
            "source_kind",
            format!("unknown source kind `{other}`"),
        ))),
    }
}

fn template_view(template: &Template) -> TemplateView {
    TemplateView {
        id: template.id().to_string(),
        name: template.name().to_owned(),
        description: template.description().to_owned(),
        distribution: template.distribution().to_owned(),
        version: template.version().to_owned(),
        architecture: template.architecture().as_str().to_owned(),
        format: template.format().as_str().to_owned(),
        status: status_name(template.status()),
        enabled: template.is_enabled(),
        available: !template.available_on().is_empty(),
    }
}

fn iso_view(iso: &Iso) -> IsoView {
    IsoView {
        id: iso.id().to_string(),
        name: iso.name().to_owned(),
        distribution: iso.distribution().to_owned(),
        architecture: iso.architecture().as_str().to_owned(),
        status: status_name(iso.status()),
        personal: iso.is_personal(),
        size_bytes: iso.size_bytes(),
    }
}

fn group_view(group: &MediaGroup) -> MediaGroupView {
    MediaGroupView {
        id: group.id().to_string(),
        name: group.name().to_owned(),
        member_count: group.members().len(),
    }
}

fn distribution_view(distribution: &Distribution) -> DistributionView {
    DistributionView {
        id: distribution.id().to_string(),
        name: distribution.name().to_owned(),
        version: distribution.version().to_owned(),
        family: distribution.family().to_owned(),
        architecture: distribution.architecture().as_str().to_owned(),
    }
}

fn status_name(status: &domain_media::MediaStatus) -> String {
    match status {
        domain_media::MediaStatus::Pending => "pending",
        domain_media::MediaStatus::Downloading => "downloading",
        domain_media::MediaStatus::Available => "available",
        domain_media::MediaStatus::Failed(_) => "failed",
    }
    .to_owned()
}

/// Build the media router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/templates",
            route_get(list_templates).post(create_template),
        )
        .route(
            "/api/v1/templates/{id}",
            axum::routing::patch(update_template).delete(delete_template),
        )
        .route("/api/v1/isos", route_get(list_isos).post(create_iso))
        .route("/api/v1/isos/{id}", axum::routing::delete(delete_iso))
        .route(
            "/api/v1/media-groups",
            route_get(list_media_groups).post(create_media_group),
        )
        .route(
            "/api/v1/media-groups/{id}",
            axum::routing::delete(delete_media_group),
        )
        .route(
            "/api/v1/distributions",
            route_get(list_distributions).post(create_distribution),
        )
        .route(
            "/api/v1/distributions/{id}",
            axum::routing::delete(delete_distribution),
        )
        .route(
            "/api/v1/nodes/{id}/media/refresh",
            axum::routing::post(refresh_node_media),
        )
}

/// `POST /nodes/{id}/media/refresh`: record what a node reports present.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown node, and
/// propagates the node's failure.
#[utoipa::path(
    post,
    path = "/api/v1/nodes/{id}/media/refresh",
    operation_id = "refreshNodeMedia",
    params(("id" = String, description = "The node id")),
    responses((status = 204, description = "refreshed"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"))
)]
pub async fn refresh_node_media(
    AuthenticatedActor { actor, .. }: AuthenticatedActor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    require_admin_for(&state, &actor, domain_platform::AclResource::Media).await?;
    let node: NodeId = id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed node id"))?;
    state
        .media
        .refresh_availability(node)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}
/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            list_templates,
            create_template,
            update_template,
            delete_template,
            list_isos,
            create_iso,
            delete_iso,
            list_media_groups,
            create_media_group,
            delete_media_group,
            list_distributions,
            create_distribution,
            delete_distribution,
            refresh_node_media
        ),
        components(schemas(
            TemplateView,
            CreateTemplate,
            UpdateTemplate,
            IsoView,
            CreateIso,
            MediaGroupView,
            CreateMediaGroup,
            DistributionView,
            CreateDistribution
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
