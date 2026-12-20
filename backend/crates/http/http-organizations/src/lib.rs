//! `/organizations`: organization lifecycle, members, invitations, and the
//! active-organization preference.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{
    delete as route_delete, get as route_get, patch as route_patch, post as route_post,
};
use axum::{Json, Router};
use domain_access::Permission;
use domain_organizations::{Invitation, MemberRole, Membership, Organization};
use http_core::{Actor, ApiError, AppState, CurrentUser, Page, SearchPageQuery};
use leaf_kernel::id::{InvitationId, OrganizationId, UserId};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// What a caller posts to create an organization.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct NewOrganization {
    /// The display name.
    pub name: String,
    /// The unique lowercase slug.
    pub slug: String,
    /// The logo asset, when set.
    #[serde(default)]
    pub logo: Option<String>,
}

/// What a caller patches about an organization.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct OrganizationUpdate {
    /// A new display name.
    pub name: Option<String>,
    /// A new slug.
    pub slug: Option<String>,
    /// A new logo.
    pub logo: Option<String>,
}

/// One organization as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OrganizationView {
    /// The organization id.
    pub id: String,
    /// The unique slug.
    pub slug: String,
    /// The display name.
    pub name: String,
    /// The logo asset, when set.
    pub logo: Option<String>,
}

/// One member as the API renders them.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MemberView {
    /// The user id.
    pub user_id: String,
    /// `owner`, `admin`, or `member`.
    pub role: String,
    /// When the member joined, RFC 3339.
    pub joined_at: String,
}

/// What a caller posts to add or invite a member.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct MemberRequest {
    /// The user id to add.
    pub user_id: Option<String>,
    /// The invited email address.
    pub email: Option<String>,
    /// The role to grant.
    pub role: String,
}

/// What a caller patches about a member.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct MemberRoleUpdate {
    /// The new role.
    pub role: String,
}

/// One invitation as the API renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct InvitationView {
    /// The invitation id.
    pub id: String,
    /// The invited address.
    pub email: String,
    /// The role offered.
    pub role: String,
    /// When it expires, RFC 3339.
    pub expires_at: String,
}

/// What a caller posts to set their active organization.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ActiveOrganization {
    /// The organization id to activate.
    pub organization_id: String,
}

/// The caller's active organization, when one is selected.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ActiveOrganizationView {
    /// The organization id, when selected.
    pub organization_id: Option<String>,
}

/// `GET /organizations`: the caller's organizations.
///
/// # Errors
///
/// Returns `401` without a session.
#[utoipa::path(
    get,
    path = "/api/v1/organizations",
    operation_id = "listOrganizations",
    params(SearchPageQuery),
    responses((status = 200, body = http_core::PageOf<OrganizationView>))
)]
pub async fn list(
    user: CurrentUser,
    State(state): State<AppState>,
    query: Query<SearchPageQuery>,
) -> Result<Json<Page<OrganizationView>>, ApiError> {
    let organizations = state
        .organizations
        .organizations_of_user(user.id)
        .await
        .map_err(ApiError::from)?;
    let views: Vec<OrganizationView> = organizations.iter().map(view).collect();

    Ok(Json(query.0.filter_and_paginate(views, |view| {
        format!("{} {}", view.name, view.slug)
    })))
}

/// `POST /organizations`: create an organization; the creator becomes owner.
///
/// # Errors
///
/// Returns `409` for a taken slug and `422` for an invalid slug or blank name.
#[utoipa::path(
    post,
    path = "/api/v1/organizations",
    operation_id = "createOrganization",
    request_body = NewOrganization,
    responses((status = 201, body = OrganizationView), (status = 409, description = "slug taken"))
)]
pub async fn create(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(request): Json<NewOrganization>,
) -> Result<(StatusCode, Json<OrganizationView>), ApiError> {
    let organization = state
        .organizations
        .create(user.id, &request.slug, &request.name, request.logo)
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::CREATED, Json(view(&organization))))
}

