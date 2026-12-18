//! The shim answers the Wings remote contract captured in `ENDPOINTS.md`.
//!
//! Wings calls the panel for the server list, one server's configuration, its
//! install script, and to report what happened. The shim holds that state in
//! memory, filled from what the agent received over gRPC, and never reaches the
//! panel's database.

use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

use agent_core::state::InstanceState;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The identity Wings authenticates with.
///
/// The fork sends `Authorization: Bearer <token_id>.<token>` and repeats both in
/// the user agent; the shim accepts the pair from its configuration and refuses
/// anything else with a 4xx, which Wings does not retry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credentials {
    /// The token id, the part before the dot.
    pub token_id: String,
    /// The token, the part after the dot.
    pub token: String,
}

impl Credentials {
    /// Build the pair.
    #[must_use]
    pub fn new(token_id: impl Into<String>, token: impl Into<String>) -> Self {
        Self {
            token_id: token_id.into(),
            token: token.into(),
        }
    }

    /// Whether a request's headers carry this pair.
    fn accepts(&self, headers: &HeaderMap) -> bool {
        let Some(value) = headers.get("authorization") else {
            return false;
        };
        let Ok(value) = value.to_str() else {
            return false;
        };
        let Some(bearer) = value.strip_prefix("Bearer ") else {
            return false;
        };
        let Some((token_id, token)) = bearer.split_once('.') else {
            return false;
        };

        token_id == self.token_id && token == self.token
    }
}

/// One server as Wings needs it: an id and the two raw documents it passes to
/// the process.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerRecord {
    /// The server's uuid, which is the panel's server id.
    pub uuid: String,
    /// Raw JSON the process reads.
    pub settings: Value,
    /// Raw JSON the process reads.
    pub process_configuration: Value,
    /// The installation script.
    pub install: InstallScript,
    /// What the shim last heard about the server's state.
    pub state: InstanceState,
}

/// The script Wings runs to install a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallScript {
    /// The image the installer runs in.
    pub container_image: String,
    /// The installer's entrypoint.
    pub entrypoint: String,
    /// The script itself.
    pub script: String,
}

/// What Wings reported after an install, an archive, or a transfer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Report {
    /// Whether the run succeeded.
    pub successful: bool,
    /// Whether it was a reinstall.
    pub reinstall: bool,
}

/// One activity record Wings reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActivityRecord {
    /// The user id that performed the action, when known.
    #[serde(default)]
    pub user: Option<String>,
    /// The server id the event concerns.
    #[serde(default)]
    pub server: Option<String>,
    /// The event name.
    #[serde(default)]
    pub event: String,
    /// Event-specific metadata.
    #[serde(default)]
    pub metadata: Value,
    /// The client address, when reported.
    #[serde(default)]
    pub ip: Option<String>,
    /// The reported timestamp.
    #[serde(default)]
    pub timestamp: Option<String>,
}

/// The shim's whole state: the credentials and the servers.
#[derive(Debug, Clone)]
pub struct Shim {
    credentials: Credentials,
    servers: Arc<RwLock<BTreeMap<String, ServerRecord>>>,
    reports: Arc<RwLock<Vec<(String, String)>>>,
    activity: Arc<RwLock<Vec<ActivityRecord>>>,
}

impl Shim {
    /// Build a shim that answers for these credentials.
    #[must_use]
    pub fn new(credentials: Credentials) -> Self {
        Self {
            credentials,
            servers: Arc::new(RwLock::new(BTreeMap::new())),
            reports: Arc::new(RwLock::new(Vec::new())),
            activity: Arc::new(RwLock::new(Vec::new())),
        }
    }

    /// Add or replace a server, which is how the agent's data arrives.
    ///
    /// # Panics
    ///
    /// Panics only if a previous holder of the map's lock panicked, which this
    /// code never does.
    pub fn put(&self, record: ServerRecord) {
        self.servers
            .write()
            .expect("the shim's map is never poisoned by this code")
            .insert(record.uuid.clone(), record);
    }

    /// Remove a server, so Wings stops seeing it.
    ///
    /// # Panics
    ///
    /// Panics only if a previous holder of the map's lock panicked.
    pub fn remove(&self, uuid: &str) {
        self.servers
            .write()
            .expect("the shim's map is never poisoned by this code")
            .remove(uuid);
    }

