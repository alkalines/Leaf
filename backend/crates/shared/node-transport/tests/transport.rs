mod common;

use std::sync::Arc;

use std::convert::Infallible;
use std::future::Ready;
use std::task::{Context, Poll};

use common::{
    TestCa, assert_no_application_data, client_config_with, connect_pair, fingerprint,
    hybrid_provider, node_leaf, panel_leaf, provider, ticketing_server_config,
};
use node_transport::ExporterBinding;
use node_transport::{TlsMaterial, TransportError};
use rcgen::ExtendedKeyUsagePurpose;
use rustls::HandshakeKind;
use rustls::ProtocolVersion;
use rustls::client::Resumption;
use rustls::crypto::aws_lc_rs;
use tokio::net::TcpListener;
use tonic::server::NamedService;
use tonic::service::Routes;
use tonic::transport::{Channel, Endpoint};
use tower::ServiceExt;

#[tokio::test]
async fn hybrid_tls_accepts_mutual_certificates_and_binds_the_exporter() {
    let ca = TestCa::new();
    let node = node_leaf(&ca);
    let panel = panel_leaf(&ca);
    let server = node_transport::server_config(&node.material(&ca)).expect("a server config");
    let client =
        node_transport::client_config(&panel.material(&ca), "node-1").expect("a client config");

    let (client_stream, server_stream) = connect_pair(server, client, "node-1").await;
    let client_stream = client_stream.expect("the client handshake");
    let server_stream = server_stream.expect("the server handshake");

    let client_binding =
        node_transport::client_exporter(&client_stream).expect("a client exporter binding");
    let server_binding =
        node_transport::server_exporter(&server_stream).expect("a server exporter binding");

    assert_eq!(client_binding.bytes, server_binding.bytes);
    assert_eq!(
        client_binding.negotiated_group,
        node_transport::REQUIRED_GROUP
    );
    assert_eq!(
        server_binding.negotiated_group,
        node_transport::REQUIRED_GROUP
    );
    assert_eq!(client_binding.peer.name, "node-1");
    assert_eq!(server_binding.peer.name, "panel");
    assert_eq!(
        client_binding.peer.fingerprint_sha256,
        fingerprint(&node.cert_pem)
    );
    assert_eq!(
        server_binding.peer.fingerprint_sha256,
        fingerprint(&panel.cert_pem)
    );
    assert_eq!(
        client_stream.get_ref().1.protocol_version(),
        Some(ProtocolVersion::TLSv1_3)
    );
    assert_eq!(
        server_stream.get_ref().1.protocol_version(),
        Some(ProtocolVersion::TLSv1_3)
    );
}

#[tokio::test]
async fn classical_only_client_is_refused_before_application_data() {
    let ca = TestCa::new();
    let server =
        node_transport::server_config(&node_leaf(&ca).material(&ca)).expect("a server config");
    let panel = panel_leaf(&ca);
    let classical = provider(vec![aws_lc_rs::kx_group::X25519]);
    let client = client_config_with(
        classical,
        ca.ca_pem(),
        Some((&panel.cert_pem, &panel.key_pem)),
        Resumption::disabled(),
        false,
    );

    let (client_stream, server_stream) = connect_pair(server, client, "node-1").await;

    assert!(
        client_stream.is_err(),
        "a classical-only client must not complete the handshake"
    );
    assert!(
        server_stream.is_err(),
        "the server must refuse a classical-only client"
    );
}

#[tokio::test]
async fn client_without_a_certificate_is_refused_by_the_server() {
    let ca = TestCa::new();
    let server =
        node_transport::server_config(&node_leaf(&ca).material(&ca)).expect("a server config");
    let client = client_config_with(
        hybrid_provider(),
        ca.ca_pem(),
        None,
        Resumption::disabled(),
        false,
    );

    let (client_stream, server_stream) = connect_pair(server, client, "node-1").await;

    assert!(
        server_stream.is_err(),
        "the server must refuse a client with no certificate"
    );
    if let Ok(mut stream) = client_stream {
        assert_no_application_data(&mut stream).await;
    }
}

#[tokio::test]
async fn client_certificate_from_another_ca_is_refused_by_the_server() {
    let ca = TestCa::new();
    let other_ca = TestCa::new();
    let server =
        node_transport::server_config(&node_leaf(&ca).material(&ca)).expect("a server config");
    let foreign = panel_leaf(&other_ca);
    let client = client_config_with(
        hybrid_provider(),
        ca.ca_pem(),
        Some((&foreign.cert_pem, &foreign.key_pem)),
        Resumption::disabled(),
        false,
    );

    let (client_stream, server_stream) = connect_pair(server, client, "node-1").await;

    assert!(
        server_stream.is_err(),
        "the server must refuse a client certificate from another CA"
    );
    if let Ok(mut stream) = client_stream {
        assert_no_application_data(&mut stream).await;
    }
}

