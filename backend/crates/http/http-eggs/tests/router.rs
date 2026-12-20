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

    let listed = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            &format!(
                "{variables_path}?env_variable=JAVA&per_page=1&sort=env_variable&direction=desc"
            ),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(listed["data"].as_array().expect("a list").len(), 1);
    assert_eq!(listed["meta"]["per_page"], 1);
    assert_eq!(listed["meta"]["total"], 1);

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
    let remaining = listed["data"].as_array().expect("a list");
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
    assert!(paths.contains_key("/api/v1/eggs/import"));
    assert!(paths.contains_key("/api/v1/eggs/{id}/export"));
    assert!(paths.contains_key("/api/v1/egg-catalog"));
    assert!(paths.contains_key("/api/v1/egg-catalog/refresh"));
    assert!(paths.contains_key("/api/v1/egg-catalog/imports"));
}

async fn call_text(app: &Router, method: &str, cookie: &str, path: &str, body: &str) -> Response {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("cookie", cookie)
        .header("content-type", "application/json")
        .body(Body::from(body.to_owned()))
        .expect("a valid request");
    send(app, request).await
}

fn export_document() -> serde_json::Value {
    serde_json::json!({
        "version": 1,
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
        "tags": ["minecraft"],
        "variables": [{
            "name": "Java Version",
            "description": "The Java runtime version",
            "env_variable": "JAVA_VERSION",
            "default_value": "21",
            "rules": ["required", "numeric"],
            "sort_order": 1,
            "user_viewable": true,
            "user_editable": true
        }]
    })
}

#[tokio::test]
async fn an_exported_egg_document_imports_back_as_a_new_egg() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/eggs/import",
        Some(export_document()),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created = json(created).await;
    let created_id = created["id"].as_str().expect("an id").to_owned();

    let exported = call(
        &app,
        "GET",
        &fixture.admin,
        &format!("/api/v1/eggs/{created_id}/export"),
        None,
    )
    .await;
    assert_eq!(exported.status(), StatusCode::OK);
    let document = json(exported).await;
    assert_eq!(document["version"], 1);
    assert_eq!(document["name"], "Vanilla Minecraft");
    assert_eq!(document["docker_images"][0], "ghcr.io/example/java:21");
    assert_eq!(document["startup_commands"][0], "java -jar server.jar");
    assert_eq!(document["variables"][0]["env_variable"], "JAVA_VERSION");

    let imported = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/eggs/import",
        Some(document),
    )
    .await;
    assert_eq!(imported.status(), StatusCode::CREATED);
    let imported = json(imported).await;
    let imported_id = imported["id"].as_str().expect("an id");
    assert_ne!(imported_id, created_id);
    assert_eq!(imported["docker_images"], created["docker_images"]);
    assert_eq!(imported["startup_commands"], created["startup_commands"]);
    assert_eq!(imported["install_script"], created["install_script"]);
    assert_eq!(imported["config_files"], created["config_files"]);
    assert_eq!(imported["startup_detection"], created["startup_detection"]);
    assert_eq!(imported["stop_command"], created["stop_command"]);
    assert_eq!(imported["log_configuration"], created["log_configuration"]);
    assert_eq!(imported["features"], created["features"]);
    assert_eq!(imported["file_denylist"], created["file_denylist"]);
    assert_eq!(imported["force_outgoing_ip"], created["force_outgoing_ip"]);
    assert_eq!(imported["update_url"], created["update_url"]);
    assert_eq!(imported["tags"], created["tags"]);

    let original_variables = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            &format!("/api/v1/eggs/{created_id}/variables"),
            None,
        )
        .await,
    )
    .await;
    let imported_variables = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            &format!("/api/v1/eggs/{imported_id}/variables"),
            None,
        )
        .await,
    )
    .await;
    let original_variable = &original_variables["data"][0];
    let imported_variable = &imported_variables["data"][0];
    for field in [
        "name",
        "description",
        "env_variable",
        "default_value",
        "rules",
        "required",
        "sort_order",
        "user_viewable",
        "user_editable",
    ] {
        assert_eq!(
            imported_variable[field], original_variable[field],
            "field {field}"
        );
    }
}

