//! Panel operations endpoints: identity, updates, certificates, support
//! access, database tools, search, multi-virtualization, license, cloud setup,
//! mail, and templates.

use std::collections::BTreeMap;

use base64::Engine as _;

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get as route_get, patch as route_patch, post as route_post};
use axum::{Json, Router};
use domain_access::Permission;
use domain_platform::{
    EmailTemplateId, LicenseInfo, NodeGroupId, UpdateRequest, UpdateStatus, VirtualizationKind,
    is_newer,
};
use http_core::{
    Actor, ApiError, AppState, Page, SearchPageQuery, SortDirection, resolve_sort, sort_strings,
    text_filter, text_matches,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, UserId};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

/// The panel hostname.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct HostnameView {
    /// The panel hostname.
    pub hostname: String,
}

/// What an administrator posts to change the hostname.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SetHostname {
    /// The new hostname.
    pub hostname: String,
}

/// One service state.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ServiceStateView {
    /// Service name.
    pub name: String,
    /// Whether the service is active.
    pub active: bool,
}

/// Panel host information.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct HostInfoView {
    /// Operating system.
    pub os: String,
    /// CPU model.
    pub cpu_model: String,
    /// Logical CPU count.
    pub cpu_count: u32,
    /// Total memory in megabytes.
    pub memory_total_mb: u64,
    /// Total disk in gigabytes.
    pub disk_total_gb: u64,
    /// Panel version.
    pub panel_version: String,
    /// Agent version.
    pub agent_version: String,
    /// Node software version.
    pub node_version: String,
    /// Panel services.
    pub services: Vec<ServiceStateView>,
}

/// Available update information.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct UpdateView {
    /// Whether an update is available.
    pub available: bool,
    /// The target version, when available.
    pub version: Option<String>,
    /// The current panel version.
    pub current_version: String,
}

/// The applied version.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct UpdateAppliedView {
    /// The version applied.
    pub version: String,
}

/// What a Root Admin posts to start an update.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct ApplyUpdate {
    /// The target version, when the caller names one.
    #[serde(default)]
    pub version: Option<String>,
    /// Proceed despite incompatible enabled extensions.
    #[serde(default)]
    pub force: bool,
    /// Acknowledge updating without a backup when the backup tool is missing.
    #[serde(default)]
    pub confirm_backup: bool,
    /// Skip the database backup.
    #[serde(default)]
    pub skip_backup: bool,
}

/// One recorded update step.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct UpdateStepView {
    /// The step name.
    pub step: String,
    /// Where the step stands.
    pub state: String,
    /// Why the step was skipped or failed.
    pub reason: Option<String>,
}

/// The panel update status as the admin area renders it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct UpdateStatusView {
    /// The current panel version.
    pub current_version: String,
    /// The overall update state, when an update has run.
    pub state: Option<String>,
    /// The target version, when an update has run.
    pub target_version: Option<String>,
    /// Every step in execution order.
    pub steps: Vec<UpdateStepView>,
    /// The step that failed, when one did.
    pub failed_step: Option<String>,
    /// The failure reason, when the update failed.
    pub reason: Option<String>,
    /// When the update started.
    pub started_at: Option<String>,
    /// When the update finished.
    pub finished_at: Option<String>,
    /// Whether the admin dashboard shows update controls and progress.
    pub dashboard_entry_enabled: bool,
    /// The maintenance bypass credential while maintenance is active.
    pub maintenance_bypass: Option<String>,
}

/// A certificate as reads render it; the key is never returned.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CertificateView {
    /// The domain.
    pub domain: String,
    /// The certificate PEM.
    pub certificate_pem: String,
    /// The issuer.
    pub issuer: String,
    /// Expiry.
    pub expires_at: String,
    /// Whether self-signed.
    pub self_signed: bool,
}

/// What an administrator posts to install a certificate.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct InstallCertificate {
    /// The domain.
    pub domain: String,
    /// The certificate PEM.
    pub certificate_pem: String,
    /// The private key PEM.
    pub private_key_pem: String,
    /// The issuer.
    pub issuer: String,
    /// Expiry instant, RFC 3339.
    pub expires_at: String,
}

