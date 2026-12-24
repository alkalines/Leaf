//! Router tests for tasks, bulk operations, audit logs, monitoring samples,
//! and alerts.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_nodes::{Node, NodeRepository, NodeStatus};
use domain_operations::{Alert, AlertId, AlertKind, AlertSeverity, TaskId};
use domain_servers::{Server, ServerKind, ServerOwner, ServerRepository, ServerSpec};
use http_core::testing::Harness;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_operations::router(&harness.state))
        .layer(SessionManagerLayer::new(harness.store.clone()))
        .with_state(harness.state.clone())
}

async fn send(app: &Router, request: Request<Body>) -> Response {
    app.clone()
        .oneshot(request)
        .await
        .expect("the router answers")
}

async fn json(response: Response) -> serde_json::Value {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("the body reads");
    serde_json::from_slice(&bytes).expect("a JSON body")
}

async fn login(app: &Router, email: &str, password: &str) -> String {
    let body = format!(r#"{{"identifier":"{email}","password":"{password}"}}"#);
    let response = send(
        app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/sessions")
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK, "login succeeds");
    response
        .headers()
        .get("set-cookie")
        .expect("a session cookie")
        .to_str()
        .expect("an ascii cookie")
        .split(';')
        .next()
        .expect("the name=value pair")
        .to_owned()
}

async fn call(
    app: &Router,
    method: &str,
    cookie: &str,
    path: &str,
    body: Option<serde_json::Value>,
) -> Response {
    let builder = Request::builder()
        .method(method)
        .uri(path)
        .header("cookie", cookie)
        .header("content-type", "application/json");
    let body = body.map_or_else(Body::empty, |value| Body::from(value.to_string()));
    send(app, builder.body(body).expect("a valid request")).await
}

async fn post_node_activity(
    harness: &Harness,
    app: &Router,
    node: NodeId,
    authorization: Option<&str>,
    body: serde_json::Value,
) -> Response {
    if let Some(value) = authorization
        && let Some(rest) = value.strip_prefix("Bearer ")
        && let Some((node_text, _)) = rest.split_once('.')
        && let Ok(sealed_node) = node_text.parse::<NodeId>()
        && let Ok((request, session, request_id)) = harness
            .sealed_node_request(
                "POST",
                &format!("/api/v1/nodes/{node}/activity"),
                sealed_node,
                value,
                Some(body.clone()),
            )
            .await
    {
        let response = send(app, request).await;
        return harness
            .open_node_response(&session, &request_id, response)
            .await;
    }
    let mut builder = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/nodes/{node}/activity"))
        .header("content-type", "application/json");
    if let Some(authorization) = authorization {
        builder = builder.header("authorization", authorization);
    }
    send(
        app,
        builder
            .body(Body::from(body.to_string()))
            .expect("a valid request"),
    )
    .await
}

fn server(owner: UserId, node: NodeId, name: &str) -> Server {
    Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        node,
        name.to_owned(),
        ServerKind::Container,
        ServerSpec::builder()
            .cores(1)
            .memory_mb(512)
            .disk_gb(10)
            .image("images:alpine/3.22")
            .build()
            .expect("a valid spec"),
    )
    .expect("a valid server")
}

struct Fixture {
    harness: Harness,
    admin: String,
    admin_id: UserId,
    owner: String,
    owner_id: UserId,
    node: NodeId,
}