#[tokio::test]
async fn importing_a_reserved_environment_name_rewrites_variable_and_startup() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let mut document = export_document();
    document["startup_commands"] =
        serde_json::json!(["run --port {{SERVER_PORT}} --memory {{SERVER_MEMORY}}"]);
    document["variables"] = serde_json::json!([{
        "name": "Server Port",
        "env_variable": "SERVER_PORT",
        "default_value": "25565",
        "rules": ["required"]
    }]);

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/eggs/import",
        Some(document),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let created = json(created).await;
    assert_eq!(
        created["startup_commands"][0],
        "run --port {{EGG_SERVER_PORT}} --memory {{SERVER_MEMORY}}"
    );
    let id = created["id"].as_str().expect("an id");
    let variables = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            &format!("/api/v1/eggs/{id}/variables"),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(variables["data"][0]["env_variable"], "EGG_SERVER_PORT");
    assert_eq!(variables["data"][0]["default_value"], "25565");
    assert_eq!(variables["data"][0]["required"], true);
}

#[tokio::test]
async fn malformed_import_documents_are_rejected_without_creating_an_egg() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let broken = call_text(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/eggs/import",
        "{not json",
    )
    .await;
    assert_eq!(broken.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let mut no_images = export_document();
    no_images["docker_images"] = serde_json::json!([]);
    let response = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/eggs/import",
        Some(no_images),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let mut missing_fields = export_document();
    missing_fields
        .as_object_mut()
        .expect("an object")
        .remove("docker_images");
    let response = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/eggs/import",
        Some(missing_fields),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let mut unsupported = export_document();
    unsupported["version"] = serde_json::json!(99);
    let response = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/eggs/import",
        Some(unsupported),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let mut bad_env = export_document();
    bad_env["variables"][0]["env_variable"] = serde_json::json!("BAD NAME");
    let response = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/eggs/import",
        Some(bad_env),
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let listed = json(call(&app, "GET", &fixture.admin, "/api/v1/eggs", None).await).await;
    assert_eq!(listed["data"].as_array().expect("a page").len(), 0);
}

