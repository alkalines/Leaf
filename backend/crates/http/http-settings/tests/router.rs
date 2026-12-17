//! Router tests: public branding before sign-in, admin branding updates, and
//! theme resolution.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use http_core::testing::Harness;
use leaf_kernel::id::NodeId;
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

const SMALL_PNG: &str = "data:image/png;base64,aGVsbG8=";

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_users::router())
        .merge(http_settings::router())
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

async fn login(app: &Router, identifier: &str, password: &str) -> String {
    let body = format!(r#"{{"identifier":"{identifier}","password":"{password}"}}"#);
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

async fn admin_harness() -> (Harness, Router) {
    let harness = Harness::new(NodeId::new());
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    let app = app(&harness);

    (harness, app)
}

#[tokio::test]
async fn public_branding_answers_without_a_session() {
    let (_, app) = admin_harness().await;

    let response = send(
        &app,
        Request::builder()
            .uri("/api/v1/branding")
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    let branding = json(response).await;
    assert_eq!(branding["site_name"], "Alkalines Leaf");
    assert_eq!(branding["attribution"]["visible"], true);
    assert_eq!(branding["attribution"]["text"], "Powered by Alkalines Leaf");
}

#[tokio::test]
async fn an_administrator_saves_branding_and_it_applies_publicly() {
    let (_, app) = admin_harness().await;
    let cookie = login(&app, "admin@example.com", "pw").await;

    let saved = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri("/api/v1/settings/branding")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(format!(
                r##"{{"site_name":"Leaf Hosting","logo":"{SMALL_PNG}","primary_color":"#112233","accent_color":"#445566","default_theme":"dark","attribution_visible":false}}"##
            )))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK, "{:?}", saved.status());
    let view = json(saved).await;
    assert_eq!(view["site_name"], "Leaf Hosting");
    assert_eq!(view["default_theme"], "dark");
    assert_eq!(view["logo"], SMALL_PNG);

    let public = send(
        &app,
        Request::builder()
            .uri("/api/v1/branding")
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    let branding = json(public).await;
    assert_eq!(branding["site_name"], "Leaf Hosting");
    assert_eq!(branding["logo"], SMALL_PNG);
    assert_eq!(branding["primary_color"], "#112233");
    assert_eq!(branding["accent_color"], "#445566");
    assert_eq!(branding["default_theme"], "dark");
    assert_eq!(branding["attribution"]["visible"], false);
    assert_eq!(branding["attribution"]["text"], "Powered by Alkalines Leaf");
}

#[tokio::test]
async fn an_invalid_logo_is_422_and_the_previous_logo_remains() {
    let (_, app) = admin_harness().await;
    let cookie = login(&app, "admin@example.com", "pw").await;

    let first = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri("/api/v1/settings/branding")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(format!(r#"{{"logo":"{SMALL_PNG}"}}"#)))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(first.status(), StatusCode::OK);

    let bad = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri("/api/v1/settings/branding")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"logo":"data:image/gif;base64,aGVsbG8="}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(bad.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let current = send(
        &app,
        Request::builder()
            .uri("/api/v1/settings/branding")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(json(current).await["logo"], SMALL_PNG);
}

#[tokio::test]
async fn a_plain_user_cannot_change_branding() {
    let (harness, app) = admin_harness().await;
    harness
        .state
        .auth
        .register("plain@example.com", "pw")
        .await
        .expect("registers");
    let cookie = login(&app, "plain@example.com", "pw").await;

    let response = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri("/api/v1/settings/branding")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"site_name":"Hijacked"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_forced_theme_wins_over_the_user_choice_and_a_disabled_mode_falls_back() {
    let (_, app) = admin_harness().await;
    let admin_cookie = login(&app, "admin@example.com", "pw").await;

    // The admin forces dark; a user selecting light still gets dark.
    let forced = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri("/api/v1/settings/branding")
            .header("cookie", &admin_cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"forced_theme":"dark"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(forced.status(), StatusCode::OK);

    let preference = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri("/api/v1/users/me")
            .header("cookie", &admin_cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"appearance":"light"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(preference.status(), StatusCode::OK);

    let theme = send(
        &app,
        Request::builder()
            .uri("/api/v1/settings/theme")
            .header("cookie", &admin_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(theme.status(), StatusCode::OK);
    assert_eq!(json(theme).await["theme"], "dark");

    // Stop forcing and disable dark: a saved dark preference falls back to light.
    let unforced = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri("/api/v1/settings/branding")
            .header("cookie", &admin_cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"forced_theme":null,"dark_enabled":false}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(unforced.status(), StatusCode::OK);

    let dark_preference = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri("/api/v1/users/me")
            .header("cookie", &admin_cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"appearance":"dark"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(dark_preference.status(), StatusCode::OK);

    let theme = send(
        &app,
        Request::builder()
            .uri("/api/v1/settings/theme")
            .header("cookie", &admin_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(json(theme).await["theme"], "light");
}