/// `GET /organizations/{id}`: one organization, for a member.
///
/// # Errors
///
/// Returns `404` for an unknown organization and `403` for a non-member.
#[utoipa::path(
    get,
    path = "/api/v1/organizations/{id}",
    operation_id = "getOrganization",
    params(("id" = String, description = "The resource id")),
    responses((status = 200, body = OrganizationView), (status = 404, description = "not found"))
)]
pub async fn get(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<OrganizationView>, ApiError> {
    let id = parse_org(&id)?;
    state
        .organizations
        .list_members(user.id, id)
        .await
        .map_err(ApiError::from)?;
    let organization = state.organizations.get(id).await.map_err(ApiError::from)?;

    Ok(Json(view(&organization)))
}

/// `PATCH /organizations/{id}`: change an organization.
///
/// # Errors
///
/// Returns `403` for a non-owner, `409` for a taken slug, and `404` when
/// absent.
#[utoipa::path(
    patch,
    path = "/api/v1/organizations/{id}",
    operation_id = "updateOrganization",
    request_body = OrganizationUpdate,
    params(("id" = String, description = "The resource id")),
    responses((status = 200, body = OrganizationView), (status = 403, description = "refused"))
)]
pub async fn update(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<OrganizationUpdate>,
) -> Result<Json<OrganizationView>, ApiError> {
    let id = parse_org(&id)?;
    let mut organization = state.organizations.get(id).await.map_err(ApiError::from)?;
    require_manager(&state, user.id, id).await?;

    if let Some(name) = request.name {
        organization.rename(name).map_err(ApiError::from)?;
    }
    if let Some(slug) = request.slug {
        organization.set_slug(slug).map_err(ApiError::from)?;
    }
    if let Some(logo) = request.logo {
        organization.set_logo(Some(logo));
    }
    state
        .organizations
        .update(user.audit(), &organization)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(view(&organization)))
}

/// `DELETE /organizations/{id}`: remove an organization.
///
/// # Errors
///
/// Returns `403` for a non-owner and `409` while it still owns servers.
#[utoipa::path(
    delete,
    path = "/api/v1/organizations/{id}",
    operation_id = "deleteOrganization",
    params(("id" = String, description = "The resource id")),
    responses((status = 204, description = "removed"), (status = 409, description = "owns servers"))
)]
pub async fn delete(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let id = parse_org(&id)?;
    require_owner(&state, user.id, id).await?;
    state
        .organizations
        .delete(user.audit(), id)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// `GET /organizations/{id}/members`: the organization's members.
///
/// # Errors
///
/// Returns `403` for a non-member.
#[utoipa::path(
    get,
    path = "/api/v1/organizations/{id}/members",
    operation_id = "listOrganizationMembers",
    params(("id" = String, description = "The resource id"), SearchPageQuery),
    responses((status = 200, body = http_core::PageOf<MemberView>))
)]
pub async fn list_members(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    query: Query<SearchPageQuery>,
) -> Result<Json<Page<MemberView>>, ApiError> {
    let id = parse_org(&id)?;
    let members = state
        .organizations
        .list_members(user.id, id)
        .await
        .map_err(ApiError::from)?;
    let views: Vec<MemberView> = members.iter().map(member_view).collect();

    Ok(Json(query.0.filter_and_paginate(views, |view| {
        format!("{} {}", view.user_id, view.role)
    })))
}