#[tokio::test]
async fn egg_import_and_export_require_egg_permissions() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let created = json(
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
    let id = created["id"].as_str().expect("an id");

    let refused = call(
        &app,
        "GET",
        &fixture.owner,
        &format!("/api/v1/eggs/{id}/export"),
        None,
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    let refused = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/eggs/import",
        Some(export_document()),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    fixture
        .harness
        .grant(fixture.owner_id, Permission::EggView)
        .await;
    let allowed = call(
        &app,
        "GET",
        &fixture.owner,
        &format!("/api/v1/eggs/{id}/export"),
        None,
    )
    .await;
    assert_eq!(allowed.status(), StatusCode::OK);
    let refused = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/eggs/import",
        Some(export_document()),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    fixture
        .harness
        .grant(fixture.owner_id, Permission::EggCreate)
        .await;
    let created = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/eggs/import",
        Some(export_document()),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
}
fn catalog_entry(identifier: &str, name: &str, url: &str) -> serde_json::Value {
    serde_json::json!({
        "identifier": identifier,
        "name": name,
        "author": "support",
        "description": "A game server template",
        "version": "1.0.0",
        "url": url,
        "tags": [identifier]
    })
}

fn egg_document(identifier: &str, name: &str) -> String {
    serde_json::json!({
        "name": name,
        "identifier": identifier,
        "author": "support",
        "description": "A game server template",
        "docker_images": ["ghcr.io/pelican-eggs/yolks:java_21"],
        "startup_commands": ["java -jar server.jar"],
        "features": ["eula"],
        "variables": [{
            "name": "Java Version",
            "description": "The Java runtime",
            "env_variable": "JAVA_VERSION",
            "default_value": "21",
            "rules": "required|numeric",
            "sort_order": 1,
            "user_viewable": true,
            "user_editable": true
        }]
    })
    .to_string()
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one router scenario covers refresh, search, catalog import, URL import, and invalid inputs"
)]
async fn catalog_refreshes_searches_and_installs_from_entry_and_url() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    fixture.harness.catalog_source.set_index(
        serde_json::json!({
            "entries": [
                catalog_entry("paper", "Paper", "https://example.com/paper.json"),
                catalog_entry(
                    "vanilla",
                    "Vanilla Minecraft",
                    "https://example.com/vanilla.json"
                )
            ]
        })
        .to_string(),
    );
    fixture.harness.catalog_source.set_document(
        "https://example.com/paper.json",
        egg_document("paper", "Paper"),
    );
    fixture.harness.catalog_source.set_document(
        "https://example.com/url.json",
        egg_document("url-egg", "URL Egg"),
    );

    let refreshed = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/egg-catalog/refresh",
        None,
    )
    .await;
    assert_eq!(refreshed.status(), StatusCode::OK);
    assert_eq!(json(refreshed).await.as_array().expect("entries").len(), 2);

    let searched = call(
        &app,
        "GET",
        &fixture.admin,
        "/api/v1/egg-catalog?search=MINECRAFT",
        None,
    )
    .await;
    assert_eq!(searched.status(), StatusCode::OK);
    let page = json(searched).await;
    assert_eq!(page["meta"]["total"], 1);
    assert_eq!(page["data"][0]["identifier"], "vanilla");

    let sorted = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/egg-catalog?sort=name&direction=desc",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(sorted["data"][0]["identifier"], "vanilla");
    assert_eq!(sorted["data"][1]["identifier"], "paper");

    let filtered = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/egg-catalog?search=paper&sort=name",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(filtered["meta"]["total"], 1);
    assert_eq!(filtered["data"][0]["identifier"], "paper");

    let unknown_sort = call(
        &app,
        "GET",
        &fixture.admin,
        "/api/v1/egg-catalog?sort=description",
        None,
    )
    .await;
    assert_eq!(unknown_sort.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let imported = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/egg-catalog/imports",
        Some(serde_json::json!({ "identifier": "paper" })),
    )
    .await;
    assert_eq!(imported.status(), StatusCode::CREATED);
    let egg = json(imported).await;
    assert_eq!(egg["identifier"], "paper");
    assert_eq!(
        egg["docker_images"][0],
        "ghcr.io/pelican-eggs/yolks:java_21"
    );
    let id = egg["id"].as_str().expect("an id");
    let variables = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            &format!("/api/v1/eggs/{id}/variables"),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(variables["data"][0]["env_variable"], "JAVA_VERSION");
    assert_eq!(variables["data"][0]["default_value"], "21");

    let from_url = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/egg-catalog/imports",
        Some(serde_json::json!({ "url": "https://example.com/url.json" })),
    )
    .await;
    assert_eq!(from_url.status(), StatusCode::CREATED);
    assert_eq!(json(from_url).await["identifier"], "url-egg");

    fixture
        .harness
        .catalog_source
        .set_document("https://example.com/broken.json", "not json");
    let broken = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/egg-catalog/imports",
        Some(serde_json::json!({ "url": "https://example.com/broken.json" })),
    )
    .await;
    assert_eq!(broken.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let unknown = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/egg-catalog/imports",
        Some(serde_json::json!({ "identifier": "absent" })),
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);

    let empty = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/egg-catalog/imports",
        Some(serde_json::json!({})),
    )
    .await;
    assert_eq!(empty.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let file_url = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/egg-catalog/imports",
        Some(serde_json::json!({ "url": "file:///etc/passwd" })),
    )
    .await;
    assert_eq!(file_url.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let listed = json(call(&app, "GET", &fixture.admin, "/api/v1/eggs", None).await).await;
    assert_eq!(listed["meta"]["total"], 2);
}

#[tokio::test]
async fn unreachable_catalog_reports_failure_and_keeps_existing_eggs() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let existing = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/eggs",
        Some(egg_body("Existing", "existing")),
    )
    .await;
    assert_eq!(existing.status(), StatusCode::CREATED);

    let unreachable = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/egg-catalog/refresh",
        None,
    )
    .await;
    assert_eq!(unreachable.status(), StatusCode::SERVICE_UNAVAILABLE);

    fixture.harness.catalog_source.set_index(
        serde_json::json!({
            "entries": [catalog_entry("paper", "Paper", "https://example.com/paper.json")]
        })
        .to_string(),
    );
    let refreshed = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/egg-catalog/refresh",
        None,
    )
    .await;
    assert_eq!(refreshed.status(), StatusCode::OK);

    fixture
        .harness
        .catalog_source
        .set_index_error(leaf_kernel::error::DomainError::unavailable("egg catalog"));
    let failed = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/egg-catalog/refresh",
        None,
    )
    .await;
    assert_eq!(failed.status(), StatusCode::SERVICE_UNAVAILABLE);
    let cached = json(call(&app, "GET", &fixture.admin, "/api/v1/egg-catalog", None).await).await;
    assert_eq!(cached["meta"]["total"], 1);

    fixture.harness.catalog_source.set_document_error(
        "https://example.com/unreachable.json",
        leaf_kernel::error::DomainError::unavailable("egg document"),
    );
    let failed_import = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/egg-catalog/imports",
        Some(serde_json::json!({ "url": "https://example.com/unreachable.json" })),
    )
    .await;
    assert_eq!(failed_import.status(), StatusCode::SERVICE_UNAVAILABLE);

    let listed = json(call(&app, "GET", &fixture.admin, "/api/v1/eggs", None).await).await;
    assert_eq!(listed["meta"]["total"], 1);
}