/// What an administrator posts to issue a certificate.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct IssueCertificate {
    /// The domain.
    pub domain: String,
    /// Whether to request Let's Encrypt instead of self-signed.
    #[serde(default)]
    pub lets_encrypt: bool,
}

/// A support access grant.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SupportAccessView {
    /// Whether the grant is active now.
    pub active: bool,
    /// When it expires.
    pub expires_at: String,
    /// Whether it was revoked.
    pub revoked: bool,
    /// The support token, returned once when the grant is created.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

/// What an administrator posts to grant support access.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct GrantSupportAccess {
    /// Hours the grant lasts.
    pub hours: u32,
}

/// A database repair result.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RepairView {
    /// The repair result.
    pub result: String,
}

/// A search hit.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SearchHitView {
    /// Record kind.
    pub kind: String,
    /// Record id.
    pub id: String,
    /// Display label.
    pub label: String,
}

/// Search query parameters.
#[derive(Debug, Clone, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchParams {
    /// The text to search for.
    pub q: String,
    /// Only hits of this kind.
    pub kind: Option<String>,
    /// Sort key: `label`, `kind`, or `id`; defaults to `label`.
    pub sort: Option<String>,
    /// Sort direction: `asc` or `desc`; defaults to `asc`.
    pub direction: Option<String>,
    /// The 1-based page number.
    pub page: Option<u64>,
    /// Items per page, at most 200.
    pub per_page: Option<u64>,
    /// Case-insensitive text matched against the hit label.
    pub search: Option<String>,
    /// URL-encoded JSON describing a `FilterGroup`.
    pub filter: Option<String>,
}

/// A node's virtualization configuration.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct VirtualizationView {
    /// Configured kinds.
    pub kinds: Vec<String>,
}

/// What an administrator posts to configure virtualization kinds.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SetVirtualization {
    /// Configured kinds.
    pub kinds: Vec<String>,
}

/// License state as reads render it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LicenseView {
    /// Whether the license is valid.
    pub valid: bool,
    /// Expiry, when set.
    pub expires_at: Option<String>,
    /// Reported limits.
    pub limits: BTreeMap<String, String>,
    /// Warning shown when invalid or expired.
    pub warning: Option<String>,
}

/// What an administrator posts to store a license report.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SaveLicense {
    /// Whether the license is valid.
    pub valid: bool,
    /// Expiry, RFC 3339.
    pub expires_at: Option<String>,
    /// Reported limits.
    #[serde(default)]
    pub limits: BTreeMap<String, String>,
}

/// Cloud setup as reads render it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CloudSetupView {
    /// Region name.
    pub region: String,
    /// Node group id.
    pub node_group: String,
    /// Default template ids.
    pub default_template_ids: Vec<String>,
}

/// What an administrator posts to save cloud setup.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SaveCloudSetup {
    /// Region name.
    pub region: String,
    /// Node group id.
    pub node_group: String,
    /// Default template ids.
    #[serde(default)]
    pub default_template_ids: Vec<String>,
}

/// What an administrator posts to send mail.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SendMail {
    /// Target account id, or omitted for all users.
    pub user_id: Option<String>,
    /// Subject.
    pub subject: String,
    /// Body.
    pub body: String,
}

/// The mail send result.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MailSentView {
    /// Messages sent.
    pub sent: usize,
}

/// What an administrator posts to edit a template.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct EditTemplate {
    /// Subject.
    pub subject: String,
    /// Body.
    pub body: String,
}

/// `GET /panel/hostname`.
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(get, path = "/api/v1/panel/hostname", operation_id = "getPanelHostname", responses((status = 200, body = HostnameView), (status = 401, description = "no session")))]
pub async fn get_hostname(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<HostnameView>, ApiError> {
    actor.require(Permission::PanelView)?;
    let hostname = state.panel.panel_hostname().await.map_err(ApiError::from)?;
    Ok(Json(HostnameView { hostname }))
}

/// `PUT /panel/hostname`.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for a blank hostname.
#[utoipa::path(put, path = "/api/v1/panel/hostname", operation_id = "setPanelHostname", request_body = SetHostname, responses((status = 200, body = HostnameView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation")))]
pub async fn set_hostname(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<SetHostname>,
) -> Result<Json<HostnameView>, ApiError> {
    actor.require(Permission::PanelUpdate)?;
    let hostname = state
        .panel
        .set_panel_hostname(actor.user_id, request.hostname)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(HostnameView { hostname }))
}