#[tokio::test]
async fn early_data_is_not_accepted() {
    let ca = TestCa::new();
    let server =
        node_transport::server_config(&node_leaf(&ca).material(&ca)).expect("a server config");
    let panel = panel_leaf(&ca);
    let client = client_config_with(
        hybrid_provider(),
        ca.ca_pem(),
        Some((&panel.cert_pem, &panel.key_pem)),
        Resumption::in_memory_sessions(8),
        true,
    );

    for attempt in 0..2 {
        let (client_stream, server_stream) =
            connect_pair(Arc::clone(&server), Arc::clone(&client), "node-1").await;
        let client_stream = client_stream.expect("the client handshake");
        let mut server_stream = server_stream.expect("the server handshake");

        assert!(
            !client_stream.get_ref().1.is_early_data_accepted(),
            "attempt {attempt}: the server accepted early data"
        );
        assert!(
            server_stream.get_mut().1.early_data().is_none(),
            "attempt {attempt}: the server exposed 0-RTT data"
        );
        assert_eq!(
            client_stream.get_ref().1.handshake_kind(),
            Some(HandshakeKind::Full),
            "attempt {attempt}: the client did not perform a full handshake"
        );
        assert_eq!(
            server_stream.get_ref().1.handshake_kind(),
            Some(HandshakeKind::Full),
            "attempt {attempt}: the server did not perform a full handshake"
        );
    }
}

#[tokio::test]
async fn resumption_is_disabled_and_each_connection_is_a_full_handshake() {
    let ca = TestCa::new();
    let node = node_leaf(&ca);
    let panel = panel_leaf(&ca);

    // A client willing to resume still gets no ticket from the server profile.
    let server = node_transport::server_config(&node.material(&ca)).expect("a server config");
    let resuming_client = client_config_with(
        hybrid_provider(),
        ca.ca_pem(),
        Some((&panel.cert_pem, &panel.key_pem)),
        Resumption::in_memory_sessions(8),
        false,
    );
    let mut exporters = Vec::new();
    for _ in 0..2 {
        let (client_stream, server_stream) =
            connect_pair(Arc::clone(&server), Arc::clone(&resuming_client), "node-1").await;
        let client_stream = client_stream.expect("the client handshake");
        let server_stream = server_stream.expect("the server handshake");
        assert_eq!(
            client_stream.get_ref().1.handshake_kind(),
            Some(HandshakeKind::Full)
        );
        assert_eq!(
            server_stream.get_ref().1.handshake_kind(),
            Some(HandshakeKind::Full)
        );
        exporters.push(
            node_transport::client_exporter(&client_stream)
                .expect("an exporter")
                .bytes,
        );
    }
    assert_ne!(exporters[0], exporters[1]);

    // The client profile refuses to resume even against a server that issues tickets.
    let ticketing_server = ticketing_server_config(ca.ca_pem(), &node);
    let client =
        node_transport::client_config(&panel.material(&ca), "node-1").expect("a client config");
    for _ in 0..2 {
        let (client_stream, server_stream) =
            connect_pair(Arc::clone(&ticketing_server), Arc::clone(&client), "node-1").await;
        let client_stream = client_stream.expect("the client handshake");
        let server_stream = server_stream.expect("the server handshake");
        assert_eq!(
            client_stream.get_ref().1.handshake_kind(),
            Some(HandshakeKind::Full)
        );
        assert_eq!(
            server_stream.get_ref().1.handshake_kind(),
            Some(HandshakeKind::Full)
        );
    }
}

#[tokio::test]
async fn exporter_is_per_connection_and_binds_the_envelope_handshake() {
    let ca = TestCa::new();
    let server =
        node_transport::server_config(&node_leaf(&ca).material(&ca)).expect("a server config");
    let client = node_transport::client_config(&panel_leaf(&ca).material(&ca), "node-1")
        .expect("a client config");

    let mut exporters = Vec::new();
    for _ in 0..2 {
        let (client_stream, server_stream) =
            connect_pair(Arc::clone(&server), Arc::clone(&client), "node-1").await;
        let client_stream = client_stream.expect("the client handshake");
        let server_stream = server_stream.expect("the server handshake");
        let client_binding =
            node_transport::client_exporter(&client_stream).expect("a client exporter binding");
        let server_binding =
            node_transport::server_exporter(&server_stream).expect("a server exporter binding");
        assert_eq!(client_binding.bytes, server_binding.bytes);
        exporters.push(client_binding.bytes);

        if exporters.len() == 1 {
            let node_key = pq_envelope::NodeStaticKey::generate();
            let (init, pending) =
                pq_envelope::begin_handshake(&node_key.public_key(), &client_binding.bytes)
                    .expect("a handshake init");
            let (reply, mut node_session) =
                pq_envelope::accept_handshake(&node_key, &init, &server_binding.bytes)
                    .expect("a handshake reply");
            let mut panel_session = pending
                .finish(&reply, &client_binding.bytes)
                .expect("a panel session");
            let record = panel_session
                .seal(
                    pq_envelope::ContentType::ControlJson,
                    None,
                    b"bound to the TLS exporter",
                )
                .expect("a sealed record");
            let opened = node_session
                .open(&record)
                .expect("the node opens the record");
            assert_eq!(opened.plaintext, b"bound to the TLS exporter");
        }
    }
    assert_ne!(exporters[0], exporters[1]);
}

