mod common;

use agent_api::{ActionRequest, ActionResponse, ErrorCode};
use serde_json::json;

#[tokio::test]
async fn malformed_and_blank_envelopes_are_rejected_with_validation() {
    let pki = common::TestPki::new();
    let e2ee = common::E2eeFixture::new();
    let server = e2ee.server();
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
    let e2ee = common::E2eeFixture::new();
    let server = e2ee.server();
    let addr = common::start_control(server, pki.control_tls()).await;
    let client = common::mtls_client(addr, &pki.ca_pem(), Some(&pki.identity_pem("panel")));
    let session = common::handshake(&client, addr, &e2ee).await;

    let (status, answer) =
        common::sealed_action(&client, addr, &session, "incus.nope", json!({})).await;

    assert_eq!(status, 200);
    let error = answer.action_error().expect("a failure");
    assert_eq!(error.code(), ErrorCode::UnknownAction);
    assert!(
        error.message().contains("incus.nope"),
        "{}",
        error.message()
    );
}

#[tokio::test]
async fn a_valid_mtls_client_without_an_envelope_is_refused() {
    let pki = common::TestPki::new();
    let e2ee = common::E2eeFixture::new();
    let server = e2ee.server();
    let addr = common::start_control(server, pki.control_tls()).await;
    let client = common::mtls_client(addr, &pki.ca_pem(), Some(&pki.identity_pem("panel")));

    let response = client
        .post(format!("https://localhost:{}/v1/actions", addr.port()))
        .json(&ActionRequest::new("node.info", json!({})))
        .send()
        .await
        .expect("the request completes");
    assert_ne!(response.status(), 200);
    assert!(
        response.status() == 400 || response.status() == 403,
        "{}",
        response.status()
    );
}

#[tokio::test]
async fn a_valid_envelope_dispatches_and_returns_a_sealed_response() {
    let pki = common::TestPki::new();
    let e2ee = common::E2eeFixture::new();
    let server = e2ee.server();
    let addr = common::start_control(server, pki.control_tls()).await;
    let client = common::mtls_client(addr, &pki.ca_pem(), Some(&pki.identity_pem("panel")));
    let session = common::handshake(&client, addr, &e2ee).await;

    let (status, answer) =
        common::sealed_action(&client, addr, &session, "node.info", json!({})).await;

    assert_eq!(status, 200);
    let data = answer.into_result().expect("a successful answer");
    assert_eq!(data["node_id"], "localhost");
}

#[tokio::test]
async fn a_tampered_or_replayed_envelope_is_refused() {
    let pki = common::TestPki::new();
    let e2ee = common::E2eeFixture::new();
    let server = e2ee.server();
    let addr = common::start_control(server, pki.control_tls()).await;
    let client = common::mtls_client(addr, &pki.ca_pem(), Some(&pki.identity_pem("panel")));
    let session = common::handshake(&client, addr, &e2ee).await;
    let now_ms = leaf_kernel::clock::Clock::now(&leaf_kernel::clock::SystemClock).as_millisecond();
    let request_id = pq_envelope::new_request_id();
    let body = serde_json::to_vec(&ActionRequest::new("node.info", json!({}))).expect("request");
    let envelope = session.seal(&request_id, &body, now_ms).expect("sealed");
    let url = format!("https://localhost:{}/v1/actions", addr.port());

    let response = client
        .post(&url)
        .header("content-type", "application/json")
        .body(envelope.to_json().expect("json"))
        .send()
        .await
        .expect("the request completes");
    assert_eq!(response.status(), 200);

    let replayed = client
        .post(&url)
        .header("content-type", "application/json")
        .body(envelope.to_json().expect("json"))
        .send()
        .await
        .expect("the request completes");
    assert_eq!(replayed.status(), 403);

    let mut tampered = envelope.clone();
    let mut ciphertext = base64::Engine::decode(
        &base64::engine::general_purpose::STANDARD,
        tampered.ciphertext.as_bytes(),
    )
    .expect("ciphertext");
    ciphertext[0] ^= 1;
    tampered.ciphertext =
        base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &ciphertext);
    let tampered_response = client
        .post(&url)
        .header("content-type", "application/json")
        .body(tampered.to_json().expect("json"))
        .send()
        .await
        .expect("the request completes");
    assert_eq!(tampered_response.status(), 403);
}

#[tokio::test]
async fn readiness_stays_a_plain_probe_and_answers_no_action() {
    let pki = common::TestPki::new();
    let e2ee = common::E2eeFixture::new();
    let server = e2ee.server();
    let addr = common::start_control(server, pki.control_tls()).await;
    let client = common::mtls_client(addr, &pki.ca_pem(), Some(&pki.identity_pem("panel")));

    let response = client
        .post(format!("https://localhost:{}/readyz", addr.port()))
        .json(&ActionRequest::new("node.info", json!({})))
        .send()
        .await
        .expect("the request completes");
    assert_ne!(response.status(), 200);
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