#[tokio::test]
async fn a_pelican_egg_document_imports_through_the_document_endpoint() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let document = serde_json::json!({
        "meta": { "version": "PLCN_v2", "update_url": "https://example.com/eggs/paper.json" },
        "name": "Paper",
        "author": "support",
        "description": "Paper server",
        "features": null,
        "docker_images": { "Java 21": "ghcr.io/pelican-eggs/yolks:java_21" },
        "file_denylist": [],
        "startup": "java -jar {{SERVER_JARFILE}}",
        "config": {
            "files": "{\"server.properties\":{\"parser\":\"properties\",\"find\":{\"difficulty\":\"easy\"}}}",
            "startup": "{\"done\":\"Done\"}",
            "logs": "{\"location\":\"logs/latest.log\"}",
            "stop": "end"
        },
        "scripts": {
            "installation": {
                "script": "#!/bin/bash\necho install",
                "container": "ghcr.io/pelican-eggs/installers:debian",
                "entrypoint": "bash"
            }
        },
        "variables": [{
            "name": "Server Jar File",
            "description": "The jar",
            "env_variable": "SERVER_JARFILE",
            "default_value": "server.jar",
            "user_viewable": true,
            "user_editable": true,
            "rules": "required|string|max:20",
            "field_type": "text"
        }]
    });

    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/eggs/import",
        Some(document),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let egg = json(created).await;
    assert_eq!(egg["identifier"], "paper");
    assert_eq!(
        egg["docker_images"][0],
        "ghcr.io/pelican-eggs/yolks:java_21"
    );
    assert_eq!(egg["startup_commands"][0], "java -jar {{SERVER_JARFILE}}");
    assert_eq!(egg["stop_command"], "end");
    assert_eq!(egg["update_url"], "https://example.com/eggs/paper.json");
}