#[test]
fn material_loads_from_directory_and_rejects_missing_files() {
    let dir = tempfile::tempdir().expect("a temp directory");
    let ca = TestCa::new();
    let node = ca.issue("node-1", ExtendedKeyUsagePurpose::ServerAuth);
    let panel = ca.issue("panel", ExtendedKeyUsagePurpose::ClientAuth);
    std::fs::write(dir.path().join("ca.pem"), ca.ca_pem()).expect("ca.pem");
    std::fs::write(dir.path().join("node-1.pem"), &node.cert_pem).expect("node-1.pem");
    std::fs::write(dir.path().join("node-1-key.pem"), &node.key_pem).expect("node-1-key.pem");
    std::fs::write(dir.path().join("panel.pem"), &panel.cert_pem).expect("panel.pem");
    std::fs::write(dir.path().join("panel-key.pem"), &panel.key_pem).expect("panel-key.pem");

    let node_material = TlsMaterial::load(dir.path(), "node-1").expect("node material");
    let panel_material = TlsMaterial::load(dir.path(), "panel").expect("panel material");
    node_transport::server_config(&node_material).expect("a server config");
    node_transport::client_config(&panel_material, "node-1").expect("a client config");

    assert!(matches!(
        TlsMaterial::load(dir.path(), "missing"),
        Err(TransportError::Read { .. })
    ));
    std::fs::remove_file(dir.path().join("ca.pem")).expect("remove ca.pem");
    assert!(matches!(
        TlsMaterial::load(dir.path(), "node-1"),
        Err(TransportError::Read { .. })
    ));
}

#[tokio::test]
async fn tonic_health_answers_over_the_hybrid_profile_and_rejects_unauthenticated_clients() {
    let ca = TestCa::new();
    let server_config =
        node_transport::server_config(&node_leaf(&ca).material(&ca)).expect("a server config");
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a loopback listener");
    let addr = listener.local_addr().expect("a local address");
    let (_reporter, health_service) = tonic_health::server::health_reporter();
    let server = tokio::spawn(async move {
        tonic::transport::Server::builder()
            .add_service(health_service)
            .serve_with_incoming(node_transport::tls_incoming(listener, server_config))
            .await
    });

    let unauthenticated = client_config_with(
        hybrid_provider(),
        ca.ca_pem(),
        None,
        Resumption::disabled(),
        false,
    );
    let endpoint =
        tonic::transport::Endpoint::from_shared(format!("http://{addr}")).expect("an endpoint");
    if let Ok(channel) = node_transport::connect_channel(endpoint, "node-1", unauthenticated).await
    {
        let mut client = tonic_health::pb::health_client::HealthClient::new(channel);
        let outcome = client
            .check(tonic_health::pb::HealthCheckRequest {
                service: String::new(),
            })
            .await;
        assert!(
            outcome.is_err(),
            "an unauthenticated client must not get a health answer"
        );
    }

    // The authenticated client still gets an answer, so the refused handshake
    // did not end the incoming stream.
    let authenticated = node_transport::client_config(&panel_leaf(&ca).material(&ca), "node-1")
        .expect("a client config");
    let endpoint =
        tonic::transport::Endpoint::from_shared(format!("http://{addr}")).expect("an endpoint");
    let channel = node_transport::connect_channel(endpoint, "node-1", authenticated)
        .await
        .expect("a channel");
    let mut client = tonic_health::pb::health_client::HealthClient::new(channel);
    let response = client
        .check(tonic_health::pb::HealthCheckRequest {
            service: String::new(),
        })
        .await
        .expect("a health response");
    assert_eq!(
        response.into_inner().status,
        i32::from(tonic_health::pb::health_check_response::ServingStatus::Serving)
    );

    server.abort();
}

