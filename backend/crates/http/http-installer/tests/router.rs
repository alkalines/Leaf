//! Router tests for the first-run installer: availability, steps, validation,
//! completion, failure recovery, and egg selection.

use std::sync::Arc;

use app_installer::{InstallerPorts, InstallerService};
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_installer::{
    CacheConfig, CatalogCategory, CatalogEgg, EnvironmentConfig, QueueConfig, Requirement,
    SessionConfig,
};
use http_core::testing::Harness;
use leaf_kernel::id::NodeId;
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_installer::router())
        .layer(axum::middleware::from_fn_with_state(
            harness.state.clone(),
            http_core::maintenance_guard,
        ))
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
    let body = axum::body::to_bytes(response.into_body(), 256 * 1024)
        .await
        .expect("a readable body");

    serde_json::from_slice(&body).expect("a json document")
}

async fn get(app: &Router, path: &str) -> Response {
    send(
        app,
        Request::builder()
            .uri(path)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await
}

async fn post(app: &Router, path: &str, body: serde_json::Value) -> Response {
    send(
        app,
        Request::builder()
            .method("POST")
            .uri(path)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .expect("a valid request"),
    )
    .await
}

fn passing_requirements() -> Vec<Requirement> {
    vec![
        Requirement::passed("data_directory", "Data directory is writable"),
        Requirement::passed(
            "application_key",
            "Application encryption key is configured",
        ),
    ]
}

fn catalog() -> Vec<CatalogCategory> {
    vec![
        CatalogCategory {
            name: "Minecraft".to_owned(),
            eggs: vec![CatalogEgg {
                id: "vanilla".to_owned(),
                name: "Vanilla".to_owned(),
                description: "Official Minecraft server".to_owned(),
            }],
        },
        CatalogCategory {
            name: "Source".to_owned(),
            eggs: vec![CatalogEgg {
                id: "tf2".to_owned(),
                name: "Team Fortress 2".to_owned(),
                description: "Valve's team shooter".to_owned(),
            }],
        },
    ]
}

fn environment() -> serde_json::Value {
    serde_json::json!({
        "panel_name": "Leaf Panel",
        "panel_url": "https://panel.example.com",
        "environment": "production",
        "debug": false,
        "timezone": "UTC",
        "language": "en-US"
    })
}

fn database() -> serde_json::Value {
    serde_json::json!({
        "host": "db.example.com",
        "port": 5432,
        "database": "leaf",
        "username": "leaf",
        "password": "secret"
    })
}

fn complete_body(eggs: &[&str]) -> serde_json::Value {
    serde_json::json!({
        "environment": environment(),
        "database": database(),
        "eggs": eggs,
        "cache": { "driver": "database" },
        "queue": { "driver": "database" },
        "session": { "driver": "database", "lifetime_minutes": 120 },
        "admin": {
            "email": "admin@example.com",
            "username": "admin",
            "password": "pw",
            "display_name": "Root Admin"
        }
    })
}

fn ready_harness() -> (Harness, Router) {
    let harness = Harness::new(NodeId::new());
    harness.installer_requirements.set(passing_requirements());
    harness.installer_eggs.set_catalog(catalog());
    let app = app(&harness);

    (harness, app)
}

async fn login(app: &Router, identifier: &str, password: &str) -> Response {
    post(
        app,
        "/api/v1/sessions",
        serde_json::json!({ "identifier": identifier, "password": password }),
    )
    .await
}

#[tokio::test]
async fn a_fresh_install_offers_the_requirements_step() {
    let (_, app) = ready_harness();

    let response = get(&app, "/api/v1/installer").await;

    assert_eq!(response.status(), StatusCode::OK);
    let status = json(response).await;
    assert_eq!(status["steps"][0]["id"], "requirements");
    assert_eq!(status["steps"][1]["id"], "environment");
    assert_eq!(status["requirements"]["passed"], true);
    assert_eq!(status["languages"], serde_json::json!(["en-US", "pt-BR"]));
}

#[tokio::test]
async fn a_missing_requirement_is_listed_and_blocks_advancing() {
    let (harness, app) = ready_harness();
    harness.installer_requirements.set(vec![
        Requirement::passed("data_directory", "Data directory is writable"),
        Requirement::failed(
            "application_key",
            "Application encryption key is configured",
            "the application encryption key is empty",
        ),
    ]);

    let refused = post(
        &app,
        "/api/v1/installer/steps/requirements",
        serde_json::json!({}),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let problem = json(refused).await;
    let message = problem["errors"]["requirements"][0]
        .as_str()
        .expect("the missing requirement is named");
    assert!(message.contains("application_key"), "{message}");

    let response = get(&app, "/api/v1/installer/requirements").await;
    assert_eq!(response.status(), StatusCode::OK);
    let report = json(response).await;
    assert_eq!(report["passed"], false);
    assert_eq!(report["missing"], serde_json::json!(["application_key"]));
    assert_eq!(
        report["requirements"][1]["detail"],
        "the application encryption key is empty"
    );
}

#[tokio::test]
async fn the_database_step_accepts_reachable_credentials_and_refuses_a_failed_connection() {
    let (harness, app) = ready_harness();

    let accepted = post(&app, "/api/v1/installer/steps/database", database()).await;
    assert_eq!(accepted.status(), StatusCode::OK);
    assert_eq!(json(accepted).await["next"], "content");

    harness
        .installer_database
        .fail_validate("connection refused");
    let refused = post(&app, "/api/v1/installer/steps/database", database()).await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let problem = json(refused).await;
    assert!(
        problem["detail"]
            .as_str()
            .expect("a detail")
            .contains("connection refused"),
        "{problem}"
    );
}

#[tokio::test]
async fn the_egg_catalog_is_grouped_by_category_and_unknown_eggs_are_refused() {
    let (_, app) = ready_harness();

    let response = get(&app, "/api/v1/installer/eggs").await;
    assert_eq!(response.status(), StatusCode::OK);
    let catalog = json(response).await;
    assert_eq!(catalog["categories"][0]["name"], "Minecraft");
    assert_eq!(catalog["categories"][0]["eggs"][0]["id"], "vanilla");
    assert_eq!(catalog["categories"][1]["name"], "Source");

    let accepted = post(
        &app,
        "/api/v1/installer/steps/content",
        serde_json::json!({ "eggs": ["vanilla"] }),
    )
    .await;
    assert_eq!(accepted.status(), StatusCode::OK);
    assert_eq!(json(accepted).await["next"], "cache");

    let refused = post(
        &app,
        "/api/v1/installer/steps/content",
        serde_json::json!({ "eggs": ["unknown"] }),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn each_remaining_step_validates_and_advances_in_order() {
    let (_, app) = ready_harness();

    let environment = post(&app, "/api/v1/installer/steps/environment", environment()).await;
    assert_eq!(environment.status(), StatusCode::OK);
    assert_eq!(json(environment).await["next"], "database");

    let cache = post(
        &app,
        "/api/v1/installer/steps/cache",
        serde_json::json!({ "driver": "redis", "host": "cache.internal" }),
    )
    .await;
    assert_eq!(cache.status(), StatusCode::OK);
    assert_eq!(json(cache).await["next"], "queue");

    let queue = post(
        &app,
        "/api/v1/installer/steps/queue",
        serde_json::json!({ "driver": "database" }),
    )
    .await;
    assert_eq!(queue.status(), StatusCode::OK);
    assert_eq!(json(queue).await["next"], "session");

    let session = post(
        &app,
        "/api/v1/installer/steps/session",
        serde_json::json!({ "driver": "database", "lifetime_minutes": 120 }),
    )
    .await;
    assert_eq!(session.status(), StatusCode::OK);
    assert_eq!(json(session).await["next"], "admin");

    let invalid = post(
        &app,
        "/api/v1/installer/steps/environment",
        serde_json::json!({
            "panel_name": "Leaf",
            "panel_url": "not a url",
            "environment": "production",
            "timezone": "UTC"
        }),
    )
    .await;
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn completion_installs_the_panel_and_the_first_admin_can_log_in() {
    let (harness, app) = ready_harness();

    let response = post(
        &app,
        "/api/v1/installer/complete",
        complete_body(&["vanilla"]),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let outcome = json(response).await;
    assert_eq!(outcome["installed"], true);
    assert_eq!(outcome["eggs"], serde_json::json!(["vanilla"]));

    let admin_id: leaf_kernel::id::UserId = outcome["admin_user_id"]
        .as_str()
        .expect("an admin id")
        .parse()
        .expect("a user id");
    assert!(
        harness
            .state
            .access
            .is_root_admin(admin_id)
            .await
            .expect("reads roles")
    );
    assert!(harness.installer_marker.is_installed_now());
    assert_eq!(harness.installer_database.migrated(), 1);
    assert_eq!(harness.installer_eggs.installed(), ["vanilla"]);
    let document = harness
        .installer_environment
        .document()
        .expect("the environment configuration was written");
    assert_eq!(document.panel_name, "Leaf Panel");
    assert_eq!(
        document.database_url,
        "postgres://leaf:secret@db.example.com:5432/leaf"
    );

    let login_response = login(&app, "admin@example.com", "pw").await;
    assert_eq!(login_response.status(), StatusCode::OK);
}

#[tokio::test]
async fn the_chosen_language_is_written_to_the_environment_document() {
    let (harness, app) = ready_harness();
    let mut body = complete_body(&[]);
    body["environment"]["language"] = serde_json::json!("pt-BR");

    let response = post(&app, "/api/v1/installer/complete", body).await;
    assert_eq!(response.status(), StatusCode::OK);
    let document = harness
        .installer_environment
        .document()
        .expect("the environment configuration was written");
    assert_eq!(document.language, "pt-BR");
    assert!(document.to_dotenv().contains("APP_LANGUAGE=pt-BR\n"));
}

#[tokio::test]
async fn an_environment_without_a_language_defaults_to_the_built_in_default() {
    let (_, app) = ready_harness();

    let response = post(
        &app,
        "/api/v1/installer/steps/environment",
        serde_json::json!({
            "panel_name": "Leaf",
            "panel_url": "https://panel.example.com",
            "environment": "production",
            "timezone": "UTC"
        }),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn the_installer_is_gone_once_the_panel_is_installed() {
    let (_, app) = ready_harness();
    let completed = post(&app, "/api/v1/installer/complete", complete_body(&[])).await;
    assert_eq!(completed.status(), StatusCode::OK);

    for path in [
        "/api/v1/installer",
        "/api/v1/installer/requirements",
        "/api/v1/installer/eggs",
    ] {
        let response = get(&app, path).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
    }
    let reinstall = post(&app, "/api/v1/installer/complete", complete_body(&[])).await;
    assert_eq!(reinstall.status(), StatusCode::NOT_FOUND);
    let step = post(&app, "/api/v1/installer/steps/database", database()).await;
    assert_eq!(step.status(), StatusCode::NOT_FOUND);

    let login_response = login(&app, "admin@example.com", "pw").await;
    assert_eq!(login_response.status(), StatusCode::OK);
}

#[tokio::test]
async fn the_installer_is_unavailable_in_demo_mode() {
    let mut harness = Harness::new(NodeId::new());
    let demo = InstallerService::new(
        InstallerPorts {
            marker: harness.installer_marker.clone(),
            requirements: harness.installer_requirements.clone(),
            database: harness.installer_database.clone(),
            environment: harness.installer_environment.clone(),
            eggs: harness.installer_eggs.clone(),
            auth: harness.state.auth.clone(),
            access: harness.state.access.clone(),
        },
        true,
    );
    harness.state.installer = Arc::new(demo);
    let app = app(&harness);

    let status = get(&app, "/api/v1/installer").await;
    assert_eq!(status.status(), StatusCode::NOT_FOUND);
    let complete = post(&app, "/api/v1/installer/complete", complete_body(&[])).await;
    assert_eq!(complete.status(), StatusCode::NOT_FOUND);
    assert!(!harness.installer_marker.is_installed_now());
}

#[tokio::test]
async fn a_failed_migration_leaves_the_panel_uninstalled_and_retryable() {
    let (harness, app) = ready_harness();
    harness.installer_database.fail_migrate("migrations failed");

    let failed = post(
        &app,
        "/api/v1/installer/complete",
        complete_body(&["vanilla"]),
    )
    .await;
    assert_eq!(failed.status(), StatusCode::SERVICE_UNAVAILABLE);
    let problem = json(failed).await;
    assert!(
        problem["detail"]
            .as_str()
            .expect("a detail")
            .contains("migrations failed"),
        "{problem}"
    );
    assert!(!harness.installer_marker.is_installed_now());
    assert_eq!(
        harness
            .state
            .access
            .root_admin_count()
            .await
            .expect("counts root admins"),
        0
    );
    assert_eq!(harness.installer_eggs.installed(), Vec::<String>::new());

    let still_available = get(&app, "/api/v1/installer").await;
    assert_eq!(still_available.status(), StatusCode::OK);

    harness.installer_database.clear_failures();
    let retried = post(
        &app,
        "/api/v1/installer/complete",
        complete_body(&["vanilla"]),
    )
    .await;
    assert_eq!(retried.status(), StatusCode::OK);
    assert!(harness.installer_marker.is_installed_now());
    assert_eq!(harness.installer_eggs.installed(), ["vanilla"]);
    let login_response = login(&app, "admin@example.com", "pw").await;
    assert_eq!(login_response.status(), StatusCode::OK);
}

#[tokio::test]
async fn each_configured_step_rejects_an_invalid_configuration() {
    let (harness, _) = ready_harness();

    let invalid_environment: EnvironmentConfig = serde_json::from_value(serde_json::json!({
        "panel_name": "Leaf",
        "panel_url": "not a url",
        "environment": "production",
        "debug": false,
        "timezone": "UTC",
        "language": "en-US"
    }))
    .expect("deserializes");
    let error = harness
        .state
        .installer
        .validate_environment(&invalid_environment)
        .await
        .expect_err("an invalid environment is rejected");
    assert!(matches!(
        error,
        leaf_kernel::error::DomainError::Validation { .. }
    ));

    let invalid_cache: CacheConfig =
        serde_json::from_value(serde_json::json!({ "driver": "redis" })).expect("deserializes");
    let error = harness
        .state
        .installer
        .validate_cache(&invalid_cache)
        .await
        .expect_err("a redis cache without a host is rejected");
    assert!(matches!(
        error,
        leaf_kernel::error::DomainError::Validation { .. }
    ));

    let invalid_queue: QueueConfig =
        serde_json::from_value(serde_json::json!({ "driver": "redis" })).expect("deserializes");
    let error = harness
        .state
        .installer
        .validate_queue(&invalid_queue)
        .await
        .expect_err("a redis queue without a host is rejected");
    assert!(matches!(
        error,
        leaf_kernel::error::DomainError::Validation { .. }
    ));

    let invalid_session: SessionConfig = serde_json::from_value(serde_json::json!({
        "driver": "database",
        "lifetime_minutes": 0
    }))
    .expect("deserializes");
    let error = harness
        .state
        .installer
        .validate_session(&invalid_session)
        .await
        .expect_err("a zero session lifetime is rejected");
    assert!(matches!(
        error,
        leaf_kernel::error::DomainError::Validation { .. }
    ));
}