#[tokio::test]
async fn the_catalog_repository_can_be_read_and_set() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let custom = "https://example.com/custom/index.json";
    fixture.harness.catalog_source.set_index_at(
        custom,
        serde_json::json!({
            "entries": [catalog_entry("custom", "Custom Egg", "https://example.com/custom/egg.json")]
        })
        .to_string(),
    );

    let initial = call(
        &app,
        "GET",
        &fixture.admin,
        "/api/v1/egg-catalog/source",
        None,
    )
    .await;
    assert_eq!(initial.status(), StatusCode::OK);
    assert!(json(initial).await["url"].is_null());

    let refused = call(
        &app,
        "PUT",
        &fixture.owner,
        "/api/v1/egg-catalog/source",
        Some(serde_json::json!({ "url": custom })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let saved = call(
        &app,
        "PUT",
        &fixture.admin,
        "/api/v1/egg-catalog/source",
        Some(serde_json::json!({ "url": custom })),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    assert_eq!(json(saved).await["url"], custom);

    let listed = call(&app, "GET", &fixture.admin, "/api/v1/egg-catalog", None).await;
    let page = json(listed).await;
    assert_eq!(page["data"][0]["identifier"], "custom");

    let invalid = call(
        &app,
        "PUT",
        &fixture.admin,
        "/api/v1/egg-catalog/source",
        Some(serde_json::json!({ "url": "file:///etc/passwd" })),
    )
    .await;
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn setting_a_github_repository_crawls_and_indexes_its_eggs() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let repo = "https://github.com/pelican-eggs/generic";
    fixture.harness.catalog_source.set_repository_documents(
        repo,
        vec![domain_eggs::RepositoryDocument {
            url: "https://raw.githubusercontent.com/pelican-eggs/generic/main/bun/egg-bun.yaml"
                .to_owned(),
            document: "meta:\n  version: PLCN_v3\nname: Bun\ndocker_images:\n  Bun: ghcr.io/pelican-eggs/yolks:bun_latest\nstartup: bun run index.js\n".to_owned(),
        }],
    );

    let saved = call(
        &app,
        "PUT",
        &fixture.admin,
        "/api/v1/egg-catalog/source",
        Some(serde_json::json!({ "url": repo })),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);

    let listed = json(call(&app, "GET", &fixture.admin, "/api/v1/egg-catalog", None).await).await;
    assert_eq!(listed["data"][0]["identifier"], "bun");
    assert_eq!(
        listed["data"][0]["url"],
        "https://raw.githubusercontent.com/pelican-eggs/generic/main/bun/egg-bun.yaml"
    );
}

#[tokio::test]
async fn catalog_routes_require_egg_permissions() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);

    let refused = call(&app, "GET", &fixture.owner, "/api/v1/egg-catalog", None).await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    let refused = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/egg-catalog/refresh",
        None,
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    let refused = call(
        &app,
        "POST",
        &fixture.owner,
        "/api/v1/egg-catalog/imports",
        Some(serde_json::json!({ "identifier": "paper" })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn updating_an_egg_audits_only_changed_fields_and_skips_unchanged_saves() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    let created = call(
        &app,
        "POST",
        &fixture.admin,
        "/api/v1/eggs",
        Some(egg_body("Vanilla", "vanilla")),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let id = json(created).await["id"].as_str().expect("id").to_owned();

    for _ in 0..2 {
        let updated = call(
            &app,
            "PATCH",
            &fixture.admin,
            &format!("/api/v1/eggs/{id}"),
            Some(serde_json::json!({ "name": "Renamed" })),
        )
        .await;
        assert_eq!(updated.status(), StatusCode::OK);
    }

    let page = domain_audit::AuditRepository::query(
        fixture.harness.audit.repository.as_ref(),
        &domain_audit::AuditQuery {
            event: Some(domain_audit::AuditEvent::AdminEggUpdated),
            ..domain_audit::AuditQuery::default()
        },
        &domain_audit::AuditScope::Global {
            allowed_nodes: None,
        },
    )
    .await
    .expect("audit lists");
    assert_eq!(page.entries().len(), 1);
    let changes = page.entries()[0].changes();
    let find = |field: &str| {
        changes
            .iter()
            .find(|change| change.field() == field)
            .expect("change")
    };
    assert_eq!(find("name").previous(), Some(&serde_json::json!("Vanilla")));
    assert_eq!(find("name").current(), Some(&serde_json::json!("Renamed")));
    assert!(changes.iter().all(|change| change.field() != "author"));
}

#[tokio::test]
async fn the_egg_list_filters_sorts_and_paginates() {
    let fixture = fixture().await;
    let app = app(&fixture.harness);
    for (name, identifier) in [("Zeta Egg", "zeta-egg"), ("Alpha Egg", "alpha-egg")] {
        let created = call(
            &app,
            "POST",
            &fixture.admin,
            "/api/v1/eggs",
            Some(egg_body(name, identifier)),
        )
        .await;
        assert_eq!(created.status(), StatusCode::CREATED, "{name}");
    }
    let names = |page: &serde_json::Value| -> Vec<String> {
        page["data"]
            .as_array()
            .expect("a list")
            .iter()
            .map(|egg| egg["name"].as_str().expect("a name").to_owned())
            .collect()
    };

    let filtered =
        json(call(&app, "GET", &fixture.admin, "/api/v1/eggs?name=ALP", None).await).await;
    assert_eq!(names(&filtered), ["Alpha Egg"]);
    assert_eq!(filtered["meta"]["total"], 1);

    let by_identifier = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/eggs?identifier=zeta",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(names(&by_identifier), ["Zeta Egg"]);

    let sorted =
        json(call(&app, "GET", &fixture.admin, "/api/v1/eggs?sort=name", None).await).await;
    assert_eq!(names(&sorted), ["Alpha Egg", "Zeta Egg"]);

    let descending = json(
        call(
            &app,
            "GET",
            &fixture.admin,
            "/api/v1/eggs?sort=identifier&direction=desc&per_page=1&page=1",
            None,
        )
        .await,
    )
    .await;
    assert_eq!(names(&descending), ["Zeta Egg"]);
    assert_eq!(descending["meta"]["total"], 2);

    let unknown = call(
        &app,
        "GET",
        &fixture.admin,
        "/api/v1/eggs?sort=version",
        None,
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::UNPROCESSABLE_ENTITY);
}