    /// The state the shim last heard for one server.
    ///
    /// # Panics
    ///
    /// Panics only if a previous holder of the map's lock panicked.
    #[must_use]
    pub fn state_of(&self, uuid: &str) -> Option<InstanceState> {
        self.servers
            .read()
            .expect("the shim's map is never poisoned by this code")
            .get(uuid)
            .map(|record| record.state)
    }

    /// The reports Wings sent, in order, as `(what, outcome)`.
    ///
    /// # Panics
    ///
    /// Panics only if a previous holder of the log's lock panicked.
    #[must_use]
    pub fn reports(&self) -> Vec<(String, String)> {
        self.reports
            .read()
            .expect("the shim's log is never poisoned by this code")
            .clone()
    }

    /// Drain the activity records Wings reported since the last drain.
    ///
    /// # Panics
    ///
    /// Panics only if a previous holder of the buffer's lock panicked.
    #[must_use]
    pub fn drain_activity(&self) -> Vec<ActivityRecord> {
        let mut activity = self
            .activity
            .write()
            .expect("the shim's activity buffer is never poisoned by this code");
        std::mem::take(&mut *activity)
    }

    fn record(&self, what: &str, outcome: &str) {
        self.reports
            .write()
            .expect("the shim's log is never poisoned by this code")
            .push((what.to_owned(), outcome.to_owned()));
    }

    /// The router Wings talks to.
    pub fn router(self) -> Router {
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
            .route("/api/remote/sftp/auth", post(post_sftp_auth))
            .fallback(not_implemented)
            .with_state(self)
    }
}

