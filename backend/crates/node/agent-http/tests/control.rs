mod common;

use agent_api::{ActionRequest, ActionResponse, ErrorCode};
use serde_json::json;

#[tokio::test]
async fn malformed_and_blank_envelopes_are_rejected_with_validation() {
    let pki = common::TestPki::new();
    let server = common::mock_server();
    let addr = common::start_control(server, pki.control_tls()).await;
    let client = common::mtls_client(addr, &pki.ca_pem(), Some(&pki.identity_pem("panel")));
    let url = format!("https://localhost:{}/v1/actions", addr.port());

    let malformed = client
        .post(&url)
        .header("content-type", "application/json")
        .body("{not json")
        .send()
        .await
        .expect("the request completes");
    assert_eq!(malformed.status(), 400);
    let answer = ActionResponse::from_json(&malformed.bytes().await.expect("body"))
        .expect("an error envelope");
    assert_eq!(
        answer.action_error().expect("a failure").code(),
        ErrorCode::Validation
    );

    let blank = client
        .post(&url)
        .header("content-type", "application/json")
        .body(r#"{"action":"   ","data":{}}"#)
        .send()
        .await
        .expect("the request completes");
    assert_eq!(blank.status(), 400);
    let answer =
        ActionResponse::from_json(&blank.bytes().await.expect("body")).expect("an error envelope");
    assert_eq!(
        answer.action_error().expect("a failure").code(),
        ErrorCode::Validation
    );
}

#[tokio::test]
async fn an_unknown_action_names_itself_in_the_error() {
    let pki = common::TestPki::new();
    let server = common::mock_server();
    let addr = common::start_control(server, pki.control_tls()).await;
    let client = common::mtls_client(addr, &pki.ca_pem(), Some(&pki.identity_pem("panel")));

    let response = client
        .post(format!("https://localhost:{}/v1/actions", addr.port()))
        .json(&ActionRequest::new("incus.nope", json!({})))
        .send()
        .await
        .expect("the request completes");

    assert_eq!(response.status(), 200);
    let answer = ActionResponse::from_json(&response.bytes().await.expect("body"))
        .expect("an action envelope");
    let error = answer.action_error().expect("a failure");
    assert_eq!(error.code(), ErrorCode::UnknownAction);
    assert!(
        error.message().contains("incus.nope"),
        "{}",
        error.message()
    );
}

#[tokio::test]
async fn readiness_answers_ready_to_an_authenticated_client() {
    let pki = common::TestPki::new();
    let server = common::mock_server();
    let addr = common::start_control(server, pki.control_tls()).await;
    let client = common::mtls_client(addr, &pki.ca_pem(), Some(&pki.identity_pem("panel")));

    let response = client
        .get(format!("https://localhost:{}/readyz", addr.port()))
        .send()
        .await
        .expect("the request completes");

    assert_eq!(response.status(), 200);
    let body: serde_json::Value = response.json().await.expect("json");
    assert_eq!(body["ready"], true);
}

#[tokio::test]
async fn a_client_without_a_certificate_is_rejected() {
    let pki = common::TestPki::new();
    let server = common::mock_server();
    let addr = common::start_control(server, pki.control_tls()).await;
    let client = common::mtls_client(addr, &pki.ca_pem(), None);

    let result = client
        .get(format!("https://localhost:{}/readyz", addr.port()))
        .send()
        .await;

    assert!(
        result.is_err(),
        "a certificate-less client must be rejected"
    );
}

#[tokio::test]
async fn a_foreign_certificate_is_rejected() {
    let pki = common::TestPki::new();
    let foreign = common::TestPki::new();
    let server = common::mock_server();
    let addr = common::start_control(server, pki.control_tls()).await;
    let client = common::mtls_client(addr, &pki.ca_pem(), Some(&foreign.identity_pem("panel")));

    let result = client
        .get(format!("https://localhost:{}/readyz", addr.port()))
        .send()
        .await;

    assert!(
        result.is_err(),
        "a certificate from another CA must be rejected"
    );
}
