//! Router tests: login, the current session, logout, registration, self-service,
//! password change, 2FA and administrator management.

use app_auth::TotpProvider as _;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use domain_users::UserRepository as _;
use http_core::testing::{CountingTotp, Harness};
use leaf_kernel::id::NodeId;
use leaf_kernel::policy::TwoFactorRequirement;
use tower::ServiceExt;
use tower_sessions::SessionManagerLayer;

fn app(harness: &Harness) -> Router {
    Router::new()
        .merge(http_sessions::router())
        .merge(http_users::router())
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

#[tokio::test]
async fn registering_returns_201_and_the_new_account() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);

    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/users")
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"email":"new@example.com","password":"correct horse"}"#,
            ))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::CREATED);

    let user = json(response).await;

    assert_eq!(user["email"], "new@example.com");
    assert_eq!(user["is_admin"], true, "the first account administers");
    assert_eq!(user["two_factor_active"], false);
}

#[tokio::test]
async fn a_taken_email_is_409() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register("taken@example.com", "pw")
        .await
        .expect("registers");

    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/users")
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"email":"taken@example.com","password":"pw"}"#,
            ))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn a_self_registration_cannot_ask_for_the_admin_role() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");

    let response = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/users")
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"email":"sneaky@example.com","password":"pw","is_admin":true}"#,
            ))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn wrong_credentials_are_401() {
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
            .uri("/api/v1/sessions")
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"identifier":"owner@example.com","password":"wrong"}"#,
            ))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn logging_out_ends_the_session() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    let cookie = login(&app, "owner@example.com", "pw").await;

    let response = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri("/api/v1/sessions/current")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn changing_the_password_requires_the_current_one() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    let cookie = login(&app, "owner@example.com", "pw").await;

    let wrong = send(
        &app,
        Request::builder()
            .method("PUT")
            .uri("/api/v1/users/me/password")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"current_password":"nope","new_password":"next"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(wrong.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let right = send(
        &app,
        Request::builder()
            .method("PUT")
            .uri("/api/v1/users/me/password")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"current_password":"pw","new_password":"next"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(right.status(), StatusCode::NO_CONTENT);

    let account = harness
        .state
        .auth
        .list_users()
        .await
        .expect("lists")
        .into_iter()
        .next()
        .expect("one account");
    let stored = harness
        .state
        .auth
        .find_user(account.id())
        .await
        .expect("reads");
    assert_eq!(stored.password_hash().as_str(), "plain:next");
}

#[tokio::test]
async fn activating_two_factor_needs_the_code_it_issued() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    let cookie = login(&app, "owner@example.com", "pw").await;

    let started = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/users/me/two-factor")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(started.status(), StatusCode::OK);
    let activation = json(started).await;
    assert_eq!(activation["secret"], "SECRET");
    assert!(
        activation["otpauth_uri"]
            .as_str()
            .expect("a uri")
            .starts_with("otpauth://totp/")
    );

    let at = harness.clock.now();
    let code = CountingTotp
        .code_at(
            "SECRET",
            u64::try_from(at.as_second()).expect("a post-epoch instant"),
        )
        .expect("a code");

    let confirmed = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/users/me/two-factor/verifications")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(format!(r#"{{"code":"{code}"}}"#)))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(confirmed.status(), StatusCode::OK);
    let codes = json(confirmed).await;
    assert_eq!(codes["recovery_codes"].as_array().map(Vec::len), Some(10));

    let me = send(
        &app,
        Request::builder()
            .uri("/api/v1/users/me")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    let me = json(me).await;
    assert_eq!(me["two_factor_active"], true, "{me}");
}

#[tokio::test]
async fn an_administrator_lists_and_removes_accounts() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    harness
        .state
        .auth
        .register("other@example.com", "pw")
        .await
        .expect("registers");
    let cookie = login(&app, "admin@example.com", "pw").await;

    let listed = send(
        &app,
        Request::builder()
            .uri("/api/v1/users")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);
    let page = json(listed).await;
    assert_eq!(page["meta"]["total"], 2, "{page}");

    let other = page["data"]
        .as_array()
        .expect("a list")
        .iter()
        .find(|user| user["email"] == "other@example.com")
        .expect("the other account")
        .get("id")
        .and_then(|id| id.as_str())
        .expect("an id")
        .to_owned();

    let removed = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/users/{other}"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);
    assert_eq!(harness.users.list().await.expect("lists").len(), 1);
}

#[tokio::test]
async fn a_plain_user_cannot_change_another_account() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    let owner = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    harness
        .state
        .auth
        .register("stranger@example.com", "pw")
        .await
        .expect("registers");
    let cookie = login(&app, "stranger@example.com", "pw").await;

    let response = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/users/{}", owner.id()))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"email":"hijacked@example.com"}"#))
            .expect("a valid request"),
    )
    .await;

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_covered_unenrolled_user_is_refused_other_endpoints_until_two_factor_setup() {
    let mut harness = Harness::new(NodeId::new());
    harness.state.two_factor_requirement = TwoFactorRequirement::All;
    let app = app(&harness);
    let user = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    let cookie = login(&app, "owner@example.com", "pw").await;

    // Only two-factor setup, self read, and logout are allowed.
    let refused = send(
        &app,
        Request::builder()
            .uri("/api/v1/users")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let started = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/users/me/two-factor")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(started.status(), StatusCode::OK);
    let activation = json(started).await;
    let at = harness.clock.now();
    let code = CountingTotp
        .code_at(
            activation["secret"].as_str().expect("a secret"),
            u64::try_from(at.as_second()).expect("post-epoch"),
        )
        .expect("a code");
    let confirmed = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/users/me/two-factor/verifications")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(format!(r#"{{"code":"{code}"}}"#)))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(confirmed.status(), StatusCode::OK);

    // Once enrolled, the account is allowed through.
    let allowed = send(
        &app,
        Request::builder()
            .uri("/api/v1/users/me")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(allowed.status(), StatusCode::OK);
    let _ = user;
}

#[tokio::test]
async fn an_administrator_is_covered_by_the_admins_requirement_while_a_plain_user_is_not() {
    let mut harness = Harness::new(NodeId::new());
    harness.state.two_factor_requirement = TwoFactorRequirement::Admins;
    let app = app(&harness);
    let admin = harness
        .state
        .auth
        .register("admin@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(admin.id()).await;
    harness
        .state
        .auth
        .register("plain@example.com", "pw")
        .await
        .expect("registers");
    let admin_cookie = login(&app, "admin@example.com", "pw").await;
    let plain_cookie = login(&app, "plain@example.com", "pw").await;

    let admin_refused = send(
        &app,
        Request::builder()
            .uri("/api/v1/users/me")
            .header("cookie", &admin_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(
        admin_refused.status(),
        StatusCode::OK,
        "self read is allowed"
    );

    let admin_list = send(
        &app,
        Request::builder()
            .uri("/api/v1/users")
            .header("cookie", &admin_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(admin_list.status(), StatusCode::FORBIDDEN);

    let plain_self = send(
        &app,
        Request::builder()
            .uri("/api/v1/users/me")
            .header("cookie", &plain_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(plain_self.status(), StatusCode::OK);
}

#[tokio::test]
async fn profile_avatar_requires_uploads_enabled_and_clears_with_null() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    let cookie = login(&app, "owner@example.com", "pw").await;
    let image = "data:image/png;base64,aGVsbG8=";

    // Default provider is initials: uploads are refused.
    let refused = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri("/api/v1/users/me")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(format!(r#"{{"avatar":"{image}"}}"#)))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);

    // Enable uploads as an administrator.
    harness
        .state
        .settings
        .set_branding(app_settings::BrandingChanges {
            avatar_provider: Some(domain_settings::AvatarProviderSetting::Uploads),
            ..Default::default()
        })
        .await
        .expect("saves branding");

    let uploaded = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri("/api/v1/users/me")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(format!(
                r#"{{"avatar":"{image}","customization":{{"density":"compact"}}}}"#
            )))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(uploaded.status(), StatusCode::OK);
    let body = json(uploaded).await;
    assert_eq!(body["avatar"], image);
    assert_eq!(body["customization"]["density"], "compact");

    let cleared = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri("/api/v1/users/me")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"avatar":null}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(cleared.status(), StatusCode::OK);
    assert_eq!(json(cleared).await["avatar"], serde_json::Value::Null);

    let invalid = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri("/api/v1/users/me")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"customization":"compact"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let unsupported = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri("/api/v1/users/me")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"avatar":"data:text/html;base64,aGVsbG8="}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(unsupported.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn a_profile_language_is_saved_and_a_malformed_tag_keeps_the_previous_one() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    let cookie = login(&app, "owner@example.com", "pw").await;

    let saved = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri("/api/v1/users/me")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"language":"pt-BR"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    assert_eq!(json(saved).await["language"], "pt-BR");

    let rejected = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri("/api/v1/users/me")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"language":"portuguese"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(rejected.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let unknown = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri("/api/v1/users/me")
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"language":"xx-XX"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(unknown.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let current = send(
        &app,
        Request::builder()
            .uri("/api/v1/users/me")
            .header("cookie", &cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(json(current).await["language"], "pt-BR");
}