/// A shim answer, in the shape Wings parses.
#[derive(Debug)]
enum Failure {
    /// The credentials were not the configured pair.
    Unauthorized,
    /// The shim does not know that server.
    NotFound,
    /// The shim answers this path deliberately, naming it in the log.
    NotImplemented(String),
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let (status, detail) = match self {
            Self::Unauthorized => (StatusCode::UNAUTHORIZED, "invalid credentials"),
            Self::NotFound => (StatusCode::NOT_FOUND, "the panel does not know that server"),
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

/// Refuse a request whose credentials are not the configured pair.
fn authorize(shim: &Shim, headers: &HeaderMap) -> Result<(), Failure> {
    if shim.credentials.accepts(headers) {
        Ok(())
    } else {
        Err(Failure::Unauthorized)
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
    authorize(&shim, &headers)?;

    let servers = shim
        .servers
        .read()
        .expect("the shim's map is never poisoned by this code");
    let total = servers.len();
    let per_page = query.per_page.max(1);
    let start = query.page.saturating_mul(per_page);
    let page: Vec<Value> = servers
        .values()
        .skip(start)
        .take(per_page)
        .map(|record| {
            json!({
                "uuid": record.uuid,
                "settings": record.settings,
                "process_configuration": record.process_configuration,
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
    authorize(&shim, &headers)?;

    let servers = shim
        .servers
        .read()
        .expect("the shim's map is never poisoned by this code");
    let record = servers.get(&uuid).ok_or(Failure::NotFound)?;

    Ok(Json(json!({
        "settings": record.settings,
        "process_configuration": record.process_configuration,
    })))
}

async fn get_install(
    State(shim): State<Shim>,
    headers: HeaderMap,
    Path(uuid): Path<String>,
) -> Result<Json<InstallScript>, Failure> {
    authorize(&shim, &headers)?;

    let servers = shim
        .servers
        .read()
        .expect("the shim's map is never poisoned by this code");

    Ok(Json(
        servers.get(&uuid).ok_or(Failure::NotFound)?.install.clone(),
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
    authorize(&shim, &headers)?;
    shim.record(
        &format!("install {uuid}"),
        if report.successful {
            "success"
        } else {
            "failure"
        },
    );
    let outcome = if report.reinstall {
        "reinstall"
    } else if report.successful {
        "installed"
    } else {
        "install-failed"
    };
    shim.record(&uuid, outcome);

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
    authorize(&shim, &headers)?;
    shim.record(
        &format!("archive {uuid}"),
        if flag.successful {
            "success"
        } else {
            "failure"
        },
    );

    Ok(StatusCode::NO_CONTENT)
}

async fn post_transfer(
    State(shim): State<Shim>,
    headers: HeaderMap,
    Path((uuid, state)): Path<(String, String)>,
) -> Result<StatusCode, Failure> {
    authorize(&shim, &headers)?;
    shim.record(&format!("transfer {uuid}"), &state);

    Ok(StatusCode::NO_CONTENT)
}

/// What Wings posts when a server changes state.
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
    authorize(&shim, &headers)?;

    let state = state_from_wings(&change.data.new_state);
    if let Some(record) = shim
        .servers
        .write()
        .expect("the shim's map is never poisoned by this code")
        .get_mut(&uuid)
    {
        record.state = state;
    }
    shim.record(
        &format!("status {uuid}"),
        &format!(
            "{} -> {}",
            change.data.previous_state, change.data.new_state
        ),
    );

    Ok(StatusCode::NO_CONTENT)
}

/// The state Wings names, as the agent names it.
///
/// Wings has more states than the agent's protocol carries, so the ones it has
/// no equivalent for report what the process is doing at that moment.
fn state_from_wings(name: &str) -> InstanceState {
    match name {
        "running" => InstanceState::Running,
        "starting" | "restoring_backup" | "installing" => InstanceState::Provisioning,
        "stopping" | "offline" => InstanceState::Stopped,
        _ => InstanceState::Error,
    }
}

async fn reset(State(shim): State<Shim>, headers: HeaderMap) -> Result<StatusCode, Failure> {
    authorize(&shim, &headers)?;
    shim.record("reset", "success");

    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
struct ActivityBatch {
    #[serde(default)]
    data: Vec<ActivityRecord>,
}

async fn post_activity(
    State(shim): State<Shim>,
    headers: HeaderMap,
    Json(batch): Json<ActivityBatch>,
) -> Result<StatusCode, Failure> {
    authorize(&shim, &headers)?;
    shim.activity
        .write()
        .expect("the shim's activity buffer is never poisoned by this code")
        .extend(batch.data);
    shim.record("activity", "recorded");

    Ok(StatusCode::NO_CONTENT)
}

/// What Wings posts to validate SFTP credentials.
#[derive(Debug, Deserialize)]
struct SftpRequest {
    username: String,
}

async fn post_sftp_auth(
    State(shim): State<Shim>,
    headers: HeaderMap,
    Json(request): Json<SftpRequest>,
) -> Result<Json<Value>, Failure> {
    authorize(&shim, &headers)?;

    // The agent owns the credentials; this phase has no SFTP surface, so a
    // request is refused in the shape Wings reads as "wrong credentials".
    let _ = request.username;

    Err(Failure::Unauthorized)
}

/// The backup parts Wings fetches before an upload or restore.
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
) -> Result<Json<Value>, Failure> {
    authorize(&shim, &headers)?;
    shim.record(
        &format!("backup {backup}"),
        &format!("parts for {} bytes", query.size),
    );

    Ok(Json(json!({
        "parts": [{
            "url": format!("http://127.0.0.1:8081/api/remote/backups/{backup}"),
            "part_number": 1,
        }],
    })))
}

async fn post_backup(
    State(shim): State<Shim>,
    headers: HeaderMap,
    Path(backup): Path<String>,
) -> Result<StatusCode, Failure> {
    authorize(&shim, &headers)?;
    shim.record(&format!("backup {backup}"), "completed");

    Ok(StatusCode::NO_CONTENT)
}

async fn post_restore(
    State(shim): State<Shim>,
    headers: HeaderMap,
    Path(backup): Path<String>,
) -> Result<StatusCode, Failure> {
    authorize(&shim, &headers)?;
    shim.record(&format!("restore {backup}"), "completed");

    Ok(StatusCode::NO_CONTENT)
}

async fn not_implemented(uri: axum::http::Uri) -> Failure {
    Failure::NotImplemented(uri.path().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wings_states_map_to_the_agents() {
        assert_eq!(state_from_wings("running"), InstanceState::Running);
        assert_eq!(state_from_wings("starting"), InstanceState::Provisioning);
        assert_eq!(state_from_wings("stopping"), InstanceState::Stopped);
        assert_eq!(state_from_wings("install_failed"), InstanceState::Error);
    }

    #[test]
    fn only_the_configured_pair_is_accepted() {
        let credentials = Credentials::new("leaf-dev-node", "leaf-dev-token");
        let mut headers = HeaderMap::new();

        headers.insert(
            "authorization",
            "Bearer leaf-dev-node.leaf-dev-token"
                .parse()
                .expect("ascii"),
        );
        assert!(credentials.accepts(&headers));

        headers.insert(
            "authorization",
            "Bearer leaf-dev-node.wrong".parse().expect("ascii"),
        );
        assert!(!credentials.accepts(&headers));

        headers.insert(
            "authorization",
            "Bearer leaf-dev-node".parse().expect("ascii"),
        );
        assert!(!credentials.accepts(&headers));
    }
}