/// `GET /panel/info`.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(get, path = "/api/v1/panel/info", operation_id = "getPanelInfo", responses((status = 200, body = HostInfoView), (status = 401, description = "no session"), (status = 403, description = "refused")))]
pub async fn panel_info(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<HostInfoView>, ApiError> {
    actor.require(Permission::PanelView)?;
    let info = state.panel.host_info().map_err(ApiError::from)?;
    Ok(Json(HostInfoView {
        os: info.os,
        cpu_model: info.cpu_model,
        cpu_count: info.cpu_count,
        memory_total_mb: info.memory_total_mb,
        disk_total_gb: info.disk_total_gb,
        panel_version: info.panel_version,
        agent_version: info.agent_version,
        node_version: info.node_version,
        services: info
            .services
            .into_iter()
            .map(|service| ServiceStateView {
                name: service.name,
                active: service.active,
            })
            .collect(),
    }))
}

/// `POST /panel/services/restart`.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(post, path = "/api/v1/panel/services/restart", operation_id = "restartPanelServices", responses((status = 200, body = Vec<ServiceStateView>), (status = 401, description = "no session"), (status = 403, description = "refused")))]
pub async fn restart_services(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<Vec<ServiceStateView>>, ApiError> {
    actor.require(Permission::PanelUpdate)?;
    let services = state
        .panel
        .restart_services(actor.user_id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(
        services
            .into_iter()
            .map(|service| ServiceStateView {
                name: service.name,
                active: service.active,
            })
            .collect(),
    ))
}

/// `GET /panel/update-check`.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(get, path = "/api/v1/panel/update-check", operation_id = "checkPanelUpdate", responses((status = 200, body = UpdateView), (status = 401, description = "no session"), (status = 403, description = "refused")))]
pub async fn check_update(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<UpdateView>, ApiError> {
    actor.require(Permission::PanelView)?;
    if state.settings.demo_mode() {
        return Err(ApiError::forbidden());
    }
    let current_version = state.panel.panel_version().await.map_err(ApiError::from)?;
    let manifest = state.panel.check_update().await.map_err(ApiError::from)?;
    let target = manifest.and_then(|manifest| {
        is_newer(&manifest.version, &current_version).then_some(manifest.version)
    });
    Ok(Json(UpdateView {
        available: target.is_some(),
        version: target,
        current_version,
    }))
}

/// `POST /panel/update/apply`.
///
/// # Errors
///
/// Returns `403` for a non-root administrator, `404` when no update is
/// available, `409` when an update is running or a rollback is unresolved,
/// and `422` when a preflight check refuses the update.
#[utoipa::path(post, path = "/api/v1/panel/update/apply", operation_id = "applyPanelUpdate", request_body = ApplyUpdate, responses((status = 200, body = UpdateAppliedView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 409, description = "conflict"), (status = 422, description = "validation")))]
pub async fn apply_update(
    actor: Actor,
    State(state): State<AppState>,
    body: Bytes,
) -> Result<Json<UpdateAppliedView>, ApiError> {
    actor.require(Permission::RootAdmin)?;
    if state.settings.demo_mode() {
        return Err(ApiError::forbidden());
    }
    let request: ApplyUpdate = if body.is_empty() {
        ApplyUpdate::default()
    } else {
        serde_json::from_slice(&body)
            .map_err(|error| ApiError::bad_request(format!("invalid update request: {error}")))?
    };
    let version = state
        .panel
        .apply_update(
            actor.user_id,
            UpdateRequest {
                target_version: request.version,
                force: request.force,
                confirm_backup: request.confirm_backup,
                skip_backup: request.skip_backup,
            },
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(UpdateAppliedView { version }))
}

/// `GET /panel/update/status`.
///
/// # Errors
///
/// Returns `403` for a non-root administrator.
#[utoipa::path(get, path = "/api/v1/panel/update/status", operation_id = "getPanelUpdateStatus", responses((status = 200, body = UpdateStatusView), (status = 401, description = "no session"), (status = 403, description = "refused")))]
pub async fn update_status(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<UpdateStatusView>, ApiError> {
    actor.require(Permission::RootAdmin)?;
    let current_version = state.panel.panel_version().await.map_err(ApiError::from)?;
    let status = state.panel.update_status().await.map_err(ApiError::from)?;
    let dashboard_entry_enabled = state
        .settings
        .current_panel_settings()
        .dashboard_update_entry();
    let maintenance_bypass = state
        .panel
        .maintenance_bypass()
        .await
        .map_err(ApiError::from)?;
    Ok(Json(update_status_view(
        current_version,
        status.as_ref(),
        dashboard_entry_enabled,
        maintenance_bypass,
    )))
}

/// `GET /panel/certificate`.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(get, path = "/api/v1/panel/certificate", operation_id = "getPanelCertificate", responses((status = 200, body = CertificateView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn get_certificate(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<CertificateView>, ApiError> {
    actor.require(Permission::PanelView)?;
    let certificate = state
        .panel
        .panel_certificate()
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::from(DomainError::not_found("certificate")))?;
    Ok(Json(certificate_view(&certificate)))
}

/// `POST /panel/certificate`.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for invalid fields.
#[utoipa::path(post, path = "/api/v1/panel/certificate", operation_id = "installPanelCertificate", request_body = InstallCertificate, responses((status = 201, body = CertificateView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation")))]
pub async fn install_certificate(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<InstallCertificate>,
) -> Result<(StatusCode, Json<CertificateView>), ApiError> {
    actor.require(Permission::PanelUpdate)?;
    let expires_at = request
        .expires_at
        .parse::<jiff::Timestamp>()
        .map_err(|_| ApiError::bad_request("malformed expiry"))?;
    let certificate = state
        .panel
        .install_certificate(
            actor.user_id,
            request.domain,
            request.certificate_pem,
            request.private_key_pem,
            request.issuer,
            expires_at,
        )
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(certificate_view(&certificate))))
}

