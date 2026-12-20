//! Router tests: SSO provider administration, incomplete configuration
//! refusal, sign-in provider listing, email-first discovery, signed handoff,
//! and passkey management.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use http_core::testing::Harness;
use leaf_kernel::id::NodeId;
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_users::router())
        .merge(http_sso::router())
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

fn oidc_body(enabled: bool) -> String {
    format!(
        r#"{{"kind":"oidc","provider_id":"oidc","issuer":"https://issuer.example.com","client_id":"cid","client_secret":"secret","scopes":["openid","email"],"callback_url":"https://panel.example.com/auth/callback","enabled":{enabled}}}"#
    )
}

#[tokio::test]
async fn an_administrator_saves_an_enabled_oidc_provider_with_its_callback() {
    let (_, app) = admin_harness().await;
    let cookie = login(&app, "admin@example.com", "pw").await;

    let saved = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/sso/providers")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(oidc_body(true)))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::CREATED);
    let view = json(saved).await;
    assert_eq!(view["enabled"], true);
    assert_eq!(view["kind"], "oidc");
    assert_eq!(
        view["callback_url"],
        "https://panel.example.com/auth/callback"
    );

    let listed = send(
        &app,
        Request::builder()
            .uri("/api/v1/sso/providers")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);
    assert_eq!(json(listed).await["meta"]["total"], 1);
}