/// `POST /organizations/{id}/members`: add a member directly.
///
/// # Errors
///
/// Returns `403` when the caller may not grant the role and `409` when the
/// user is already a member.
#[utoipa::path(
    post,
    path = "/api/v1/organizations/{id}/members",
    operation_id = "addOrganizationMember",
    request_body = MemberRequest,
    params(("id" = String, description = "The resource id")),
    responses((status = 204, description = "added"), (status = 403, description = "refused"))
)]
pub async fn add_member(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<MemberRequest>,
) -> Result<StatusCode, ApiError> {
    let id = parse_org(&id)?;
    let role = parse_role(&request.role)?;
    let target = parse_user(
        request
            .user_id
            .as_deref()
            .ok_or_else(|| ApiError::bad_request("user_id is required"))?,
    )?;
    state
        .organizations
        .add_member(user.id, id, target, role)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// `PATCH /organizations/{id}/members/{user_id}`: change a member's role.
///
/// # Errors
///
/// Returns `403` when the caller cannot grant the role and `404` when the
/// target is not a member.
#[utoipa::path(
    patch,
    path = "/api/v1/organizations/{id}/members/{user_id}",
    operation_id = "updateOrganizationMember",
    request_body = MemberRoleUpdate,
    params(
        ("id" = String, description = "The organization id"),
        ("user_id" = String, description = "The member user id")
    ),
    responses((status = 204, description = "updated"), (status = 403, description = "refused"))
)]
pub async fn update_member(
    user: CurrentUser,
    State(state): State<AppState>,
    Path((id, user_id)): Path<(String, String)>,
    Json(request): Json<MemberRoleUpdate>,
) -> Result<StatusCode, ApiError> {
    let id = parse_org(&id)?;
    let target = parse_user(&user_id)?;
    let role = parse_role(&request.role)?;
    state
        .organizations
        .update_member_role(user.id, id, target, role)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /organizations/{id}/members/{user_id}`: remove a member.
///
/// # Errors
///
/// Returns `403` when the caller may not remove the target and `404` when the
/// target is not a member.
#[utoipa::path(
    delete,
    path = "/api/v1/organizations/{id}/members/{user_id}",
    operation_id = "removeOrganizationMember",
    params(
        ("id" = String, description = "The organization id"),
        ("user_id" = String, description = "The member user id")
    ),
    responses((status = 204, description = "removed"), (status = 403, description = "refused"))
)]
pub async fn remove_member(
    user: CurrentUser,
    State(state): State<AppState>,
    Path((id, user_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let id = parse_org(&id)?;
    let target = parse_user(&user_id)?;
    state
        .organizations
        .remove_member(user.id, id, target)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// `GET /organizations/{id}/invitations`: the organization's invitations.
///
/// # Errors
///
/// Returns `403` for a non-member.
#[utoipa::path(
    get,
    path = "/api/v1/organizations/{id}/invitations",
    operation_id = "listOrganizationInvitations",
    params(("id" = String, description = "The resource id"), SearchPageQuery),
    responses((status = 200, body = http_core::PageOf<InvitationView>))
)]
pub async fn list_invitations(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    query: Query<SearchPageQuery>,
) -> Result<Json<Page<InvitationView>>, ApiError> {
    let id = parse_org(&id)?;
    let invitations = state
        .organizations
        .list_invitations(user.id, id)
        .await
        .map_err(ApiError::from)?;
    let views: Vec<InvitationView> = invitations.iter().map(invitation_view).collect();

    Ok(Json(query.0.filter_and_paginate(views, |view| {
        format!("{} {}", view.email, view.role)
    })))
}

/// `POST /organizations/{id}/invitations`: invite an email address.
///
/// # Errors
///
/// Returns `403` when the caller may not grant the role and `409` when the
/// address is already a member or has a pending invitation.
#[utoipa::path(
    post,
    path = "/api/v1/organizations/{id}/invitations",
    operation_id = "inviteOrganizationMember",
    request_body = MemberRequest,
    params(("id" = String, description = "The resource id")),
    responses((status = 201, body = InvitationView), (status = 409, description = "conflict"))
)]
pub async fn invite(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<MemberRequest>,
) -> Result<(StatusCode, Json<InvitationView>), ApiError> {
    let id = parse_org(&id)?;
    let role = parse_role(&request.role)?;
    let email_text = request
        .email
        .as_deref()
        .ok_or_else(|| ApiError::bad_request("email is required"))?;
    let email: domain_users::Email = email_text.parse().map_err(ApiError::from)?;
    let invitation = state
        .organizations
        .invite(user.id, id, &email, role)
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::CREATED, Json(invitation_view(&invitation))))
}

/// `GET /invitations`: the caller's pending invitations.
///
/// # Errors
///
/// Returns `401` without a session.
#[utoipa::path(
    get,
    path = "/api/v1/invitations",
    operation_id = "listMyInvitations",
    params(SearchPageQuery),
    responses((status = 200, body = http_core::PageOf<InvitationView>))
)]
pub async fn my_invitations(
    user: CurrentUser,
    State(state): State<AppState>,
    query: Query<SearchPageQuery>,
) -> Result<Json<Page<InvitationView>>, ApiError> {
    let account = state
        .auth
        .find_user(user.id)
        .await
        .map_err(ApiError::from)?;
    let invitations = state
        .organizations
        .invitations_for_email(account.email())
        .await
        .map_err(ApiError::from)?;
    let views: Vec<InvitationView> = invitations.iter().map(invitation_view).collect();

    Ok(Json(query.0.filter_and_paginate(views, |view| {
        format!("{} {}", view.email, view.role)
    })))
}

/// `POST /invitations/{id}/acceptance`: accept an invitation.
///
/// # Errors
///
/// Returns `403` for an invitation to another address and `409` when expired
/// or already closed.
#[utoipa::path(
    post,
    path = "/api/v1/invitations/{id}/acceptance",
    operation_id = "acceptInvitation",
    params(("id" = String, description = "The invitation id")),
    responses((status = 204, description = "accepted"), (status = 409, description = "expired or closed"))
)]
pub async fn accept_invitation(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let id: InvitationId = id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed invitation id"))?;
    let account = state
        .auth
        .find_user(user.id)
        .await
        .map_err(ApiError::from)?;
    state
        .organizations
        .accept_invitation(user.id, account.email(), id)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /invitations/{id}`: reject an invitation.
///
/// # Errors
///
/// Returns `403` for an invitation to another address and `409` when expired
/// or already closed.
#[utoipa::path(
    delete,
    path = "/api/v1/invitations/{id}",
    operation_id = "rejectInvitation",
    params(("id" = String, description = "The invitation id")),
    responses((status = 204, description = "rejected"))
)]
pub async fn reject_invitation(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let id: InvitationId = id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed invitation id"))?;
    let account = state
        .auth
        .find_user(user.id)
        .await
        .map_err(ApiError::from)?;
    state
        .organizations
        .reject_invitation(user.id, account.email(), id)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// `GET /organizations/active`: the caller's persisted active organization.
///
/// # Errors
///
/// Returns `401` without a session.
#[utoipa::path(
    get,
    path = "/api/v1/organizations/active",
    operation_id = "getActiveOrganization",
    responses((status = 200, body = ActiveOrganizationView))
)]
pub async fn active_organization(
    user: CurrentUser,
    State(state): State<AppState>,
) -> Result<Json<ActiveOrganizationView>, ApiError> {
    let active = state
        .organizations
        .active_organization(user.id)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(ActiveOrganizationView {
        organization_id: active.map(|id| id.to_string()),
    }))
}