/// `POST /panel/certificate/issue`.
///
/// # Errors
///
/// Returns `403` for a non-administrator and propagates issuer failures.
#[utoipa::path(post, path = "/api/v1/panel/certificate/issue", operation_id = "issuePanelCertificate", request_body = IssueCertificate, responses((status = 201, body = CertificateView), (status = 401, description = "no session"), (status = 403, description = "refused")))]
pub async fn issue_certificate(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<IssueCertificate>,
) -> Result<(StatusCode, Json<CertificateView>), ApiError> {
    actor.require(Permission::PanelUpdate)?;
    let certificate = state
        .panel
        .issue_certificate(actor.user_id, request.domain, request.lets_encrypt)
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(certificate_view(&certificate))))
}

/// `GET /panel/support-access`.
///
/// # Errors
///
/// Returns `403` for a non-root administrator.
#[utoipa::path(get, path = "/api/v1/panel/support-access", operation_id = "getSupportAccess", responses((status = 200, body = SupportAccessView), (status = 401, description = "no session"), (status = 403, description = "refused")))]
pub async fn get_support_access(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<Option<SupportAccessView>>, ApiError> {
    actor.require(Permission::PanelView)?;
    let grant = state.panel.support_access().await.map_err(ApiError::from)?;
    Ok(Json(grant.map(|grant| SupportAccessView {
        active: grant.is_active(state.panel.now()),
        expires_at: grant.expires_at().to_string(),
        revoked: grant.is_revoked(),
        token: None,
    })))
}

/// `POST /panel/support-access`.
///
/// # Errors
///
/// Returns `403` for a non-root administrator and `422` for zero hours.
#[utoipa::path(post, path = "/api/v1/panel/support-access", operation_id = "grantSupportAccess", request_body = GrantSupportAccess, responses((status = 200, body = SupportAccessView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation")))]
pub async fn grant_support_access(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<GrantSupportAccess>,
) -> Result<Json<SupportAccessView>, ApiError> {
    actor.require(Permission::PanelUpdate)?;
    let (grant, token) = state
        .panel
        .grant_support_access(actor.user_id, request.hours)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(SupportAccessView {
        active: grant.is_active(state.panel.now()),
        expires_at: grant.expires_at().to_string(),
        revoked: grant.is_revoked(),
        token: Some(token),
    }))
}