async fn fixture() -> Fixture {
    let node = NodeId::new();
    let harness = Harness::new(node);
    let app = app(&harness);
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    let owner = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    Fixture {
        admin: login(&app, "admin@example.com", "pw").await,
        admin_id: admin.id(),
        owner: login(&app, "owner@example.com", "pw").await,
        owner_id: owner.id(),
        harness,
        node,
    }
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the task scenario covers queueing, filtering, progress, completion, and cancellation"
)]
async fn tasks_are_queued_filtered_and_follow_the_status_machine() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/tasks",
        Some(serde_json::json!({
            "task_type": "backup",
            "subject_kind": "server",
            "subject_id": ServerId::new().to_string()
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let task = json(created).await;
    assert_eq!(task["task_type"], "backup");
    assert_eq!(task["status"], "queued");
    assert_eq!(task["progress"], 0);
    let id = task["id"].as_str().expect("an id");

    let bad_type = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/tasks",
        Some(serde_json::json!({
            "task_type": "explode",
            "subject_kind": "panel"
        })),
    )
    .await;
    assert_eq!(bad_type.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let bad_subject = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/tasks",
        Some(serde_json::json!({
            "task_type": "backup",
            "subject_kind": "cluster"
        })),
    )
    .await;
    assert_eq!(bad_subject.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let panel = json(
        call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/tasks",
            Some(serde_json::json!({
                "task_type": "recipe",
                "subject_kind": "panel"
            })),
        )
        .await,
    )
    .await;
    assert_eq!(panel["subject"], "panel");

    let listed = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/tasks?status=queued",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(listed["data"].as_array().expect("a page").len(), 2);

    let bad_filter = call(
        &app,
        "GET",
        &fixture.admin,
        "/api/v1/tasks?status=sleeping",
        None,
    )
    .await;
    assert_eq!(bad_filter.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let single = call(
        &app,
        "GET",
        &fixture.owner,
        &format!("/api/v1/tasks/{id}"),
        None,
    )
    .await;
    assert_eq!(single.status(), StatusCode::OK);

    let early_progress = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/tasks/{id}/progress"),
        Some(serde_json::json!({ "percent": 50 })),
    )
    .await;
    assert_eq!(early_progress.status(), StatusCode::CONFLICT);

    let started = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/tasks/{id}/start"),
        None,
    )
    .await;
    assert_eq!(started.status(), StatusCode::OK);
    assert_eq!(json(started).await["status"], "running");

    let progressed = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/tasks/{id}/progress"),
        Some(serde_json::json!({ "percent": 150 })),
    )
    .await;
    assert_eq!(progressed.status(), StatusCode::OK);
    assert_eq!(json(progressed).await["progress"], 100);

    let succeeded = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/tasks/{id}/succeed"),
        Some(serde_json::json!({ "result": { "ok": true } })),
    )
    .await;
    assert_eq!(succeeded.status(), StatusCode::OK);
    let succeeded = json(succeeded).await;
    assert_eq!(succeeded["status"], "succeeded");
    assert_eq!(succeeded["result"]["ok"], true);

    let again = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/tasks/{id}/cancel"),
        None,
    )
    .await;
    assert_eq!(again.status(), StatusCode::CONFLICT);

    let cancellable = json(
        call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/tasks",
            Some(serde_json::json!({
                "task_type": "recipe",
                "subject_kind": "panel"
            })),
        )
        .await,
    )
    .await;
    let cancellable_id = cancellable["id"].as_str().expect("an id");
    let cancelled = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/tasks/{cancellable_id}/cancel"),
        None,
    )
    .await;
    assert_eq!(cancelled.status(), StatusCode::OK);
    assert_eq!(json(cancelled).await["status"], "cancelled");

    let active = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/tasks?active=true",
            None,
        )
        .await,
    )
    .await;
    let active_tasks = active["data"].as_array().expect("a page");
    assert_eq!(active_tasks.len(), 1);
    assert_eq!(active_tasks[0]["status"], "queued");

    let unknown = call(
        &app,
        "GET",
        &fixture.admin,
        &format!("/api/v1/tasks/{}", TaskId::new()),
        None,
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn bulk_actions_require_an_administrator_and_report_each_server() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let mut record = server(fixture.owner_id, fixture.node, "web");
    record.mark_running().expect("provisioning starts");
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");
    let server_id = record.id().to_string();

    let response = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/servers/bulk",
        Some(serde_json::json!({
            "action": "stop",
            "servers": [server_id, ServerId::new().to_string()]
        })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let report = json(response).await;
    assert_eq!(report["action"], "stop");
    assert_eq!(report["tasks"].as_array().expect("tasks").len(), 1);
    assert_eq!(report["failures"].as_array().expect("failures").len(), 1);

    let refused = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/servers/bulk",
        Some(serde_json::json!({ "action": "stop", "servers": [server_id] })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let bad_action = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/servers/bulk",
        Some(serde_json::json!({ "action": "levitate", "servers": [server_id] })),
    )
    .await;
    assert_eq!(bad_action.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let bad_server = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/servers/bulk",
        Some(serde_json::json!({ "action": "stop", "servers": ["not-a-uuid"] })),
    )
    .await;
    assert_eq!(bad_server.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the monitoring scenario covers samples, CPU policy suspension, alerts, and acknowledgement"
)]
async fn monitoring_samples_and_alerts_enforce_the_cpu_policy() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let node_sample = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/nodes/{}/samples", fixture.node),
        Some(serde_json::json!({ "metric": "load", "value": 0.75 })),
    )
    .await;
    assert_eq!(node_sample.status(), StatusCode::CREATED);
    let sample = json(node_sample).await;
    assert_eq!(sample["metric"], "load");
    assert_eq!(sample["node_id"], fixture.node.to_string());

    let blank_metric = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/nodes/{}/samples", fixture.node),
        Some(serde_json::json!({ "metric": " ", "value": 1.0 })),
    )
    .await;
    assert_eq!(blank_metric.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let missing_metric = call(
        &app,
        "GET",
        &fixture.admin,
        &format!("/api/v1/nodes/{}/samples", fixture.node),
        None,
    )
    .await;
    assert_eq!(missing_metric.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let from = "2026-12-14T00:00:00Z";
    let node_samples = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            &format!(
                "/api/v1/nodes/{}/samples?metric=load&from={from}",
                fixture.node
            ),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(node_samples["data"].as_array().expect("a list").len(), 1);
    assert_eq!(node_samples["meta"]["total"], 1);

    let mut record = server(fixture.owner_id, fixture.node, "web");
    record.mark_running().expect("provisioning starts");
    fixture
        .harness
        .servers
        .create(&record)
        .await
        .expect("stored");
    let server_id = record.id().to_string();

    let suspicious = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/servers/{server_id}/samples"),
        Some(serde_json::json!({ "metric": "cpu", "value": 95.0 })),
    )
    .await;
    assert_eq!(suspicious.status(), StatusCode::CREATED);

    let suspending = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/servers/{server_id}/samples"),
        Some(serde_json::json!({
            "metric": "cpu",
            "value": 95.0,
            "sustained_minutes": 10,
            "cpu_policy": {
                "enabled": true,
                "threshold_percent": 90,
                "window_minutes": 5
            }
        })),
    )
    .await;
    assert_eq!(suspending.status(), StatusCode::CREATED);

    let suspended = fixture
        .harness
        .servers
        .find_by_id(record.id())
        .await
        .expect("lookup works")
        .expect("stored");
    assert!(suspended.is_suspended());

    let alerts = json(call(&app, "GET", &fixture.admin, "/api/v1/alerts", None).await).await;
    let alerts = alerts["data"].as_array().expect("a list");
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0]["kind"], "cpu_auto_suspend");
    assert_eq!(alerts[0]["active"], true);
    let alert_id = alerts[0]["id"].as_str().expect("an id");

    let acknowledged = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/alerts/{alert_id}/acknowledge"),
        None,
    )
    .await;
    assert_eq!(acknowledged.status(), StatusCode::OK);
    let acknowledged = json(acknowledged).await;
    assert_eq!(acknowledged["active"], false);
    assert_eq!(
        acknowledged["acknowledged_by"],
        fixture.admin_id.to_string()
    );

    let again = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/alerts/{alert_id}/acknowledge"),
        None,
    )
    .await;
    assert_eq!(again.status(), StatusCode::CONFLICT);

    let unknown = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/alerts/{}/acknowledge", AlertId::new()),
        None,
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);

    let refused = call(&app, "GET", &fixture.owner, "/api/v1/alerts", None).await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let refused_samples = call(
        &app,
        "GET",
        &fixture.owner,
        &format!("/api/v1/servers/{server_id}/samples?metric=cpu"),
        None,
    )
    .await;
    assert_eq!(refused_samples.status(), StatusCode::OK);

    let stranger = {
        fixture
            .harness
            .state
            .auth
            .register("stranger@example.com", "pw")
            .await
            .expect("registers");
        login(&app, "stranger@example.com", "pw").await
    };
    let hidden = call(
        &app,
        "GET",
        &stranger,
        &format!("/api/v1/servers/{server_id}/samples?metric=cpu"),
        None,
    )
    .await;
    assert_eq!(hidden.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn an_alert_raised_directly_can_be_listed_since_a_cutoff() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let alert = Alert::raise(
        AlertId::new(),
        AlertKind::NodeOffline,
        AlertSeverity::Warning,
        Some(fixture.node),
        None,
        "node stopped reporting".to_owned(),
        "2026-12-15T10:00:00Z".parse().expect("a timestamp"),
    );
    fixture
        .harness
        .state
        .operations
        .raise_alert(alert)
        .await
        .expect("stored");

    let listed = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/alerts?since=2026-12-15T09:00:00Z",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(listed["data"].as_array().expect("a list").len(), 1);

    let future = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/alerts?since=2027-01-01T00:00:00Z",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(future["data"].as_array().expect("a list").len(), 0);

    let malformed = call(
        &app,
        "GET",
        &fixture.admin,
        "/api/v1/alerts?since=tomorrow",
        None,
    )
    .await;
    assert_eq!(malformed.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn monitoring_permissions_gate_their_own_routes() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let refused_sample = call(
        &app,
        "POST",
        &fixture.owner,
        &format!("/api/v1/nodes/{}/samples", NodeId::new()),
        Some(serde_json::json!({ "metric": "cpu", "value": 0.5 })),
    )
    .await;
    assert_eq!(refused_sample.status(), StatusCode::FORBIDDEN);

    let monitoring = fixture
        .harness
        .state
        .auth
        .register("monitoring@example.com", "pw")
        .await
        .expect("registers");
    fixture
        .harness
        .grant(monitoring.id(), domain_access::Permission::MonitoringView)
        .await;
    let monitoring_cookie = login(&app, "monitoring@example.com", "pw").await;

    let alerts = call(&app, "GET", &monitoring_cookie, "/api/v1/alerts", None).await;
    assert_eq!(alerts.status(), StatusCode::OK);

    let refused_alerts = call(&app, "GET", &fixture.owner, "/api/v1/alerts", None).await;
    assert_eq!(refused_alerts.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the scenario covers owner feed, admin hiding, stranger refusal, and global feed"
)]
async fn activity_feeds_filter_visibility_and_hide_administrator_actions() {
    use leaf_kernel::id::UserId;

    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let server = server(fixture.owner_id, fixture.node, "activity-srv");
    fixture
        .harness
        .state
        .servers
        .servers()
        .create(&server)
        .await
        .expect("creates the server");
    fixture
        .harness
        .state
        .audit
        .record_activity(
            &domain_audit::ActivityDraft::new(
                domain_audit::AuditEvent::ServerRename,
                Some(domain_audit::Actor::user(
                    fixture.owner_id,
                    fixture.owner_id.to_string(),
                    None,
                    domain_audit::AuthMethod::Session,
                )),
                fixture.harness.state.clock.now(),
            )
            .with_server(server.id())
            .with_subject(domain_audit::AuditSubject::server(server.id(), None))
            .with_ip(Some("10.0.0.7".to_owned())),
        )
        .await
        .expect("records activity");
    fixture
        .harness
        .state
        .audit
        .record_activity(
            &domain_audit::ActivityDraft::new(
                domain_audit::AuditEvent::ServerPowerStart,
                Some(domain_audit::Actor::user(
                    fixture.admin_id,
                    fixture.admin_id.to_string(),
                    None,
                    domain_audit::AuthMethod::Session,
                )),
                fixture.harness.state.clock.now(),
            )
            .with_server(server.id())
            .with_subject(domain_audit::AuditSubject::server(server.id(), None))
            .with_ip(Some("10.0.0.8".to_owned())),
        )
        .await
        .expect("records activity");

    let owner_feed = call(
        &app,
        "GET",
        &fixture.owner,
        &format!("/api/v1/servers/{}/activity", server.id()),
        None,
    )
    .await;
    assert_eq!(owner_feed.status(), StatusCode::OK);
    let owner_feed = json(owner_feed).await;
    let owner_records = owner_feed["data"].as_array().expect("an array");
    assert_eq!(owner_records.len(), 2);
    let renamed = owner_records
        .iter()
        .find(|record| record["event"] == "server:rename")
        .expect("a rename record");
    assert_eq!(renamed["ip"], "10.0.0.7");

    let stranger = fixture
        .harness
        .state
        .auth
        .register("stranger@example.com", "pw")
        .await
        .expect("registers");
    let _ = stranger;
    let stranger_cookie = login(&app, "stranger@example.com", "pw").await;
    let refused = call(
        &app,
        "GET",
        &stranger_cookie,
        &format!("/api/v1/servers/{}/activity", server.id()),
        None,
    )
    .await;
    assert_eq!(refused.status(), StatusCode::NOT_FOUND);

    fixture
        .harness
        .state
        .activity_hide_admin
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let hidden = json(
        call(
            &app,
            "GET",
            &fixture.owner,
            &format!("/api/v1/servers/{}/activity", server.id()),
            None,
        )
        .await,
    )
    .await;
    let hidden_records = hidden["data"].as_array().expect("an array");
    assert_eq!(hidden_records.len(), 2);
    let admin_record = hidden_records
        .iter()
        .find(|record| record["event"] == "server:power.start")
        .expect("the administrator action stays visible");
    assert!(admin_record["ip"].is_null());
    let owner_record = hidden_records
        .iter()
        .find(|record| record["event"] == "server:rename")
        .expect("the owner record stays visible");
    assert_eq!(owner_record["ip"], "10.0.0.7");
    fixture
        .harness
        .state
        .activity_hide_admin
        .store(false, std::sync::atomic::Ordering::Relaxed);

    let global = call(&app, "GET", &fixture.admin, "/api/v1/admin/activity", None).await;
    assert_eq!(global.status(), StatusCode::OK);
    let global = json(global).await;
    let global = global["data"].as_array().expect("an array");
    assert!(
        global
            .iter()
            .any(|record| record["event"] == "server:rename")
    );
    assert!(
        global
            .iter()
            .any(|record| record["event"] == "server:power.start")
    );

    let _ = UserId::new();
}

#[expect(
    clippy::too_many_lines,
    reason = "the scenario seeds activity for four actors and checks both the visible and hidden feeds"
)]
#[tokio::test]
async fn server_activity_omits_admin_records_and_keeps_subuser_activity() {
    use domain_access::{ServerPermissionSet, Subuser, SubuserId, SubuserRepository as _};

    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let server = server(fixture.owner_id, fixture.node, "visibility-srv");
    fixture
        .harness
        .state
        .servers
        .servers()
        .create(&server)
        .await
        .expect("creates the server");
    let member = fixture
        .harness
        .state
        .auth
        .register("member@example.com", "pw")
        .await
        .expect("registers");
    fixture
        .harness
        .subusers
        .create(&Subuser::new(
            SubuserId::new(),
            server.id(),
            member.id(),
            ServerPermissionSet::new([]),
        ))
        .await
        .expect("subuser stored");

    for (event, actor) in [
        (
            domain_audit::AuditEvent::AdminServerLimitsUpdated,
            fixture.admin_id,
        ),
        (domain_audit::AuditEvent::ServerPowerStart, fixture.admin_id),
        (domain_audit::AuditEvent::ServerFileWrite, member.id()),
        (domain_audit::AuditEvent::ServerRename, fixture.owner_id),
    ] {
        fixture
            .harness
            .state
            .audit
            .record_activity(
                &domain_audit::ActivityDraft::new(
                    event,
                    Some(domain_audit::Actor::user(
                        actor,
                        actor.to_string(),
                        None,
                        domain_audit::AuthMethod::Session,
                    )),
                    fixture.harness.state.clock.now(),
                )
                .with_server(server.id())
                .with_subject(domain_audit::AuditSubject::server(server.id(), None))
                .with_ip(Some("10.0.0.1".to_owned())),
            )
            .await
            .expect("records activity");
    }

    let visible = json(
        call(
            &app,
            "GET",
            &fixture.owner,
            &format!("/api/v1/servers/{}/activity", server.id()),
            None,
        )
        .await,
    )
    .await;
    let events: Vec<&str> = visible["data"]
        .as_array()
        .expect("an array")
        .iter()
        .map(|record| record["event"].as_str().expect("event"))
        .collect();
    assert!(!events.contains(&"admin:server.limits"));
    assert!(events.contains(&"server:power.start"));
    assert!(events.contains(&"server:file.write"));
    assert!(events.contains(&"server:rename"));

    fixture
        .harness
        .state
        .activity_hide_admin
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let hidden = json(
        call(
            &app,
            "GET",
            &fixture.owner,
            &format!("/api/v1/servers/{}/activity", server.id()),
            None,
        )
        .await,
    )
    .await;
    let records = hidden["data"].as_array().expect("an array");
    let events: Vec<&str> = records
        .iter()
        .map(|record| record["event"].as_str().expect("event"))
        .collect();
    assert!(events.contains(&"server:power.start"));
    assert!(events.contains(&"server:file.write"));
    assert!(events.contains(&"server:rename"));
    let admin_record = records
        .iter()
        .find(|record| record["event"] == "server:power.start")
        .expect("the administrator action stays visible");
    assert!(admin_record["ip"].is_null());
    let member_record = records
        .iter()
        .find(|record| record["event"] == "server:file.write")
        .expect("the subuser action stays visible");
    assert_eq!(member_record["ip"], "10.0.0.1");
    fixture
        .harness
        .state
        .activity_hide_admin
        .store(false, std::sync::atomic::Ordering::Relaxed);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the scenario covers node registration, credential refusals, and batch ingestion"
)]
async fn daemon_ingestion_requires_the_node_credential() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let node = Node::new(
        fixture.node,
        "activity-node".to_owned(),
        "10.0.0.5".to_owned(),
        7171,
        "rack-a".to_owned(),
        NodeStatus::Offline,
    )
    .expect("a valid node");
    fixture
        .harness
        .nodes
        .create(&node)
        .await
        .expect("stores the node");
    let credential = fixture
        .harness
        .state
        .nodes
        .rotate_credential(node.id())
        .await
        .expect("issues a credential")
        .token;
    let foreign = Node::new(
        NodeId::new(),
        "foreign-node".to_owned(),
        "10.0.0.6".to_owned(),
        7171,
        "rack-b".to_owned(),
        NodeStatus::Offline,
    )
    .expect("a valid node");
    fixture
        .harness
        .nodes
        .create(&foreign)
        .await
        .expect("stores the foreign node");
    let foreign_credential = fixture
        .harness
        .state
        .nodes
        .rotate_credential(foreign.id())
        .await
        .expect("issues a foreign credential")
        .token;
    let own = server(fixture.owner_id, fixture.node, "owned-srv");
    let foreign_server = server(fixture.owner_id, NodeId::new(), "foreign-srv");
    for server in [&own, &foreign_server] {
        fixture
            .harness
            .state
            .servers
            .servers()
            .create(server)
            .await
            .expect("creates the server");
    }
    let batch = serde_json::json!({
        "events": [
            { "event": "server:file.write", "server": own.id().to_string(), "timestamp": "2026-12-01T00:00:00Z" },
            { "event": "server:file.write", "server": foreign_server.id().to_string() },
            { "event": "node:heartbeat", "server": own.id().to_string() },
            { "event": "server:file.read", "server": own.id().to_string(), "timestamp": "garbage" }
        ]
    });

    let admin_session = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/nodes/{}/activity", fixture.node),
        Some(batch.clone()),
    )
    .await;
    assert_eq!(admin_session.status(), StatusCode::FORBIDDEN);
    let foreign_credential = post_node_activity(
        &fixture.harness,
        &app,
        fixture.node,
        Some(&format!("Bearer {}.{foreign_credential}", foreign.id())),
        batch.clone(),
    )
    .await;
    assert_eq!(foreign_credential.status(), StatusCode::FORBIDDEN);
    let wrong_credential = post_node_activity(
        &fixture.harness,
        &app,
        fixture.node,
        Some("Bearer leafnode_wrong"),
        batch.clone(),
    )
    .await;
    assert_eq!(wrong_credential.status(), StatusCode::FORBIDDEN);

    let response = post_node_activity(
        &fixture.harness,
        &app,
        fixture.node,
        Some(&format!("Bearer {}.{credential}", node.id())),
        batch,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json(response).await["stored"], 2);

    let page = domain_audit::AuditRepository::query_activity(
        fixture.harness.audit.repository.as_ref(),
        &domain_audit::ActivityQuery::default(),
        &domain_audit::ActivityScope::Global,
    )
    .await
    .expect("lists");
    let records: Vec<_> = page
        .entries()
        .iter()
        .filter(|record| record.event().as_str().starts_with("server:file"))
        .cloned()
        .collect();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].properties()["reported_timestamp"], "garbage");
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the webhook scenario covers catalogs, validation, delivery, replication, and deletion"
)]
async fn webhooks_validate_create_test_and_keep_history_after_delete() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let types = call(&app, "GET", &fixture.admin, "/api/v1/webhooks/types", None).await;
    assert_eq!(types.status(), StatusCode::OK);
    assert!(
        json(types).await["data"]
            .as_array()
            .expect("array")
            .iter()
            .any(|kind| kind["name"] == "generic")
    );

    let events = call(
        &app,
        "GET",
        &fixture.admin,
        "/api/v1/webhooks/events?scope=server&per_page=100",
        None,
    )
    .await;
    assert_eq!(events.status(), StatusCode::OK);
    assert!(
        json(events).await["data"]
            .as_array()
            .expect("array")
            .iter()
            .any(|event| event["name"] == "server:power.start")
    );

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/webhooks",
        Some(serde_json::json!({
            "name": "hook",
            "endpoint": "https://example.com/hook?token=secret",
            "events": ["system.activity_logged"],
            "secret": "s3cret",
            "scope": "global"
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let webhook = json(created).await;
    let id = webhook["id"].as_str().expect("id").to_owned();
    assert_eq!(webhook["type"], "generic");

    for invalid in [
        serde_json::json!({"name":"bad","endpoint":"https://example.com","events":[],"secret":"s","scope":"global"}),
        serde_json::json!({"name":"bad","endpoint":"https://example.com","events":["system.activity_logged"],"secret":"s","scope":"global","headers":{"X-Bad":"a\nb"}}),
        serde_json::json!({"name":"bad","endpoint":"https://example.com","events":["system.activity_logged"],"secret":"s","scope":"server"}),
        serde_json::json!({"name":"bad","endpoint":"https://example.com","events":["nope"],"secret":"s","scope":"global"}),
    ] {
        let response = call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/webhooks",
            Some(invalid),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    let tested = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/webhooks/{id}/test"),
        None,
    )
    .await;
    assert_eq!(tested.status(), StatusCode::ACCEPTED);
    let queued = json(tested).await;
    assert_eq!(queued["endpoint_host"], "example.com");
    assert_eq!(queued["error"], "queued");
    fixture
        .harness
        .webhook_dispatcher
        .wait_for_attempts(1)
        .await;
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            let response = call(
                &app,
                "GET",
                &fixture.admin,
                &format!("/api/v1/webhooks/{id}/deliveries"),
                None,
            )
            .await;
            let deliveries = json(response).await;
            if !deliveries["data"].as_array().expect("array").is_empty() {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the queued test delivery is recorded");

    let replicated = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/webhooks/{id}/replicate"),
        None,
    )
    .await;
    assert_eq!(replicated.status(), StatusCode::CREATED);
    let copy = json(replicated).await;
    assert_eq!(copy["endpoint"], "https://example.com/hook?token=secret");

    let deleted = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/webhooks/{id}"),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);

    let listed = call(&app, "GET", &fixture.admin, "/api/v1/webhooks", None).await;
    assert_eq!(
        json(listed).await["data"].as_array().expect("array").len(),
        1
    );
    let all = call(
        &app,
        "GET",
        &fixture.admin,
        "/api/v1/webhooks?include_deleted=true",
        None,
    )
    .await;
    assert_eq!(json(all).await["data"].as_array().expect("array").len(), 2);

    let deliveries = call(
        &app,
        "GET",
        &fixture.admin,
        &format!("/api/v1/webhooks/{id}/deliveries"),
        None,
    )
    .await;
    assert_eq!(deliveries.status(), StatusCode::OK);
    assert_ne!(
        json(deliveries).await["data"]
            .as_array()
            .expect("array")
            .len(),
        0
    );

    let restored = call(
        &app,
        "POST",
        &fixture.admin,
        &format!("/api/v1/webhooks/{id}/restore"),
        None,
    )
    .await;
    assert_eq!(restored.status(), StatusCode::OK);
    assert_eq!(json(restored).await["deleted"], false);
}

#[tokio::test]
async fn extension_webhook_type_is_listed_and_selectable() {
    let fixture = fixture().await;
    fixture
        .harness
        .state
        .extensions
        .register(
            "audit",
            domain_extensions::ResolvedExtensionPoints {
                webhook_types: vec![domain_extensions::WebhookTypeDefinition {
                    name: "slack".into(),
                    payload_template: Some(r#"{"text":"{{event}}"}"#.into()),
                    max_retries: 1,
                }],
                ..domain_extensions::ResolvedExtensionPoints::default()
            },
        )
        .expect("extension points register");
    let app = app(&fixture.harness);

    let types = call(&app, "GET", &fixture.admin, "/api/v1/webhooks/types", None).await;
    assert_eq!(types.status(), StatusCode::OK);
    assert!(
        json(types).await["data"]
            .as_array()
            .expect("array")
            .iter()
            .any(|kind| kind["name"] == "slack")
    );

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/webhooks",
        Some(serde_json::json!({
            "name": "slack hook",
            "endpoint": "https://hooks.example.test/slack",
            "events": ["system.activity_logged"],
            "secret": "s3cret",
            "scope": "global",
            "type": "slack"
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    assert_eq!(json(created).await["type"], "slack");
}

#[tokio::test]
async fn panel_activity_dispatches_matching_webhooks() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let server = server(fixture.owner_id, fixture.node, "dispatch-srv");
    fixture
        .harness
        .state
        .servers
        .servers()
        .create(&server)
        .await
        .expect("creates the server");
    let server_hook = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/webhooks",
        Some(serde_json::json!({
            "name": "power hook",
            "endpoint": "https://power.example.test/hook",
            "events": ["server:power.start"],
            "secret": "s3cret",
            "scope": "server",
            "server_id": server.id().to_string()
        })),
    )
    .await;
    assert_eq!(server_hook.status(), StatusCode::CREATED);
    let global_hook = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/webhooks",
        Some(serde_json::json!({
            "name": "activity hook",
            "endpoint": "https://activity.example.test/hook",
            "events": ["system.activity_logged"],
            "secret": "s3cret",
            "scope": "global"
        })),
    )
    .await;
    assert_eq!(global_hook.status(), StatusCode::CREATED);

    fixture
        .harness
        .state
        .audit
        .record_activity(
            &domain_audit::ActivityDraft::new(
                domain_audit::AuditEvent::ServerPowerStart,
                Some(domain_audit::Actor::user(
                    fixture.owner_id,
                    fixture.owner_id.to_string(),
                    None,
                    domain_audit::AuthMethod::Session,
                )),
                fixture.harness.state.clock.now(),
            )
            .with_server(server.id())
            .with_subject(domain_audit::AuditSubject::server(server.id(), None)),
        )
        .await
        .expect("records activity");

    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            let endpoints = fixture.harness.webhook_dispatcher.endpoints();
            let has_power = endpoints
                .iter()
                .any(|endpoint| endpoint == "https://power.example.test/hook");
            let has_activity = endpoints
                .iter()
                .any(|endpoint| endpoint == "https://activity.example.test/hook");
            if has_power && has_activity {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("both matching hooks are attempted");
    let endpoints = fixture.harness.webhook_dispatcher.endpoints();
    assert_eq!(
        endpoints
            .iter()
            .filter(|endpoint| endpoint.as_str() == "https://power.example.test/hook")
            .count(),
        1
    );
}

#[tokio::test]
async fn updating_a_webhook_audits_changed_fields_and_redacts_secrets() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/webhooks",
        Some(serde_json::json!({
            "name": "hook",
            "endpoint": "https://example.com/old",
            "events": ["system.activity_logged"],
            "secret": "old-secret",
            "scope": "global"
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let id = json(created).await["id"].as_str().expect("id").to_owned();

    for _ in 0..2 {
        let updated = call(
            &app,
            "PATCH",
            &fixture.admin,
            &format!("/api/v1/webhooks/{id}"),
            Some(serde_json::json!({
                "name": "renamed",
                "endpoint": "https://example.com/new",
                "events": ["system.activity_logged"],
                "secret": "new-secret",
                "scope": "global"
            })),
        )
        .await;
        assert_eq!(updated.status(), StatusCode::OK);
    }

    let page = domain_audit::AuditRepository::query(
        fixture.harness.audit.repository.as_ref(),
        &domain_audit::AuditQuery {
            event: Some(domain_audit::AuditEvent::AdminWebhookUpdated),
            ..domain_audit::AuditQuery::default()
        },
        &domain_audit::AuditScope::Global {
            allowed_nodes: None,
        },
    )
    .await
    .expect("audit lists");
    assert_eq!(page.entries().len(), 1);
    let record = &page.entries()[0];
    let changes = record.changes();
    let find = |field: &str| {
        changes
            .iter()
            .find(|change| change.field() == field)
            .expect("change")
    };
    assert_eq!(find("name").previous(), Some(&serde_json::json!("hook")));
    assert_eq!(find("name").current(), Some(&serde_json::json!("renamed")));
    assert!(find("secret").is_redacted());
    assert!(find("endpoint").is_redacted());
    assert!(!record.properties().to_string().contains("new-secret"));
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the scenario covers alerts, webhooks, and activity feeds"
)]
async fn collections_page_filter_and_sort_with_meta() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    for (kind, severity, at) in [
        (
            AlertKind::NodeOffline,
            AlertSeverity::Warning,
            "2026-12-15T10:00:00Z",
        ),
        (
            AlertKind::CpuUsage,
            AlertSeverity::Critical,
            "2026-12-15T11:00:00Z",
        ),
    ] {
        fixture
            .harness
            .state
            .operations
            .raise_alert(Alert::raise(
                AlertId::new(),
                kind,
                severity,
                Some(fixture.node),
                None,
                "alert".to_owned(),
                at.parse().expect("a timestamp"),
            ))
            .await
            .expect("stored");
    }
    let filtered = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/alerts?severity=critical&per_page=1&sort=raised_at&direction=desc",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(filtered["data"].as_array().expect("a page").len(), 1);
    assert_eq!(filtered["data"][0]["severity"], "critical");
    assert_eq!(filtered["meta"]["page"], 1);
    assert_eq!(filtered["meta"]["per_page"], 1);
    assert_eq!(filtered["meta"]["total"], 1);

    let second_page = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/alerts?per_page=1&page=2&sort=raised_at&direction=desc",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(second_page["data"].as_array().expect("a page").len(), 1);
    assert_eq!(second_page["data"][0]["severity"], "warning");
    assert_eq!(second_page["meta"]["total"], 2);

    for name in ["alpha", "beta"] {
        let created = call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/webhooks",
            Some(serde_json::json!({
                "name": name,
                "endpoint": "https://example.com/hook",
                "events": ["system.activity_logged"],
                "secret": "s3cret",
                "scope": "global"
            })),
        )
        .await;
        assert_eq!(created.status(), StatusCode::CREATED);
    }
    let webhooks = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/webhooks?name=alpha&per_page=1&sort=name&direction=desc",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(webhooks["data"].as_array().expect("a page").len(), 1);
    assert_eq!(webhooks["data"][0]["name"], "alpha");
    assert_eq!(webhooks["meta"]["total"], 1);

    let server = server(fixture.owner_id, fixture.node, "paged-activity");
    fixture
        .harness
        .state
        .servers
        .servers()
        .create(&server)
        .await
        .expect("creates the server");
    for event in [
        domain_audit::AuditEvent::ServerRename,
        domain_audit::AuditEvent::ServerPowerStart,
    ] {
        fixture
            .harness
            .state
            .audit
            .record_activity(
                &domain_audit::ActivityDraft::new(
                    event,
                    Some(domain_audit::Actor::user(
                        fixture.owner_id,
                        fixture.owner_id.to_string(),
                        None,
                        domain_audit::AuthMethod::Session,
                    )),
                    fixture.harness.state.clock.now(),
                )
                .with_server(server.id())
                .with_subject(domain_audit::AuditSubject::server(server.id(), None)),
            )
            .await
            .expect("records activity");
    }
    let feed = json(
        call(
            &app,
            "GET",
            &fixture.owner,
            &format!(
                "/api/v1/servers/{}/activity?event=server:rename&per_page=1&sort=event&direction=desc",
                server.id()
            ),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(feed["data"].as_array().expect("a page").len(), 1);
    assert_eq!(feed["data"][0]["event"], "server:rename");
    assert_eq!(feed["meta"]["total"], 1);
}
