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

async fn call(
    app: &Router,
    method: &str,
    path: &str,
    cookie: &str,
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

#[tokio::test]
async fn admin_reads_settings_grouped_by_area_and_regular_users_are_refused() {
    let (harness, app) = admin_harness().await;
    let admin_cookie = login(&app, "admin@example.com", "pw").await;

    let response = call(&app, "GET", "/api/v1/settings", &admin_cookie, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json(response).await;
    assert_eq!(body["general"]["display_units"], "binary");
    assert_eq!(body["general"]["client_databases_enabled"], true);
    assert_eq!(body["general"]["client_databases_allow_random"], true);
    assert_eq!(body["mail"]["account_created"], true);
    assert_eq!(body["backup"]["backup_throttle_limit"], 0);
    assert_eq!(body["miscellaneous"]["avatar_provider"], "initials");
    assert_eq!(body["operations"]["dashboard_update_entry"], true);
    assert_eq!(body["operations"]["rate_limits"]["file-pull"]["limit"], 10);
    assert_eq!(body["extensions"]["safe_mode"], false);
    assert_eq!(body["locks"]["read_only"], false);
    assert_eq!(body["locks"]["demo_mode"], false);

    harness
        .state
        .auth
        .register("plain@example.com", "pw")
        .await
        .expect("registers");
    let plain_cookie = login(&app, "plain@example.com", "pw").await;
    let refused = call(&app, "GET", "/api/v1/settings", &plain_cookie, None).await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn environment_defines_the_value_and_locks_the_setting() {
    let (harness, app) = admin_harness().await;
    let mut environment = app_settings::SettingsEnvironment::default();
    environment.set_override("display_units", "decimal");
    harness.state.settings.set_environment(environment);
    let admin_cookie = login(&app, "admin@example.com", "pw").await;

    let response = call(&app, "GET", "/api/v1/settings", &admin_cookie, None).await;
    let body = json(response).await;
    assert_eq!(body["general"]["display_units"], "decimal");
    assert!(
        body["locks"]["locked_fields"]
            .as_array()
            .expect("array")
            .iter()
            .any(|value| value == "display_units")
    );

    let refused = call(
        &app,
        "PUT",
        "/api/v1/settings",
        &admin_cookie,
        Some(serde_json::json!({ "display_units": "binary" })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    let still = call(&app, "GET", "/api/v1/settings", &admin_cookie, None).await;
    assert_eq!(json(still).await["general"]["display_units"], "decimal");
}

#[tokio::test]
async fn demo_mode_refuses_settings_saves() {
    let (harness, app) = admin_harness().await;
    harness
        .state
        .settings
        .set_environment(app_settings::SettingsEnvironment::new(
            true,
            false,
            std::collections::BTreeMap::new(),
        ));
    let admin_cookie = login(&app, "admin@example.com", "pw").await;

    let refused = call(
        &app,
        "PUT",
        "/api/v1/settings",
        &admin_cookie,
        Some(serde_json::json!({ "activity_retention_days": 7 })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    let read = call(&app, "GET", "/api/v1/settings", &admin_cookie, None).await;
    assert_eq!(json(read).await["locks"]["demo_mode"], true);
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "the scenario covers runtime application, rate limits, audit redaction, and retention"
)]
async fn saving_settings_takes_effect_for_requests_background_work_and_audit() {
    let (harness, app) = admin_harness().await;
    let actor = leaf_kernel::id::UserId::new();

    // Seed an old activity record, then advance time so it falls past retention.
    let old_server = leaf_kernel::id::ServerId::new();
    harness
        .state
        .audit
        .record_activity(
            &domain_audit::ActivityDraft::new(
                domain_audit::AuditEvent::ServerPowerStart,
                Some(domain_audit::Actor::user(
                    actor,
                    actor.to_string(),
                    None,
                    domain_audit::AuthMethod::Session,
                )),
                harness.state.clock.now(),
            )
            .with_server(old_server)
            .with_subject(domain_audit::AuditSubject::server(old_server, None)),
        )
        .await
        .expect("recorded");
    harness.fixed_clock.advance(20 * 24 * 60 * 60);
    let fresh_server = leaf_kernel::id::ServerId::new();
    harness
        .state
        .audit
        .record_activity(
            &domain_audit::ActivityDraft::new(
                domain_audit::AuditEvent::ServerPowerStop,
                Some(domain_audit::Actor::user(
                    actor,
                    actor.to_string(),
                    None,
                    domain_audit::AuthMethod::Session,
                )),
                harness.state.clock.now(),
            )
            .with_server(fresh_server)
            .with_subject(domain_audit::AuditSubject::server(fresh_server, None)),
        )
        .await
        .expect("recorded");

    // Seed a webhook delivery that will be older than the new retention.
    let webhook = harness
        .state
        .webhooks
        .create(domain_operations::NewWebhook {
            name: "ops".to_owned(),
            description: None,
            endpoint: "https://hooks.example.test".to_owned(),
            events: vec!["server:power.start".to_owned()],
            webhook_type: "generic".to_owned(),
            payload_template: None,
            headers: std::collections::BTreeMap::new(),
            secret: "secret".to_owned(),
            scope: domain_audit::EventScope::Global,
            server_id: None,
        })
        .await
        .expect("webhook");
    harness
        .state
        .webhooks
        .test_delivery(webhook.id())
        .await
        .expect("delivered");
    harness.webhook_dispatcher.wait_for_attempts(1).await;
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            if !harness
                .state
                .webhooks
                .deliveries(webhook.id())
                .await
                .expect("listed")
                .is_empty()
            {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the queued test delivery is recorded");
    harness.fixed_clock.advance(10 * 24 * 60 * 60);
    let admin_cookie = login(&app, "admin@example.com", "pw").await;

    let saved = call(
        &app,
        "PUT",
        "/api/v1/settings",
        &admin_cookie,
        Some(serde_json::json!({
            "activity_retention_days": 14,
            "activity_hide_admin": true,
            "webhook_retention_days": 7,
            "webhook_timeout_seconds": 9,
            "dashboard_update_entry": false,
            "rate_limits": { "file-pull": { "limit": 2, "period_seconds": 60 } },
            "extension_hub_url": "https://hub.example.test",
            "extension_hub_username": "leaf",
            "extension_hub_token": "super-secret-token"
        })),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK, "{:?}", saved.status());
    let saved = json(saved).await;
    assert_eq!(saved["operations"]["activity_retention_days"], 14);
    assert_eq!(saved["operations"]["activity_hide_admin"], true);
    assert_eq!(saved["operations"]["webhook_retention_days"], 7);
    assert_eq!(saved["operations"]["webhook_timeout_seconds"], 9);
    assert_eq!(saved["operations"]["dashboard_update_entry"], false);
    assert_eq!(saved["extensions"]["hub_url"], "https://hub.example.test");
    assert_eq!(saved["extensions"]["hub_username"], "leaf");
    assert_eq!(saved["extensions"]["hub_token_set"], true);
    assert!(!saved.to_string().contains("super-secret-token"));

    // Subsequent reads and background services use the new values.
    let read = call(&app, "GET", "/api/v1/settings", &admin_cookie, None).await;
    assert_eq!(json(read).await["operations"]["activity_hide_admin"], true);
    assert!(harness.state.hide_admin_activity());
    assert_eq!(
        harness
            .state
            .rate_limiter
            .policy(http_core::RateLimitAction::FilePull)
            .limit(),
        2
    );
    assert_eq!(harness.state.webhooks.retention_days(), 7);
    assert_eq!(
        harness.state.webhooks.timeout(),
        std::time::Duration::from_secs(9)
    );

    // Old activity and webhook deliveries were pruned; fresh activity stays.
    let activity = domain_audit::AuditRepository::query_activity(
        harness.audit.repository.as_ref(),
        &domain_audit::ActivityQuery::default(),
        &domain_audit::ActivityScope::Global,
    )
    .await
    .expect("lists");
    assert!(
        activity
            .entries()
            .iter()
            .all(|record| record.event() != domain_audit::AuditEvent::ServerPowerStart),
        "old activity was pruned"
    );
    assert!(
        activity
            .entries()
            .iter()
            .any(|record| record.event() == domain_audit::AuditEvent::ServerPowerStop)
    );
    assert!(
        harness
            .state
            .webhooks
            .deliveries(webhook.id())
            .await
            .expect("deliveries")
            .is_empty(),
        "old webhook deliveries were pruned"
    );

    // The audit record names the changed keys and redacts the secret.
    let audit = domain_audit::AuditRepository::query(
        harness.audit.repository.as_ref(),
        &domain_audit::AuditQuery {
            event: Some(domain_audit::AuditEvent::AdminSettingsUpdated),
            ..domain_audit::AuditQuery::default()
        },
        &domain_audit::AuditScope::Global {
            allowed_nodes: None,
        },
    )
    .await
    .expect("lists audit");
    let record = audit.entries().last().expect("an audit record");
    let changes = record.changes();
    let find = |field: &str| {
        changes
            .iter()
            .find(|change| change.field() == field)
            .expect("change")
    };
    let token = find("extension_hub_token");
    assert!(token.is_redacted());
    assert_eq!(token.previous(), None);
    assert_eq!(token.current(), None);
    assert!(
        !record
            .properties()
            .to_string()
            .contains("super-secret-token")
    );
    assert_eq!(
        find("extension_hub_url").current(),
        Some(&serde_json::json!("https://hub.example.test"))
    );

    // The configured rate limit governs checks.
    let user = leaf_kernel::id::UserId::new();
    for _ in 0..2 {
        harness
            .state
            .check_rate_limit(
                http_core::RateLimitAction::FilePull,
                http_core::RateLimitSubject::User(user),
                user,
                true,
            )
            .expect("within the limit");
    }
    assert!(
        harness
            .state
            .check_rate_limit(
                http_core::RateLimitAction::FilePull,
                http_core::RateLimitSubject::User(user),
                user,
                true,
            )
            .is_err()
    );
}

#[tokio::test]
async fn operational_settings_round_trip_and_validate() {
    let (harness, app) = admin_harness().await;
    let admin_cookie = login(&app, "admin@example.com", "pw").await;

    let saved = call(
        &app,
        "PUT",
        "/api/v1/settings",
        &admin_cookie,
        Some(serde_json::json!({
            "display_units": "decimal",
            "display_width": "wide",
            "navigation_layout": "top",
            "client_allocations_enabled": true,
            "client_databases_allow_random": false,
            "client_databases_enabled": false,
            "allocation_creation_enabled": true,
            "allocation_port_range": { "start": 25565, "end": 25575 },
            "editable_server_descriptions": false,
            "file_edit_limit_bytes": 1_048_576,
            "transfer_batch_timeout_minutes": 60,
            "backup_throttle_limit": 3,
            "backup_throttle_period_minutes": 30,
            "mail_notifications": { "account_created": false },
            "extension_safe_mode": true,
            "extension_development_mode": true,
            "extension_import_size_limit_bytes": 1_048_576
        })),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    let body = json(saved).await;
    assert_eq!(body["general"]["display_units"], "decimal");
    assert_eq!(body["general"]["display_width"], "wide");
    assert_eq!(body["general"]["navigation_layout"], "top");
    assert_eq!(body["general"]["client_allocations_enabled"], true);
    assert_eq!(body["general"]["client_databases_enabled"], false);
    assert_eq!(body["general"]["client_databases_allow_random"], false);
    assert_eq!(body["general"]["allocation_creation_enabled"], true);
    assert_eq!(body["general"]["allocation_port_range"]["start"], 25565);
    assert_eq!(body["general"]["allocation_port_range"]["end"], 25575);
    assert_eq!(body["general"]["editable_server_descriptions"], false);
    assert_eq!(body["general"]["file_edit_limit_bytes"], 1_048_576);
    assert_eq!(body["general"]["transfer_batch_timeout_minutes"], 60);
    assert_eq!(body["backup"]["backup_throttle_limit"], 3);
    assert_eq!(body["backup"]["backup_throttle_period_minutes"], 30);
    assert_eq!(body["mail"]["account_created"], false);
    assert_eq!(body["extensions"]["safe_mode"], true);
    assert_eq!(body["extensions"]["development_mode"], true);
    assert_eq!(body["extensions"]["import_size_limit_bytes"], 1_048_576);
    assert!(
        harness
            .state
            .effective_features()
            .require_databases()
            .is_err(),
        "disabling client databases refuses database creation"
    );
    assert!(
        !harness.state.effective_features().databases_allow_random(),
        "disabling random database hosts turns off the feature"
    );

    let public = send(
        &app,
        Request::builder()
            .uri("/api/v1/branding")
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(public.status(), StatusCode::OK);
    let public = json(public).await;
    assert_eq!(public["display_width"], "wide");
    assert_eq!(public["navigation_layout"], "top");

    let invalid = call(
        &app,
        "PUT",
        "/api/v1/settings",
        &admin_cookie,
        Some(serde_json::json!({ "activity_retention_days": 0 })),
    )
    .await;
    assert_eq!(invalid.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn extension_captcha_and_avatar_providers_appear_in_settings() {
    let (harness, app) = admin_harness().await;
    harness
        .state
        .extensions
        .register(
            "providers",
            domain_extensions::ResolvedExtensionPoints {
                captcha_providers: vec![domain_extensions::CaptchaProviderDefinition {
                    name: "turnstile".into(),
                    label: "Cloudflare Turnstile".into(),
                }],
                avatar_providers: vec![domain_extensions::AvatarProviderDefinition {
                    name: "boring-avatars".into(),
                    label: "Boring Avatars".into(),
                }],
                ..domain_extensions::ResolvedExtensionPoints::default()
            },
        )
        .expect("register providers");
    let cookie = login(&app, "admin@example.com", "pw").await;

    let response = call(&app, "GET", "/api/v1/settings", &cookie, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json(response).await;
    let captcha = body["miscellaneous"]["captcha_providers"]
        .as_array()
        .expect("captcha providers");
    assert!(captcha.contains(&serde_json::json!("turnstile")));
    let avatars = body["miscellaneous"]["avatar_providers"]
        .as_array()
        .expect("avatar providers");
    assert!(avatars.contains(&serde_json::json!("boring-avatars")));
}

#[tokio::test]
async fn default_language_is_saved_and_served_in_public_branding() {
    let (_, app) = admin_harness().await;
    let cookie = login(&app, "admin@example.com", "pw").await;

    let saved = call(
        &app,
        "PUT",
        "/api/v1/settings",
        &cookie,
        Some(serde_json::json!({ "default_language": "pt-BR" })),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    assert_eq!(json(saved).await["general"]["default_language"], "pt-BR");

    let branding = send(
        &app,
        Request::builder()
            .uri("/api/v1/branding")
            .body(Body::empty())
            .expect("a valid request"),
    )
    .await;
    assert_eq!(branding.status(), StatusCode::OK);
    assert_eq!(json(branding).await["default_language"], "pt-BR");

    let refused = call(
        &app,
        "PUT",
        "/api/v1/settings",
        &cookie,
        Some(serde_json::json!({ "default_language": "xx-XX" })),
    )
    .await;
    assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
}