/// `DELETE /panel/support-access`.
///
/// # Errors
///
/// Returns `403` for a non-root administrator and `404` when none exists.
#[utoipa::path(delete, path = "/api/v1/panel/support-access", operation_id = "revokeSupportAccess", responses((status = 200, body = SupportAccessView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn revoke_support_access(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<SupportAccessView>, ApiError> {
    actor.require(Permission::PanelUpdate)?;
    let grant = state
        .panel
        .revoke_support_access(actor.user_id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(SupportAccessView {
        active: grant.is_active(state.panel.now()),
        expires_at: grant.expires_at().to_string(),
        revoked: grant.is_revoked(),
        token: None,
    }))
}

/// The panel database backup.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PanelDatabaseBackupView {
    /// The dump size in bytes.
    pub bytes: usize,
    /// Where the archive was written.
    pub location: String,
    /// The dump content, base64-encoded so a binary dump survives JSON.
    pub content_base64: String,
}

/// `POST /panel/database/backup`.
///
/// # Errors
///
/// Returns `403` for a non-root administrator.
#[utoipa::path(post, path = "/api/v1/panel/database/backup", operation_id = "backupPanelDatabase", responses((status = 200, body = PanelDatabaseBackupView), (status = 401, description = "no session"), (status = 403, description = "refused")))]
pub async fn backup_database(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<PanelDatabaseBackupView>, ApiError> {
    actor.require(Permission::PanelUpdate)?;
    let archive = state
        .panel
        .backup_database(actor.user_id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(PanelDatabaseBackupView {
        bytes: archive.bytes.len(),
        location: archive.location,
        content_base64: base64::engine::general_purpose::STANDARD.encode(&archive.bytes),
    }))
}

/// What an administrator posts to restore a backup.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct RestoreDatabase {
    /// The backup content, base64-encoded as the backup endpoint returned it.
    pub content_base64: String,
    /// Explicit confirmation that the panel database is replaced.
    #[serde(default)]
    pub confirm: bool,
}

