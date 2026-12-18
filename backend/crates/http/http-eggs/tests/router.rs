//! Router tests for eggs: admin CRUD, deletion guards, inheritance, and
//! variable validation with reserved names.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_access::Permission;
use http_core::testing::Harness;
use leaf_kernel::id::{EggId, UserId};
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_eggs::router())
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

struct Fixture {
    harness: Harness,
    admin: String,
    owner: String,
    owner_id: UserId,
}

async fn fixture() -> Fixture {
    let harness = Harness::new(leaf_kernel::id::NodeId::new());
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
        owner: login(&app, "owner@example.com", "pw").await,
        owner_id: owner.id(),
        harness,
    }
}

fn egg_body(name: &str, identifier: &str) -> serde_json::Value {
    serde_json::json!({
        "name": name,
        "identifier": identifier,
        "author": "support",
        "description": "A game server template",
        "icon": "https://example.com/icon.png",
        "docker_images": ["ghcr.io/example/java:21"],
        "startup_commands": ["java -jar server.jar"]
    })
}

#[tokio::test]
async fn eggs_are_admin_crud_with_every_definition_field() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/eggs",
        Some(serde_json::json!({
            "name": "Vanilla Minecraft",
            "identifier": "vanilla-minecraft",
            "author": "support",
            "description": "Vanilla server",
            "icon": "https://example.com/icon.png",
            "docker_images": ["ghcr.io/example/java:21"],
            "startup_commands": ["java -jar server.jar"],
            "install_script": {
                "container": "ghcr.io/example/installer:alpine",
                "entrypoint": "ash",
                "privileged": true,
                "script": "echo install"
            },
            "config_files": [{
                "path": "server.properties",
                "parser": "properties",
                "find": { "server-port": "{{SERVER_PORT}}" }
            }],
            "startup_detection": { "done": ["Done ("], "strip_ansi": true },
            "stop_command": "stop",
            "log_configuration": { "location": "logs/latest.log", "directory": "logs" },
            "features": ["java_version"],
            "file_denylist": ["server.jar"],
            "force_outgoing_ip": true,
            "update_url": "https://example.com/update",
            "tags": ["minecraft"]
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let egg = json(created).await;
    assert_eq!(egg["name"], "Vanilla Minecraft");
    assert_eq!(egg["identifier"], "vanilla-minecraft");
    assert_eq!(egg["icon"], "https://example.com/icon.png");
    assert_eq!(egg["docker_images"][0], "ghcr.io/example/java:21");
    assert_eq!(egg["startup_commands"][0], "java -jar server.jar");
    assert_eq!(egg["install_script"]["privileged"], true);
    assert_eq!(egg["config_files"][0]["path"], "server.properties");
    assert_eq!(egg["startup_detection"]["strip_ansi"], true);
    assert_eq!(egg["stop_command"], "stop");
    assert_eq!(egg["log_configuration"]["location"], "logs/latest.log");
    assert_eq!(egg["features"][0], "java_version");
    assert_eq!(egg["file_denylist"][0], "server.jar");
    assert_eq!(egg["force_outgoing_ip"], true);
    assert_eq!(egg["update_url"], "https://example.com/update");
    assert_eq!(egg["tags"][0], "minecraft");
    let id = egg["id"].as_str().expect("an id");

    let listed = json(call(&app, "GET", &fixture.admin, "/api/v1/eggs", None).await).await;
    assert_eq!(listed["data"].as_array().expect("a page").len(), 1);

    let fetched = call(
        &app,
        "GET",
        &fixture.admin,
        &format!("/api/v1/eggs/{id}"),
        None,
    )
    .await;
    assert_eq!(fetched.status(), StatusCode::OK);
    assert_eq!(json(fetched).await["name"], "Vanilla Minecraft");

    let updated = call(
        &app,
        "PATCH",
        &fixture.admin,
        &format!("/api/v1/eggs/{id}"),
        Some(serde_json::json!({
            "name": "Renamed",
            "stop_command": "^SIGTERM"
        })),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);
    let updated = json(updated).await;
    assert_eq!(updated["name"], "Renamed");
    assert_eq!(updated["stop_command"], "^SIGTERM");

    let deleted = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/eggs/{id}"),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);

    let missing = call(
        &app,
        "GET",
        &fixture.admin,
        &format!("/api/v1/eggs/{id}"),
        None,
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn an_egg_without_images_is_rejected() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let response = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/eggs",
        Some(serde_json::json!({
            "name": "Empty",
            "docker_images": [],
            "startup_commands": ["run"]
        })),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn deleting_an_egg_used_by_servers_or_with_children_is_refused() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let used = json(
        call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/eggs",
            Some(egg_body("Used", "used")),
        )
        .await,
    )
    .await;
    let used_id: EggId = used["id"].as_str().expect("an id").parse().expect("uuid");
    fixture.harness.egg_usage.set_servers(used_id, 1);
    let refused = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/eggs/{used_id}"),
        None,
    )
    .await;
    assert_eq!(refused.status(), StatusCode::CONFLICT);
    fixture.harness.egg_usage.set_servers(used_id, 0);

    let parent = json(
        call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/eggs",
            Some(egg_body("Parent", "parent")),
        )
        .await,
    )
    .await;
    let parent_id = parent["id"].as_str().expect("an id");
    let mut child = egg_body("Child", "child");
    child["parent_id"] = serde_json::Value::String(parent_id.to_owned());
    let child = json(call(&app, "POST", &fixture.admin, "/api/v1/eggs", Some(child)).await).await;
    let child_id = child["id"].as_str().expect("an id");

    let refused = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/eggs/{parent_id}"),
        None,
    )
    .await;
    assert_eq!(refused.status(), StatusCode::CONFLICT);

    let deleted = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/eggs/{child_id}"),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    let deleted = call(
        &app,
        "DELETE",
        &fixture.admin,
        &format!("/api/v1/eggs/{parent_id}"),
        None,
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn a_child_egg_reports_its_parents_configuration() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let mut parent = egg_body("Parent", "parent");
    parent["install_script"] = serde_json::json!({
        "container": "ghcr.io/example/installer:alpine",
        "entrypoint": "ash",
        "privileged": true,
        "script": "echo install"
    });
    parent["config_files"] = serde_json::json!([{
        "path": "server.properties",
        "parser": "properties",
        "find": { "server-port": "{{SERVER_PORT}}" }
    }]);
    parent["startup_detection"] = serde_json::json!({ "done": "Done (", "strip_ansi": true });
    parent["stop_command"] = serde_json::json!("stop");
    parent["log_configuration"] = serde_json::json!({
        "location": "logs/latest.log",
        "directory": "logs"
    });
    let parent = json(call(&app, "POST", &fixture.admin, "/api/v1/eggs", Some(parent)).await).await;
    let parent_id = parent["id"].as_str().expect("an id");

    let mut child = egg_body("Child", "child");
    child["parent_id"] = serde_json::Value::String(parent_id.to_owned());
    let child = json(call(&app, "POST", &fixture.admin, "/api/v1/eggs", Some(child)).await).await;
    let child_id = child["id"].as_str().expect("an id");

    let effective = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            &format!("/api/v1/eggs/{child_id}"),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(effective["stop_command"], "stop");
    assert_eq!(effective["install_script"]["privileged"], true);
    assert_eq!(effective["config_files"][0]["path"], "server.properties");
    assert_eq!(effective["startup_detection"]["done"][0], "Done (");
    assert_eq!(effective["log_configuration"]["directory"], "logs");
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one router scenario covers reserved-name rejection and variable CRUD"
)]
async fn variables_validate_reserved_names_and_support_crud() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let egg = json(
        call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/eggs",
            Some(egg_body("Vanilla", "vanilla")),
        )
        .await,
    )
    .await;
    let egg_id = egg["id"].as_str().expect("an id");
    let variables_path = format!("/api/v1/eggs/{egg_id}/variables");

    let reserved = call(
        &app,
        "POST",
        &fixture.admin,
        &variables_path,
        Some(serde_json::json!({
            "name": "Server Port",
            "env_variable": "SERVER_PORT",
            "default_value": "25565",
            "rules": ["required"]
        })),
    )
    .await;
    assert_eq!(reserved.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let lowercase = call(
        &app,
        "POST",
        &fixture.admin,
        &variables_path,
        Some(serde_json::json!({
            "name": "Server Port",
            "env_variable": "server_port"
        })),
    )
    .await;
    assert_eq!(lowercase.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        &variables_path,
        Some(serde_json::json!({
            "name": "Java Version",
            "description": "The Java runtime version",
            "env_variable": "JAVA_VERSION",
            "default_value": "21",
            "rules": ["required", "numeric"],
            "sort_order": 1,
            "user_viewable": true,
            "user_editable": true
        })),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let variable = json(created).await;
    assert_eq!(variable["env_variable"], "JAVA_VERSION");
    assert_eq!(variable["default_value"], "21");
    assert_eq!(variable["required"], true);
    assert_eq!(variable["rules"][1], "numeric");
    assert_eq!(variable["sort_order"], 1);
    let variable_id = variable["id"].as_str().expect("an id");

    let duplicate = call(
        &app,
        "POST",
        &fixture.admin,
        &variables_path,
        Some(serde_json::json!({
            "name": "Again",
            "env_variable": "JAVA_VERSION"
        })),
    )
    .await;
    assert_eq!(duplicate.status(), StatusCode::CONFLICT);

    let listed = json(call(&app, "GET", &fixture.admin, &variables_path, None).await).await;
    assert_eq!(listed.as_array().expect("a list").len(), 1);

    let variable_path = format!("{variables_path}/{variable_id}");
    let fetched = call(&app, "GET", &fixture.admin, &variable_path, None).await;
    assert_eq!(fetched.status(), StatusCode::OK);

    let updated = call(
        &app,
        "PATCH",
        &fixture.admin,
        &variable_path,
        Some(serde_json::json!({
            "default_value": "17",
            "user_editable": false
        })),
    )
    .await;
    assert_eq!(updated.status(), StatusCode::OK);
    let updated = json(updated).await;
    assert_eq!(updated["default_value"], "17");
    assert_eq!(updated["user_editable"], false);

    let reserved_update = call(
        &app,
        "PATCH",
        &fixture.admin,
        &variable_path,
        Some(serde_json::json!({ "env_variable": "SERVER_MEMORY" })),
    )
    .await;
    assert_eq!(reserved_update.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let deleted = call(&app, "DELETE", &fixture.admin, &variable_path, None).await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    let listed = json(call(&app, "GET", &fixture.admin, &variables_path, None).await).await;
    let remaining = listed.as_array().expect("a list");
    assert_eq!(remaining, &Vec::<serde_json::Value>::new());
}

#[tokio::test]
async fn egg_routes_require_egg_permissions() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let refused = call(&app, "GET", &fixture.owner, "/api/v1/eggs", None).await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    let refused = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/eggs",
        Some(egg_body("Mine", "mine")),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    fixture
        .harness
        .grant(fixture.owner_id, Permission::EggList)
        .await;
    let allowed = call(&app, "GET", &fixture.owner, "/api/v1/eggs", None).await;
    assert_eq!(allowed.status(), StatusCode::OK);
    let refused = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/eggs",
        Some(egg_body("Mine", "mine")),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn the_openapi_document_lists_the_egg_routes() {
    let document = http_eggs::document().to_json().expect("serializes");
    let document: serde_json::Value = serde_json::from_str(&document).expect("JSON");
    let paths = document["paths"].as_object().expect("paths");
    assert!(paths.contains_key("/api/v1/eggs"));
    assert!(paths.contains_key("/api/v1/eggs/{id}"));
    assert!(paths.contains_key("/api/v1/eggs/{id}/variables"));
    assert!(paths.contains_key("/api/v1/eggs/{id}/variables/{variable_id}"));
}
