//! Router tests: login, the two-factor challenge, verification, logout, and
//! device-session management.

use app_auth::TotpProvider as _;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use http_core::testing::{CountingTotp, Harness};
use leaf_kernel::id::NodeId;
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

fn cookie(response: &Response) -> String {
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

async fn login(app: &Router, identifier: &str, password: &str) -> (StatusCode, Response) {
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

    (response.status(), response)
}

#[tokio::test]
async fn login_with_username_or_email_returns_200_and_current_session_reads_it() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register_account(app_auth::RegisterInput {
            email: "owner@example.com".to_owned(),
            username: Some("owner".to_owned()),
            password: "pw".to_owned(),
            display_name: None,
            captcha_response: None,
        })
        .await
        .expect("registers");

    for identifier in ["owner@example.com", "owner"] {
        let (status, response) = login(&app, identifier, "pw").await;
        assert_eq!(status, StatusCode::OK, "{identifier} logs in");
        let session_cookie = cookie(&response);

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
        let view = json(current).await;
        assert_eq!(view["email"], "owner@example.com");
        assert_eq!(view["username"], "owner");
    }
}

#[tokio::test]
async fn wrong_credentials_are_401_without_naming_the_field() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");

    let (unknown, unknown_response) = login(&app, "nobody@example.com", "pw").await;
    let (wrong, wrong_response) = login(&app, "owner@example.com", "bad").await;

    assert_eq!(unknown, StatusCode::UNAUTHORIZED);
    assert_eq!(wrong, StatusCode::UNAUTHORIZED);
    let unknown_body = json(unknown_response).await;
    let wrong_body = json(wrong_response).await;
    assert_eq!(unknown_body["detail"], "Wrong email or password.");
    assert_eq!(wrong_body["detail"], "Wrong email or password.");
}

#[tokio::test]
async fn a_two_factor_account_gets_202_and_no_session_until_verification() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let user = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    let activation = harness
        .state
        .auth
        .begin_totp_activation(user.id())
        .await
        .expect("starts");
    let at = harness.clock.now();
    let first_code = CountingTotp
        .code_at(
            &activation.secret,
            u64::try_from(at.as_second()).expect("post-epoch"),
        )
        .expect("a code");
    harness
        .state
        .auth
        .confirm_totp_activation(user.id(), &first_code)
        .await
        .expect("confirms");

    let (status, response) = login(&app, "owner@example.com", "pw").await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let challenge = json(response).await;
    assert!(challenge["token"].as_str().is_some(), "{challenge}");
    assert!(
        challenge["methods"]
            .as_array()
            .expect("methods")
            .iter()
            .any(|method| method == "totp")
    );

    // No session cookie was issued: the current-session read is unauthenticated.
    let current = send(
        &app,
        Request::builder()
            .uri("/api/v1/sessions/current")
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(current.status(), StatusCode::UNAUTHORIZED);

    let code = CountingTotp
        .code_at(
            &activation.secret,
            u64::try_from(at.as_second()).expect("post-epoch"),
        )
        .expect("a code");
    let verified = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/sessions/verifications")
            .header("content-type", "application/json")
            .body(Body::from(format!(
                r#"{{"token":"{}","code":"{code}"}}"#,
                challenge["token"].as_str().expect("a token")
            )))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(verified.status(), StatusCode::OK);
    let session_cookie = cookie(&verified);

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
    assert_eq!(sessions["data"][0]["remember_me"], true, "{sessions}");
}

#[tokio::test]
async fn a_two_factor_challenge_refuses_a_wrong_code() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let user = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    let activation = harness
        .state
        .auth
        .begin_totp_activation(user.id())
        .await
        .expect("starts");
    let at = harness.clock.now();
    let first_code = CountingTotp
        .code_at(
            &activation.secret,
            u64::try_from(at.as_second()).expect("post-epoch"),
        )
        .expect("a code");
    harness
        .state
        .auth
        .confirm_totp_activation(user.id(), &first_code)
        .await
        .expect("confirms");

    let (_, response) = login(&app, "owner@example.com", "pw").await;
    let challenge = json(response).await;

    let refused = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/sessions/verifications")
            .header("content-type", "application/json")
            .body(Body::from(format!(
                r#"{{"token":"{}","code":"000000"}}"#,
                challenge["token"].as_str().expect("a token")
            )))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(json(refused).await["detail"], "Invalid or expired code.");
}