/// `POST /panel/database/restore`.
///
/// # Errors
///
/// Returns `403` for a non-root administrator, `422` for malformed base64,
/// and `422` without confirmation.
#[utoipa::path(post, path = "/api/v1/panel/database/restore", operation_id = "restorePanelDatabase", request_body = RestoreDatabase, responses((status = 204, description = "restored"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation")))]
pub async fn restore_database(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<RestoreDatabase>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::PanelUpdate)?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&request.content_base64)
        .map_err(|_| {
            ApiError::from(DomainError::validation(
                "content_base64",
                "malformed base64",
            ))
        })?;
    state
        .panel
        .restore_database(actor.user_id, bytes, request.confirm)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /panel/database/repair`.
///
/// # Errors
///
/// Returns `403` for a non-root administrator.
#[utoipa::path(post, path = "/api/v1/panel/database/repair", operation_id = "repairPanelDatabase", responses((status = 200, body = RepairView), (status = 401, description = "no session"), (status = 403, description = "refused")))]
pub async fn repair_database(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<RepairView>, ApiError> {
    actor.require(Permission::PanelUpdate)?;
    let result = state
        .panel
        .repair_database(actor.user_id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(RepairView { result }))
}

/// `GET /search`.
///
/// # Errors
///
/// Propagates storage failures.
#[utoipa::path(get, path = "/api/v1/search", operation_id = "searchPanel", params(SearchParams), responses((status = 200, body = http_core::PageOf<SearchHitView>), (status = 401, description = "no session")))]
pub async fn search(
    actor: Actor,
    State(state): State<AppState>,
    Query(params): Query<SearchParams>,
) -> Result<Json<Page<SearchHitView>>, ApiError> {
    let kind = text_filter(params.kind.as_deref());
    let sort = resolve_sort(params.sort.as_deref(), "label", &["label", "kind", "id"])?;
    let direction = SortDirection::parse(params.direction.as_deref())?;
    let hits = state
        .panel
        .search(actor.user_id, actor.is_admin(), &params.q)
        .await
        .map_err(ApiError::from)?;
    let mut views: Vec<SearchHitView> = hits
        .into_iter()
        .map(|hit| SearchHitView {
            kind: hit.kind,
            id: hit.id,
            label: hit.label,
        })
        .filter(|view| text_matches(&view.kind, kind.as_deref()))
        .collect();
    sort_strings(&mut views, direction, |view| match sort {
        "kind" => view.kind.clone(),
        "id" => view.id.clone(),
        _ => view.label.clone(),
    });
    let search = SearchPageQuery::from_parts(
        params.page,
        params.per_page,
        params.search.as_deref(),
        params.filter.as_deref(),
    );
    Ok(Json(search.filter_and_paginate(views, |view| {
        format!("{} {}", view.label, view.kind)
    })))
}

/// `GET /nodes/{id}/virtualization`.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(get, path = "/api/v1/nodes/{id}/virtualization", operation_id = "getNodeVirtualization", params(("id" = String, description = "The node id")), responses((status = 200, body = VirtualizationView), (status = 401, description = "no session"), (status = 403, description = "refused")))]
pub async fn get_node_virtualization(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<VirtualizationView>, ApiError> {
    actor.require(Permission::NodeView)?;
    let node: NodeId = id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed node id"))?;
    let config = state
        .panel
        .node_virtualization(node)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(VirtualizationView {
        kinds: config
            .kinds()
            .iter()
            .map(|kind| kind.as_str().to_owned())
            .collect(),
    }))
}

/// `PUT /nodes/{id}/virtualization`.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for unknown kinds.
#[utoipa::path(put, path = "/api/v1/nodes/{id}/virtualization", operation_id = "setNodeVirtualization", request_body = SetVirtualization, params(("id" = String, description = "The node id")), responses((status = 200, body = VirtualizationView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation")))]
pub async fn set_node_virtualization(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<SetVirtualization>,
) -> Result<Json<VirtualizationView>, ApiError> {
    actor.require(Permission::NodeUpdate)?;
    let node: NodeId = id
        .parse()
        .map_err(|_| ApiError::bad_request("malformed node id"))?;
    let mut kinds = Vec::new();
    for text in &request.kinds {
        let kind = VirtualizationKind::all()
            .into_iter()
            .find(|kind| kind.as_str() == text)
            .ok_or_else(|| {
                ApiError::from(DomainError::validation(
                    "kinds",
                    format!("unknown kind `{text}`"),
                ))
            })?;
        kinds.push(kind);
    }
    let config = state
        .panel
        .set_node_virtualization(actor.user_id, node, kinds)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(VirtualizationView {
        kinds: config
            .kinds()
            .iter()
            .map(|kind| kind.as_str().to_owned())
            .collect(),
    }))
}

/// `GET /panel/license`.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(get, path = "/api/v1/panel/license", operation_id = "getLicense", responses((status = 200, body = LicenseView), (status = 401, description = "no session"), (status = 403, description = "refused")))]
pub async fn get_license(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<LicenseView>, ApiError> {
    actor.require(Permission::PanelView)?;
    let info = state.panel.license().await.map_err(ApiError::from)?;
    Ok(Json(license_view(&info, state.panel.now())))
}

/// `PUT /panel/license`.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for a malformed expiry.
#[utoipa::path(put, path = "/api/v1/panel/license", operation_id = "saveLicense", request_body = SaveLicense, responses((status = 200, body = LicenseView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation")))]
pub async fn save_license(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<SaveLicense>,
) -> Result<Json<LicenseView>, ApiError> {
    actor.require(Permission::PanelUpdate)?;
    let expires_at = request
        .expires_at
        .map(|text| {
            text.parse::<jiff::Timestamp>()
                .map_err(|_| ApiError::bad_request("malformed expiry"))
        })
        .transpose()?;
    let info = state
        .panel
        .save_license(actor.user_id, request.valid, expires_at, request.limits)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(license_view(&info, state.panel.now())))
}

/// `GET /panel/cloud-setup`.
///
/// # Errors
///
/// Returns `403` for a non-administrator.
#[utoipa::path(get, path = "/api/v1/panel/cloud-setup", operation_id = "getCloudSetup", responses((status = 200, body = CloudSetupView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn get_cloud_setup(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<Json<CloudSetupView>, ApiError> {
    actor.require(Permission::PanelView)?;
    let setup = state
        .panel
        .cloud_setup()
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::from(DomainError::not_found("cloud setup")))?;
    Ok(Json(CloudSetupView {
        region: setup.region().to_owned(),
        node_group: setup.node_group().to_string(),
        default_template_ids: setup
            .default_template_ids()
            .iter()
            .map(ToString::to_string)
            .collect(),
    }))
}

/// `PUT /panel/cloud-setup`.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `422` for invalid fields.
#[utoipa::path(put, path = "/api/v1/panel/cloud-setup", operation_id = "saveCloudSetup", request_body = SaveCloudSetup, responses((status = 200, body = CloudSetupView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 422, description = "validation")))]
pub async fn save_cloud_setup(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<SaveCloudSetup>,
) -> Result<Json<CloudSetupView>, ApiError> {
    actor.require(Permission::PanelUpdate)?;
    let node_group: NodeGroupId = request.node_group.parse().map_err(ApiError::from)?;
    let templates = request
        .default_template_ids
        .iter()
        .map(|text| {
            uuid::Uuid::parse_str(text).map_err(|_| ApiError::bad_request("malformed template id"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let setup = state
        .panel
        .save_cloud_setup(actor.user_id, request.region, node_group, templates)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(CloudSetupView {
        region: setup.region().to_owned(),
        node_group: setup.node_group().to_string(),
        default_template_ids: setup
            .default_template_ids()
            .iter()
            .map(ToString::to_string)
            .collect(),
    }))
}

/// `POST /email/send`.
///
/// # Errors
///
/// Returns `403` for a non-administrator and propagates transport failures.
#[utoipa::path(post, path = "/api/v1/email/send", operation_id = "sendMail", request_body = SendMail, responses((status = 200, body = MailSentView), (status = 401, description = "no session"), (status = 403, description = "refused")))]
pub async fn send_mail(
    actor: Actor,
    State(state): State<AppState>,
    Json(request): Json<SendMail>,
) -> Result<Json<MailSentView>, ApiError> {
    actor.require(Permission::EmailUpdate)?;
    let user_id = request
        .user_id
        .map(|text| {
            text.parse::<UserId>()
                .map_err(|_| ApiError::bad_request("malformed user id"))
        })
        .transpose()?;
    let sent = state
        .panel
        .send_mail(actor.user_id, user_id, request.subject, request.body)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(MailSentView { sent }))
}

/// `POST /email/test`.
///
/// # Errors
///
/// Returns `403` for a non-administrator and reports transport failures.
#[utoipa::path(post, path = "/api/v1/email/test", operation_id = "testMailTransport", responses((status = 204, description = "sent"), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 503, description = "transport failed")))]
pub async fn test_mail_transport(
    actor: Actor,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiError> {
    actor.require(Permission::EmailUpdate)?;
    if state.settings.demo_mode() {
        return Err(ApiError::forbidden());
    }
    state
        .panel
        .test_email_transport(actor.audit())
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `PATCH /email/templates/{id}`.
///
/// # Errors
///
/// Returns `403` for a non-administrator, `404` for an unknown template, and
/// `422` for blank fields.
#[utoipa::path(patch, path = "/api/v1/email/templates/{id}", operation_id = "updateEmailTemplate", request_body = EditTemplate, params(("id" = String, description = "The template id")), responses((status = 200, body = super::EmailTemplateView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found"), (status = 422, description = "validation")))]
pub async fn update_email_template(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(request): Json<EditTemplate>,
) -> Result<Json<super::EmailTemplateView>, ApiError> {
    actor.require(Permission::EmailUpdate)?;
    let id: EmailTemplateId = id.parse().map_err(ApiError::from)?;
    let template = state
        .panel
        .update_email_template(id, request.subject, request.body)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(super::email_template_view(&template)))
}

/// `POST /email/templates/{id}/reset`.
///
/// # Errors
///
/// Returns `403` for a non-administrator and `404` for an unknown template.
#[utoipa::path(post, path = "/api/v1/email/templates/{id}/reset", operation_id = "resetEmailTemplate", params(("id" = String, description = "The template id")), responses((status = 200, body = super::EmailTemplateView), (status = 401, description = "no session"), (status = 403, description = "refused"), (status = 404, description = "not found")))]
pub async fn reset_email_template(
    actor: Actor,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<super::EmailTemplateView>, ApiError> {
    actor.require(Permission::EmailUpdate)?;
    let id: EmailTemplateId = id.parse().map_err(ApiError::from)?;
    let template = state
        .panel
        .reset_email_template(id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(super::email_template_view(&template)))
}

fn certificate_view(certificate: &domain_platform::PanelCertificate) -> CertificateView {
    CertificateView {
        domain: certificate.domain().to_owned(),
        certificate_pem: certificate.certificate_pem().to_owned(),
        issuer: certificate.issuer().to_owned(),
        expires_at: certificate.expires_at().to_string(),
        self_signed: certificate.is_self_signed(),
    }
}

fn update_status_view(
    current_version: String,
    status: Option<&UpdateStatus>,
    dashboard_entry_enabled: bool,
    maintenance_bypass: Option<String>,
) -> UpdateStatusView {
    let Some(status) = status else {
        return UpdateStatusView {
            current_version,
            state: None,
            target_version: None,
            steps: Vec::new(),
            failed_step: None,
            reason: None,
            started_at: None,
            finished_at: None,
            dashboard_entry_enabled,
            maintenance_bypass,
        };
    };
    UpdateStatusView {
        current_version,
        state: Some(status.state().as_str().to_owned()),
        target_version: Some(status.target_version().to_owned()),
        steps: status
            .steps()
            .iter()
            .map(|step| UpdateStepView {
                step: step.step.as_str().to_owned(),
                state: step.state.as_str().to_owned(),
                reason: step.reason.clone(),
            })
            .collect(),
        failed_step: status.failed_step().map(|step| step.as_str().to_owned()),
        reason: status.reason().map(ToOwned::to_owned),
        started_at: Some(status.started_at().to_string()),
        finished_at: status.finished_at().map(|time| time.to_string()),
        dashboard_entry_enabled,
        maintenance_bypass,
    }
}

fn license_view(info: &LicenseInfo, now: jiff::Timestamp) -> LicenseView {
    LicenseView {
        valid: info.is_valid(),
        expires_at: info.expires_at().map(|at| at.to_string()),
        limits: info.limits().clone(),
        warning: info.warning(now),
    }
}

/// Build the panel operations subrouter.
pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/panel/hostname",
            route_get(get_hostname).put(set_hostname),
        )
        .route("/api/v1/panel/info", route_get(panel_info))
        .route(
            "/api/v1/panel/services/restart",
            route_post(restart_services),
        )
        .route("/api/v1/panel/update-check", route_get(check_update))
        .route("/api/v1/panel/update/apply", route_post(apply_update))
        .route("/api/v1/panel/update/status", route_get(update_status))
        .route(
            "/api/v1/panel/certificate",
            route_get(get_certificate).post(install_certificate),
        )
        .route(
            "/api/v1/panel/certificate/issue",
            route_post(issue_certificate),
        )
        .route(
            "/api/v1/panel/support-access",
            route_get(get_support_access)
                .post(grant_support_access)
                .delete(revoke_support_access),
        )
        .route("/api/v1/panel/database/backup", route_post(backup_database))
        .route(
            "/api/v1/panel/database/restore",
            route_post(restore_database),
        )
        .route("/api/v1/panel/database/repair", route_post(repair_database))
        .route("/api/v1/search", route_get(search))
        .route(
            "/api/v1/nodes/{id}/virtualization",
            route_get(get_node_virtualization).put(set_node_virtualization),
        )
        .route(
            "/api/v1/panel/license",
            route_get(get_license).put(save_license),
        )
        .route(
            "/api/v1/panel/cloud-setup",
            route_get(get_cloud_setup).put(save_cloud_setup),
        )
        .route("/api/v1/email/send", route_post(send_mail))
        .route("/api/v1/email/test", route_post(test_mail_transport))
        .route(
            "/api/v1/email/templates/{id}",
            route_patch(update_email_template),
        )
        .route(
            "/api/v1/email/templates/{id}/reset",
            route_post(reset_email_template),
        )
}