/// A tonic service whose only job is to report the exporter binding it sees in
/// the request extensions.
#[derive(Clone)]
struct ExporterProbe;

impl NamedService for ExporterProbe {
    const NAME: &'static str = "test.ExporterProbe";
}

impl tower::Service<http::Request<tonic::body::Body>> for ExporterProbe {
    type Response = http::Response<tonic::body::Body>;
    type Error = Infallible;
    type Future = Ready<Result<Self::Response, Self::Error>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, request: http::Request<tonic::body::Body>) -> Self::Future {
        let header = request.extensions().get::<ExporterBinding>().map_or_else(
            || "missing".to_owned(),
            |binding| hex::encode(binding.bytes),
        );
        let response = http::Response::builder()
            .header("x-exporter", header)
            .body(tonic::body::Body::empty())
            .expect("a probe response");
        std::future::ready(Ok(response))
    }
}

fn probe_request() -> http::Request<tonic::body::Body> {
    http::Request::builder()
        .uri("http://node-1/test.ExporterProbe/Probe")
        .body(tonic::body::Body::empty())
        .expect("a probe request")
}

async fn probe_exporter(channel: Channel) -> Result<String, tonic::transport::Error> {
    let response = channel.oneshot(probe_request()).await?;
    Ok(response
        .headers()
        .get("x-exporter")
        .expect("the exporter header")
        .to_str()
        .expect("an ASCII header")
        .to_owned())
}

async fn serve_probe(
    ca: &TestCa,
) -> (
    std::net::SocketAddr,
    tokio::task::JoinHandle<Result<(), TransportError>>,
) {
    let server_config =
        node_transport::server_config(&node_leaf(ca).material(ca)).expect("a server config");
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a loopback listener");
    let addr = listener.local_addr().expect("a local address");
    let server = tokio::spawn(node_transport::serve_routes(
        listener,
        server_config,
        Routes::new(ExporterProbe),
    ));
    (addr, server)
}

/// Whether a client with `config` gets an answer from the probe service.
async fn reaches_handler(addr: std::net::SocketAddr, config: Arc<rustls::ClientConfig>) -> bool {
    let endpoint = Endpoint::from_shared(format!("http://{addr}")).expect("an endpoint");
    match node_transport::connect_channel_with_exporter(endpoint, "node-1", config).await {
        Ok((channel, _binding)) => probe_exporter(channel).await.is_ok(),
        Err(_) => false,
    }
}

#[tokio::test]
async fn serve_routes_exposes_the_same_exporter_to_handlers_and_the_connector() {
    let ca = TestCa::new();
    let client_config = node_transport::client_config(&panel_leaf(&ca).material(&ca), "node-1")
        .expect("a client config");
    let (addr, server) = serve_probe(&ca).await;

    let mut exporters = Vec::new();
    for _ in 0..2 {
        let endpoint = Endpoint::from_shared(format!("http://{addr}")).expect("an endpoint");
        let (channel, binding) = node_transport::connect_channel_with_exporter(
            endpoint,
            "node-1",
            client_config.clone(),
        )
        .await
        .expect("a channel and its exporter");
        assert_eq!(binding.negotiated_group, node_transport::REQUIRED_GROUP);
        assert_eq!(binding.peer.name, "node-1");

        let observed = probe_exporter(channel).await.expect("the handler answers");
        assert_eq!(
            observed,
            hex::encode(binding.bytes),
            "the handler must see the exporter the connector captured"
        );
        exporters.push(binding.bytes);
    }
    assert_ne!(
        exporters[0], exporters[1],
        "each connection must bind its own exporter"
    );

    server.abort();
}

#[tokio::test]
async fn serve_routes_refuses_classical_and_unauthenticated_clients() {
    let ca = TestCa::new();
    let panel = panel_leaf(&ca);
    let (addr, server) = serve_probe(&ca).await;

    let classical = client_config_with(
        provider(vec![aws_lc_rs::kx_group::X25519]),
        ca.ca_pem(),
        Some((&panel.cert_pem, &panel.key_pem)),
        Resumption::disabled(),
        false,
    );
    assert!(
        !reaches_handler(addr, classical).await,
        "a classical-only client must not reach a handler"
    );

    let unauthenticated = client_config_with(
        hybrid_provider(),
        ca.ca_pem(),
        None,
        Resumption::disabled(),
        false,
    );
    assert!(
        !reaches_handler(addr, unauthenticated).await,
        "a client without a certificate must not reach a handler"
    );

    let authenticated = node_transport::client_config(&panel_leaf(&ca).material(&ca), "node-1")
        .expect("a client config");
    assert!(
        reaches_handler(addr, authenticated).await,
        "the authenticated client still reaches the handler"
    );

    server.abort();
}