/// `PUT /organizations/active`: select the active organization.
///
/// # Errors
///
/// Returns `403` when the caller is not a member of the organization.
#[utoipa::path(
    put,
    path = "/api/v1/organizations/active",
    operation_id = "setActiveOrganization",
    request_body = ActiveOrganization,
    responses((status = 204, description = "selected"), (status = 403, description = "not a member"))
)]
pub async fn set_active_organization(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(request): Json<ActiveOrganization>,
) -> Result<StatusCode, ApiError> {
    let id = parse_org(&request.organization_id)?;
    state
        .organizations
        .set_active_organization(user.id, id)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /organizations/active`: clear the active organization.
///
/// # Errors
///
/// Returns `401` without a session.
#[utoipa::path(
    delete,
    path = "/api/v1/organizations/active",
    operation_id = "clearActiveOrganization",
    responses((status = 204, description = "cleared"))
)]
pub async fn clear_active_organization(
    user: CurrentUser,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiError> {
    state
        .organizations
        .clear_active_organization(user.id)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

/// `GET /admin/organizations`: every organization, for administration.
///
/// # Errors
///
/// Returns `403` without `organization list`.
#[utoipa::path(
    get,
    path = "/api/v1/admin/organizations",
    operation_id = "adminListOrganizations",
    params(SearchPageQuery),
    responses((status = 200, body = http_core::PageOf<OrganizationView>), (status = 403, description = "refused"))
)]
pub async fn admin_list(
    actor: Actor,
    State(state): State<AppState>,
    query: Query<SearchPageQuery>,
) -> Result<Json<Page<OrganizationView>>, ApiError> {
    actor.require(Permission::OrganizationList)?;
    let organizations = state.organizations.list().await.map_err(ApiError::from)?;
    let views: Vec<OrganizationView> = organizations.iter().map(view).collect();

    Ok(Json(query.0.filter_and_paginate(views, |view| {
        format!("{} {}", view.name, view.slug)
    })))
}

/// `DELETE /admin/organizations/{id}`: remove an organization as an
/// administrator.
///
/// # Errors
///
/// Returns `403` without `organization delete` and `409` while it owns
/// servers.
#[utoipa::path(
    delete,
    path = "/api/v1/admin/organizations/{id}",
    operation_id = "adminDeleteOrganization",
    params(("id" = String, description = "The resource id")),
    responses((status = 204, description = "removed"), (status = 409, description = "owns servers"))
)]
pub async fn admin_delete(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::OrganizationDelete)?;
    let id = parse_org(&id)?;
    state
        .organizations
        .delete(actor.audit(), id)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

async fn require_manager(
    state: &AppState,
    user: UserId,
    organization_id: OrganizationId,
) -> Result<(), ApiError> {
    let members = state
        .organizations
        .list_members(user, organization_id)
        .await
        .map_err(ApiError::from)?;
    let role = members
        .iter()
        .find(|member| member.user_id() == user)
        .map(Membership::role);
    match role {
        Some(MemberRole::Owner | MemberRole::Admin) => Ok(()),
        _ => Err(ApiError::forbidden()),
    }
}

async fn require_owner(
    state: &AppState,
    user: UserId,
    organization_id: OrganizationId,
) -> Result<(), ApiError> {
    let members = state
        .organizations
        .list_members(user, organization_id)
        .await
        .map_err(ApiError::from)?;
    let role = members
        .iter()
        .find(|member| member.user_id() == user)
        .map(Membership::role);
    match role {
        Some(MemberRole::Owner) => Ok(()),
        _ => Err(ApiError::forbidden()),
    }
}

fn view(organization: &Organization) -> OrganizationView {
    OrganizationView {
        id: organization.id().to_string(),
        slug: organization.slug().to_owned(),
        name: organization.name().to_owned(),
        logo: organization.logo().map(ToOwned::to_owned),
    }
}

fn member_view(member: &Membership) -> MemberView {
    MemberView {
        user_id: member.user_id().to_string(),
        role: member.role().as_str().to_owned(),
        joined_at: member.joined_at().to_string(),
    }
}

fn invitation_view(invitation: &Invitation) -> InvitationView {
    InvitationView {
        id: invitation.id().to_string(),
        email: invitation.email().to_owned(),
        role: invitation.role().as_str().to_owned(),
        expires_at: invitation.expires_at().to_string(),
    }
}

fn parse_org(text: &str) -> Result<OrganizationId, ApiError> {
    text.parse()
        .map_err(|_| ApiError::bad_request("malformed organization id"))
}

fn parse_user(text: &str) -> Result<UserId, ApiError> {
    text.parse()
        .map_err(|_| ApiError::bad_request("malformed user id"))
}

fn parse_role(text: &str) -> Result<MemberRole, ApiError> {
    text.parse().map_err(ApiError::from)
}

/// Build the organization router.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/organizations", route_get(list).post(create))
        .route(
            "/api/v1/organizations/active",
            route_get(active_organization)
                .put(set_active_organization)
                .delete(clear_active_organization),
        )
        .route(
            "/api/v1/organizations/{id}",
            route_get(get).patch(update).delete(delete),
        )
        .route(
            "/api/v1/organizations/{id}/members",
            route_get(list_members).post(add_member),
        )
        .route(
            "/api/v1/organizations/{id}/members/{user_id}",
            route_patch(update_member).delete(remove_member),
        )
        .route(
            "/api/v1/organizations/{id}/invitations",
            route_get(list_invitations).post(invite),
        )
        .route("/api/v1/invitations", route_get(my_invitations))
        .route(
            "/api/v1/invitations/{id}/acceptance",
            route_post(accept_invitation),
        )
        .route("/api/v1/invitations/{id}", route_delete(reject_invitation))
        .route("/api/v1/admin/organizations", route_get(admin_list))
        .route(
            "/api/v1/admin/organizations/{id}",
            route_delete(admin_delete),
        )
}

/// The `OpenAPI` paths this crate owns.
#[must_use]
pub fn document() -> utoipa::openapi::OpenApi {
    #[derive(utoipa::OpenApi)]
    #[openapi(
        paths(
            list,
            create,
            get,
            update,
            delete,
            list_members,
            add_member,
            update_member,
            remove_member,
            list_invitations,
            invite,
            my_invitations,
            accept_invitation,
            reject_invitation,
            active_organization,
            set_active_organization,
            clear_active_organization,
            admin_list,
            admin_delete
        ),
        components(schemas(
            NewOrganization,
            OrganizationUpdate,
            OrganizationView,
            MemberView,
            MemberRequest,
            MemberRoleUpdate,
            InvitationView,
            ActiveOrganization,
            ActiveOrganizationView
        ))
    )]
    struct Document;

    use utoipa::OpenApi as _;

    Document::openapi()
}