#[tokio::test]
async fn a_recovery_code_completes_the_challenge_once() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let user = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    let activation = harness
        .state
        .auth
        .begin_totp_activation(user.id())
        .await
        .expect("starts");
    let at = harness.clock.now();
    let first_code = CountingTotp
        .code_at(
            &activation.secret,
            u64::try_from(at.as_second()).expect("post-epoch"),
        )
        .expect("a code");
    let codes = harness
        .state
        .auth
        .confirm_totp_activation(user.id(), &first_code)
        .await
        .expect("confirms");

    let (_, response) = login(&app, "owner@example.com", "pw").await;
    let challenge = json(response).await;
    let recovery = &codes[0];

    let accepted = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/sessions/verifications")
            .header("content-type", "application/json")
            .body(Body::from(format!(
                r#"{{"token":"{}","code":"{recovery}"}}"#,
                challenge["token"].as_str().expect("a token")
            )))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(accepted.status(), StatusCode::OK);

    // The same recovery code is refused on the next login.
    let (_, second) = login(&app, "owner@example.com", "pw").await;
    let second_challenge = json(second).await;
    let refused = send(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/sessions/verifications")
            .header("content-type", "application/json")
            .body(Body::from(format!(
                r#"{{"token":"{}","code":"{recovery}"}}"#,
                second_challenge["token"].as_str().expect("a token")
            )))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn listing_renaming_and_revoking_device_sessions() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");

    let (_, first) = login(&app, "owner@example.com", "pw").await;
    let first_cookie = cookie(&first);
    let (_, second) = login(&app, "owner@example.com", "pw").await;
    let second_cookie = cookie(&second);

    let listed = send(
        &app,
        Request::builder()
            .uri("/api/v1/sessions")
            .header("cookie", &first_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(listed.status(), StatusCode::OK);
    let page = json(listed).await;
    assert_eq!(page["meta"]["total"], 2, "{page}");
    let other_id = page["data"]
        .as_array()
        .expect("a list")
        .iter()
        .find(|session| session["current"] == false)
        .expect("the other session")["id"]
        .as_str()
        .expect("an id")
        .to_owned();

    let renamed = send(
        &app,
        Request::builder()
            .method("PATCH")
            .uri(format!("/api/v1/sessions/{other_id}"))
            .header("cookie", &first_cookie)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"name":"Laptop"}"#))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(renamed.status(), StatusCode::OK);
    assert_eq!(json(renamed).await["name"], "Laptop");

    let revoked = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri(format!("/api/v1/sessions/{other_id}"))
            .header("cookie", &first_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(revoked.status(), StatusCode::NO_CONTENT);

    // The revoked session stops authenticating; the current one keeps working.
    let revoked_client = send(
        &app,
        Request::builder()
            .uri("/api/v1/sessions/current")
            .header("cookie", &second_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(revoked_client.status(), StatusCode::UNAUTHORIZED);

    let current_client = send(
        &app,
        Request::builder()
            .uri("/api/v1/sessions/current")
            .header("cookie", &first_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(current_client.status(), StatusCode::OK);
}

#[tokio::test]
async fn revoking_others_keeps_the_current_session() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");

    let (_, first) = login(&app, "owner@example.com", "pw").await;
    let first_cookie = cookie(&first);
    let (_, second) = login(&app, "owner@example.com", "pw").await;
    let second_cookie = cookie(&second);

    let revoked = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri("/api/v1/sessions/others")
            .header("cookie", &first_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(revoked.status(), StatusCode::NO_CONTENT);

    let second_client = send(
        &app,
        Request::builder()
            .uri("/api/v1/sessions/current")
            .header("cookie", &second_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(second_client.status(), StatusCode::UNAUTHORIZED);

    let first_client = send(
        &app,
        Request::builder()
            .uri("/api/v1/sessions/current")
            .header("cookie", &first_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(first_client.status(), StatusCode::OK);
}

#[tokio::test]
async fn logging_out_ends_the_session_and_revokes_the_device() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    let (_, response) = login(&app, "owner@example.com", "pw").await;
    let session_cookie = cookie(&response);

    let logged_out = send(
        &app,
        Request::builder()
            .method("DELETE")
            .uri("/api/v1/sessions/current")
            .header("cookie", &session_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(logged_out.status(), StatusCode::NO_CONTENT);

    let after = send(
        &app,
        Request::builder()
            .uri("/api/v1/sessions/current")
            .header("cookie", &session_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(after.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn changing_the_password_revokes_other_sessions() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");

    let (_, first) = login(&app, "owner@example.com", "pw").await;
    let first_cookie = cookie(&first);
    let (_, second) = login(&app, "owner@example.com", "pw").await;
    let second_cookie = cookie(&second);

    let changed = send(
        &app,
        Request::builder()
            .method("PUT")
            .uri("/api/v1/users/me/password")
            .header("cookie", &first_cookie)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"current_password":"pw","new_password":"next"}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(changed.status(), StatusCode::NO_CONTENT);

    let other = send(
        &app,
        Request::builder()
            .uri("/api/v1/sessions/current")
            .header("cookie", &second_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(other.status(), StatusCode::UNAUTHORIZED);

    let current = send(
        &app,
        Request::builder()
            .uri("/api/v1/sessions/current")
            .header("cookie", &first_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(current.status(), StatusCode::OK);
}

#[tokio::test]
async fn the_effective_permissions_endpoint_returns_the_callers_permissions() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    let user = harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    harness.grant_root_admin(user.id()).await;

    let (_, response) = login(&app, "owner@example.com", "pw").await;
    let session_cookie = cookie(&response);

    let permissions = send(
        &app,
        Request::builder()
            .uri("/api/v1/sessions/permissions?permission=root&per_page=1&sort=permission&direction=desc")
            .header("cookie", &session_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(permissions.status(), StatusCode::OK);
    let list = json(permissions).await;
    assert_eq!(list["data"].as_array().expect("a page").len(), 1);
    assert!(
        list["data"]
            .as_array()
            .expect("a page")
            .iter()
            .any(|permission| permission == "root admin"),
        "{list}"
    );
    assert_eq!(list["meta"]["page"], 1);
    assert_eq!(list["meta"]["per_page"], 1);
    assert!(list["meta"]["total"].as_u64().expect("a total") >= 1);
}

#[tokio::test]
async fn an_inactive_session_expires_and_stops_authenticating() {
    let harness = Harness::new(NodeId::new());
    let app = app(&harness);
    harness
        .state
        .auth
        .register("owner@example.com", "pw")
        .await
        .expect("registers");
    let (_, response) = login(&app, "owner@example.com", "pw").await;
    let session_cookie = cookie(&response);

    // Advance past the default inactivity window (12 hours).
    harness.fixed_clock.advance(60 * 60 * 13);

    let after = send(
        &app,
        Request::builder()
            .uri("/api/v1/sessions/current")
            .header("cookie", &session_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(after.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_remember_me_session_outlives_the_inactivity_window_until_its_absolute_expiry() {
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
                r#"{"identifier":"owner@example.com","password":"pw","remember_me":true}"#,
            ))
            .expect("a valid request"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let session_cookie = cookie(&response);

    // Past the inactivity window but inside the remember-me lifetime.
    harness.fixed_clock.advance(60 * 60 * 24);
    let alive = send(
        &app,
        Request::builder()
            .uri("/api/v1/sessions/current")
            .header("cookie", &session_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(alive.status(), StatusCode::OK);

    // Past the remember-me lifetime.
    harness.fixed_clock.advance(60 * 60 * 24 * 31);
    let expired = send(
        &app,
        Request::builder()
            .uri("/api/v1/sessions/current")
            .header("cookie", &session_cookie)
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(expired.status(), StatusCode::UNAUTHORIZED);
}