#[tokio::test]
async fn provider_lists_filter_panel_wide_and_organization_scoped() {
    let (_, app) = admin_harness().await;
    let cookie = login(&app, "admin@example.com", "pw").await;

    let saved = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/sso/providers")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(oidc_body(true)))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::CREATED);

    let panel = send(
        &app,
        Request::builder()
            .uri("/api/v1/sso/providers?panel=true")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(panel.status(), StatusCode::OK);
    assert_eq!(json(panel).await["meta"]["total"], 1);

    let organization = send(
        &app,
        Request::builder()
            .uri("/api/v1/sso/providers?panel=false")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(organization.status(), StatusCode::OK);
    assert_eq!(json(organization).await["meta"]["total"], 0);
}

#[tokio::test]
async fn enabling_an_incomplete_provider_is_422() {
    let (_, app) = admin_harness().await;
    let cookie = login(&app, "admin@example.com", "pw").await;

    let incomplete = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/sso/providers")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"kind":"oidc","provider_id":"oidc","client_id":"","client_secret":"","callback_url":"","enabled":true}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(incomplete.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let social = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/sso/providers")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"kind":"social","provider_id":"google","client_id":"","client_secret":"","callback_url":"https://panel.example.com/callback","enabled":true}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(social.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn an_enabled_social_provider_is_offered_on_sign_in() {
    let (_, app) = admin_harness().await;
    let cookie = login(&app, "admin@example.com", "pw").await;

    let saved = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/sso/providers")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"kind":"social","provider_id":"google","issuer":"https://accounts.google.com","client_id":"cid","client_secret":"secret","scopes":["email"],"callback_url":"https://panel.example.com/callback","enabled":true}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::CREATED);

    let offered = send(
        &app,
        Request::builder()
            .uri("/api/v1/sso/sign-in-providers?provider_id=google&per_page=1&sort=provider_id&direction=desc")
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(offered.status(), StatusCode::OK);
    let list = json(offered).await;
    assert_eq!(list["data"][0]["provider_id"], "google");
    assert_eq!(list["data"][0]["kind"], "social");
    assert_eq!(list["meta"]["per_page"], 1);
    assert_eq!(list["meta"]["total"], 1);
}

#[tokio::test]
async fn discovery_returns_no_redirect_when_no_organization_sso_applies() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");

    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/sso/discovery")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"email":"owner@example.com"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let view = json(response).await;
    assert!(view["authorize_url"].is_null());
    assert!(view["provider_id"].is_null());
}

#[tokio::test]
async fn a_plain_user_cannot_manage_providers() {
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
            .method("POST")
            .uri("/api/v1/sso/providers")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(oidc_body(true)))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_valid_handoff_token_logs_in_and_a_forged_one_is_401() {
    let (harness, app) = admin_harness().await;
    let admin_cookie = login(&app, "admin@example.com", "pw").await;
    let admin = harness
        .state
        .auth
        .find_by_username("admin")
        .await
        .expect("lookup")
        .expect("admin exists");

    let issued = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/sso/handoffs")
            .header("cookie", &admin_cookie)
            .header("content-type", "application/json")
            .body(Body::from(format!(r#"{{"user_id":"{}"}}"#, admin.id())))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(issued.status(), StatusCode::CREATED);
    let token = json(issued).await["token"]
        .as_str()
        .expect("a token")
        .to_owned();

    let redeemed = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/sso/handoffs/redemption")
            .header("content-type", "application/json")
            .body(Body::from(format!(r#"{{"token":"{token}"}}"#)))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(redeemed.status(), StatusCode::OK);
    let session_cookie = redeemed
        .headers()
        .get("set-cookie")
        .expect("a session cookie")
        .to_str()
        .expect("an ascii cookie")
        .split(';')
        .next()
        .expect("the name=value pair")
        .to_owned();

    let current = send(
        &app,
        Request::builder()
            .uri("/api/v1/sessions/current")
            .header("cookie", &session_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(current.status(), StatusCode::OK);

    let listed = send(
        &app,
        Request::builder()
            .uri("/api/v1/sessions")
            .header("cookie", &session_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);
    let sessions = json(listed).await;
    let current_session = sessions["data"]
        .as_array()
        .expect("a list")
        .iter()
        .find(|session| session["current"] == true)
        .expect("the current session");
    assert_eq!(current_session["remember_me"], true, "{sessions}");

    let forged = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/sso/handoffs/redemption")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"token":"forged.token"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(forged.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn linking_and_unlinking_an_identity_round_trips() {
    let (_, app) = admin_harness().await;
    let cookie = login(&app, "admin@example.com", "pw").await;

    let linked = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/sso/identities")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"provider_id":"google","subject":"sub-1","email":"admin@example.com"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(linked.status(), StatusCode::CREATED);
    assert_eq!(json(linked).await["subject"], "sub-1");

    let listed = send(
        &app,
        Request::builder()
            .uri("/api/v1/sso/identities?provider_id=google&per_page=1&sort=subject&direction=desc")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    let listed = json(listed).await;
    assert_eq!(listed["data"][0]["subject"], "sub-1");
    assert_eq!(listed["meta"]["total"], 1);

    let unlinked = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri("/api/v1/sso/identities/sub-1")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(unlinked.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn a_passkey_registration_challenge_answers_and_removal_of_a_missing_passkey_is_404() {
    let (_, app) = admin_harness().await;
    let cookie = login(&app, "admin@example.com", "pw").await;

    let challenge = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/passkeys/registrations")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"name":"Laptop"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(challenge.status(), StatusCode::OK);
    let view = json(challenge).await;
    assert!(view["challenge_id"].as_str().is_some(), "{view}");
    assert!(view["challenge_json"].as_str().is_some(), "{view}");

    let listed = send(
        &app,
        Request::builder()
            .uri("/api/v1/passkeys?per_page=1&sort=name")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);
    let listed = json(listed).await;
    assert_eq!(listed["data"].as_array().map(Vec::len), Some(0));
    assert_eq!(listed["meta"]["total"], 0);

    let missing = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri("/api/v1/passkeys/6a1c1f1e-0000-4000-8000-000000000099")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn extension_oauth_provider_appears_in_the_catalog() {
    let (harness, app) = admin_harness().await;
    harness
        .state
        .extensions
        .register(
            "sign-in-plus",
            domain_extensions::ResolvedExtensionPoints {
                oauth_providers: vec![domain_extensions::OAuthProviderDefinition {
                    name: "github".into(),
                    label: "GitHub".into(),
                }],
                ..domain_extensions::ResolvedExtensionPoints::default()
            },
        )
        .expect("register provider");
    let cookie = login(&app, "admin@example.com", "pw").await;

    let response = send(
        &app,
        Request::builder()
            .method("GET")
            .uri("/api/v1/sso/oauth-providers?name=github&per_page=1&sort=name")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json(response).await;
    let providers = body["data"].as_array().expect("a list");
    assert!(
        providers
            .iter()
            .any(|provider| provider["name"] == "github" && provider["label"] == "GitHub")
    );
    assert_eq!(body["meta"]["total"], 1);
}
