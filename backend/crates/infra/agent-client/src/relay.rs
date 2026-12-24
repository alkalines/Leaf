//! Panel relay to a node's data port inside a panel-initiated E2EE session.
//!
//! Console and signed file routes use this path when the browser cannot reach
//! the node's direct data URL. The panel still presents its client certificate
//! for transport TLS, but the data port refuses that certificate alone: relay
//! traffic is authenticated and encrypted by the E2EE session handshake.

use std::sync::Arc;

use base64::Engine as _;
use domain_nodes::gateway::{ConsoleFrame, FileEntry};
use futures::{SinkExt, StreamExt};
use leaf_kernel::clock::{Clock as _, SystemClock};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use pq_envelope::{Envelope, Reply, Session, new_request_id, open_stream, seal_stream};
use rustls::pki_types::{
    CertificateDer, PrivateKeyDer, PrivatePkcs1KeyDer, PrivatePkcs8KeyDer, PrivateSec1KeyDer,
    ServerName,
};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use url::Url;

use crate::{AgentPool, NodeAddress};

impl AgentPool {
    /// Relay a console session to the node's data port inside an E2EE session.
    pub(crate) async fn open_console_relay(
        &self,
        node: NodeId,
        provider_id: &str,
        input: tokio::sync::mpsc::UnboundedReceiver<ConsoleFrame>,
        output: tokio::sync::mpsc::UnboundedSender<ConsoleFrame>,
    ) -> Result<(), DomainError> {
        let address = self.address(node).await?;
        let (session, base) = self.data_session(&address, node).await?;
        let url = Url::parse(&base)
            .map_err(|error| DomainError::validation("data_endpoint", error.to_string()))?;
        let port = url.port_or_known_default().unwrap_or(443);
        let host = url
            .host_str()
            .ok_or_else(|| DomainError::validation("data_endpoint", "missing host"))?;
        let path = format!("/v1/console/{provider_id}");
        match url.scheme() {
            "https" => {
                let connector = self.tls_connector()?;
                let tcp = TcpStream::connect((host, port)).await.map_err(|error| {
                    DomainError::unavailable(format!("node data port: {error}"))
                })?;
                let server_name = ServerName::try_from(address.server_name.clone())
                    .map_err(|error| DomainError::validation("data_endpoint", error.to_string()))?;
                let stream = connector.connect(server_name, tcp).await.map_err(|error| {
                    DomainError::unavailable(format!("node data port TLS: {error}"))
                })?;
                let mut target = Url::parse(&format!("wss://{}:{port}{path}", address.server_name))
                    .map_err(|error| DomainError::validation("data_endpoint", error.to_string()))?;
                target
                    .query_pairs_mut()
                    .append_pair("session_id", &session.session_id_b64());
                let (socket, _) = tokio_tungstenite::client_async(target.to_string(), stream)
                    .await
                    .map_err(|error| {
                        DomainError::unavailable(format!("node data port console: {error}"))
                    })?;
                relay_console_socket(socket, session, input, output).await
            }
            "http" => {
                let tcp = TcpStream::connect((host, port)).await.map_err(|error| {
                    DomainError::unavailable(format!("node data port: {error}"))
                })?;
                let mut target = Url::parse(&format!("ws://{host}:{port}{path}"))
                    .map_err(|error| DomainError::validation("data_endpoint", error.to_string()))?;
                target
                    .query_pairs_mut()
                    .append_pair("session_id", &session.session_id_b64());
                let (socket, _) = tokio_tungstenite::client_async(target.to_string(), tcp)
                    .await
                    .map_err(|error| {
                        DomainError::unavailable(format!("node data port console: {error}"))
                    })?;
                relay_console_socket(socket, session, input, output).await
            }
            other => Err(DomainError::validation(
                "data_endpoint",
                format!("unsupported data endpoint scheme `{other}`"),
            )),
        }
    }

    /// Relay a file download through the node's data port inside an E2EE
    /// session.
    pub(crate) async fn relay_download_file(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
    ) -> Result<Vec<u8>, DomainError> {
        let address = self.address(node).await?;
        let (session, base) = self.data_session(&address, node).await?;
        let (client, _) = self.data_http_client(node).await?;
        let mut url = Url::parse(&format!("{base}/v1/files/{provider_id}/download"))
            .map_err(|error| DomainError::validation("data_endpoint", error.to_string()))?;
        url.query_pairs_mut()
            .append_pair("session_id", &session.session_id_b64());
        let now_ms = SystemClock.now().as_millisecond();
        let request = serde_json::to_vec(&serde_json::json!({ "path": path }))
            .map_err(|error| DomainError::unavailable(error.to_string()))?;
        let envelope = session
            .seal(&new_request_id(), &request, now_ms)
            .map_err(|error| DomainError::unavailable(error.to_string()))?;
        let body = serde_json::to_vec(&envelope)
            .map_err(|error| DomainError::unavailable(error.to_string()))?;
        let response = client
            .request(reqwest::Method::GET, url)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body)
            .send()
            .await
            .map_err(|error| DomainError::unavailable(format!("node data port: {error}")))?;
        if !response.status().is_success() {
            return Err(DomainError::unavailable(format!(
                "node data port answered HTTP {}",
                response.status()
            )));
        }
        let frames: Vec<Envelope> = response
            .json()
            .await
            .map_err(|error| DomainError::unavailable(format!("node data port body: {error}")))?;
        let now_ms = SystemClock.now().as_millisecond();
        open_stream(&session, &frames, now_ms)
            .map_err(|error| DomainError::unavailable(error.to_string()))
    }

    /// Relay a file upload through the node's data port inside an E2EE
    /// session.
    pub(crate) async fn relay_upload_file(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
        content: &[u8],
    ) -> Result<FileEntry, DomainError> {
        let address = self.address(node).await?;
        let (session, base) = self.data_session(&address, node).await?;
        let (client, _) = self.data_http_client(node).await?;
        let mut url = Url::parse(&format!("{base}/v1/files/{provider_id}/upload"))
            .map_err(|error| DomainError::validation("data_endpoint", error.to_string()))?;
        url.query_pairs_mut()
            .append_pair("session_id", &session.session_id_b64());
        let now_ms = SystemClock.now().as_millisecond();
        let frames = seal_stream(&session, content, now_ms)
            .map_err(|error| DomainError::unavailable(error.to_string()))?;
        let body = serde_json::to_vec(&serde_json::json!({
            "path": path,
            "frames": frames,
        }))
        .map_err(|error| DomainError::unavailable(error.to_string()))?;
        let response = client
            .post(url)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body)
            .send()
            .await
            .map_err(|error| DomainError::unavailable(format!("node data port: {error}")))?;
        if !response.status().is_success() {
            return Err(DomainError::unavailable(format!(
                "node data port answered HTTP {}",
                response.status()
            )));
        }
        let frames: Vec<Envelope> = response
            .json()
            .await
            .map_err(|error| DomainError::unavailable(format!("node data port answer: {error}")))?;
        let now_ms = SystemClock.now().as_millisecond();
        let bytes = open_stream(&session, &frames, now_ms)
            .map_err(|error| DomainError::unavailable(error.to_string()))?;
        let uploaded: Uploaded = serde_json::from_slice(&bytes)
            .map_err(|error| DomainError::unavailable(format!("node data port answer: {error}")))?;
        Ok(crate::parity::file_entry_from_api(uploaded.entry))
    }

    async fn data_session(
        &self,
        address: &NodeAddress,
        node: NodeId,
    ) -> Result<(Arc<Session>, String), DomainError> {
        let identity = address.identity.clone().ok_or_else(|| {
            DomainError::unavailable("the node has no registered identity; enroll it first")
        })?;
        let (client, base) = self.data_http_client(node).await?;
        let now_ms = SystemClock.now().as_millisecond();
        let (hello, pending) = pq_envelope::initiate(
            self.material.panel_identity(),
            &identity,
            &node.to_string(),
            now_ms,
        )
        .map_err(|error| DomainError::unavailable(error.to_string()))?;
        let response = client
            .post(format!("{base}/v1/session"))
            .json(&hello)
            .send()
            .await
            .map_err(|error| {
                DomainError::unavailable(format!("node data port handshake: {error}"))
            })?;
        let status = response.status();
        if !status.is_success() {
            return Err(match status.as_u16() {
                401 | 403 => DomainError::Forbidden,
                _ => DomainError::unavailable(format!(
                    "node data port handshake answered HTTP {status}"
                )),
            });
        }
        let reply: Reply = response.json().await.map_err(|error| {
            DomainError::unavailable(format!("reading the node data port reply: {error}"))
        })?;
        let session = pending
            .finish(&reply, &identity, SystemClock.now().as_millisecond())
            .map_err(|error| DomainError::unavailable(error.to_string()))?;
        Ok((Arc::new(session), base))
    }

    async fn data_http_client(
        &self,
        node: NodeId,
    ) -> Result<(reqwest::Client, String), DomainError> {
        let address = self.address(node).await?;
        let url = data_url(&address)?;
        let port = url.port_or_known_default().unwrap_or(443);
        let host = url
            .host_str()
            .ok_or_else(|| DomainError::validation("data_endpoint", "missing host"))?;
        match url.scheme() {
            "https" => {
                let addrs: Vec<std::net::SocketAddr> = tokio::net::lookup_host((host, port))
                    .await
                    .map_err(|error| {
                        DomainError::unavailable(format!(
                            "resolving node data port `{host}`: {error}"
                        ))
                    })?
                    .collect();
                let ca =
                    reqwest::Certificate::from_pem(&self.material.ca_pem).map_err(|error| {
                        DomainError::unavailable(format!("node CA certificate: {error}"))
                    })?;
                let identity =
                    reqwest::Identity::from_pem(&self.material.identity_pem).map_err(|error| {
                        DomainError::unavailable(format!("panel certificate: {error}"))
                    })?;
                let client = reqwest::Client::builder()
                    .add_root_certificate(ca)
                    .identity(identity)
                    .resolve_to_addrs(&address.server_name, &addrs)
                    .build()
                    .map_err(|error| DomainError::unavailable(format!("node client: {error}")))?;
                Ok((client, format!("https://{}:{port}", address.server_name)))
            }
            "http" => Ok((reqwest::Client::new(), format!("http://{host}:{port}"))),
            other => Err(DomainError::validation(
                "data_endpoint",
                format!("unsupported data endpoint scheme `{other}`"),
            )),
        }
    }

    fn tls_connector(&self) -> Result<tokio_rustls::TlsConnector, DomainError> {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let ca_pem = String::from_utf8_lossy(&self.material.ca_pem);
        let identity_pem = String::from_utf8_lossy(&self.material.identity_pem);
        let mut roots = rustls::RootCertStore::empty();
        roots.add_parsable_certificates(certificate_chain(&ca_pem)?);
        let chain = certificate_chain(&identity_pem)?;
        let key = private_key(&identity_pem)?;
        let config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|error| DomainError::unavailable(format!("data port TLS: {error}")))?
            .with_root_certificates(roots)
            .with_client_auth_cert(chain, key)
            .map_err(|error| DomainError::unavailable(format!("data port TLS: {error}")))?;
        Ok(tokio_rustls::TlsConnector::from(Arc::new(config)))
    }
}

fn data_url(address: &NodeAddress) -> Result<Url, DomainError> {
    // The public base URL is what browsers use, possibly through a tunnel or
    // terminator. The panel relay dials the node's data listener itself, so
    // the listen address and its TLS mode decide the relay URL.
    let listen = address
        .data_listen_address
        .as_deref()
        .filter(|listen| !listen.trim().is_empty());
    if let Some(listen) = listen {
        let listen: std::net::SocketAddr =
            listen.parse().map_err(|error: std::net::AddrParseError| {
                DomainError::validation("data_endpoint", error.to_string())
            })?;
        return match address.data_tls_mode {
            // The node's certificate is issued for the name the panel stores,
            // so the dial goes to the node's hostname; the listener binds every
            // interface.
            domain_nodes::DataTlsMode::Certificate { .. } => {
                Url::parse(&format!("https://{}:{}", address.host, listen.port()))
            }
            // A plaintext external-mode listener is only reachable where the
            // panel shares the node's host, so the dial goes to the bound
            // loopback.
            domain_nodes::DataTlsMode::External => {
                Url::parse(&format!("http://{}:{}", listen.ip(), listen.port()))
            }
        }
        .map_err(|error| DomainError::validation("data_endpoint", error.to_string()));
    }
    let public = address.data_base_url.trim();
    if !public.is_empty() {
        return Url::parse(public)
            .map_err(|error| DomainError::validation("data_endpoint", error.to_string()));
    }
    Err(DomainError::unavailable(
        "the node has no data endpoint configured",
    ))
}

async fn relay_console_socket<S>(
    socket: tokio_tungstenite::WebSocketStream<S>,
    session: Arc<Session>,
    mut input: tokio::sync::mpsc::UnboundedReceiver<ConsoleFrame>,
    output: tokio::sync::mpsc::UnboundedSender<ConsoleFrame>,
) -> Result<(), DomainError>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let (mut sender, mut receiver) = socket.split();
    loop {
        tokio::select! {
            frame = input.recv() => match frame {
                Some(ConsoleFrame::Input(bytes)) => {
                    let now_ms = SystemClock.now().as_millisecond();
                    let envelope = session
                        .seal(&new_request_id(), &bytes, now_ms)
                        .map_err(|error| DomainError::unavailable(error.to_string()))?;
                    let text = serde_json::to_string(&envelope)
                        .map_err(|error| DomainError::unavailable(error.to_string()))?;
                    if sender.send(Message::text(text)).await.is_err() {
                        break;
                    }
                }
                Some(ConsoleFrame::Resize { .. } | ConsoleFrame::Output(_)) => {}
                None => break,
            },
            message = receiver.next() => match message {
                Some(Ok(Message::Text(text))) => {
                    let envelope = Envelope::from_json(text.as_str().as_bytes()).map_err(|error| {
                        DomainError::unavailable(error.to_string())
                    })?;
                    let now_ms = SystemClock.now().as_millisecond();
                    let opened = session.open(&envelope, now_ms).map_err(|error| {
                        DomainError::unavailable(error.to_string())
                    })?;
                    if output.send(ConsoleFrame::Output(opened.plaintext)).is_err() {
                        break;
                    }
                }
                Some(Ok(Message::Binary(bytes))) => {
                    let envelope = Envelope::from_json(&bytes).map_err(|error| {
                        DomainError::unavailable(error.to_string())
                    })?;
                    let now_ms = SystemClock.now().as_millisecond();
                    let opened = session.open(&envelope, now_ms).map_err(|error| {
                        DomainError::unavailable(error.to_string())
                    })?;
                    if output.send(ConsoleFrame::Output(opened.plaintext)).is_err() {
                        break;
                    }
                }
                Some(Ok(Message::Close(_))) | None => break,
                Some(Ok(_)) => {}
                Some(Err(error)) => {
                    return Err(DomainError::unavailable(format!(
                        "node data port console: {error}"
                    )));
                }
            },
        }
    }
    Ok(())
}

fn certificate_chain(pem: &str) -> Result<Vec<CertificateDer<'static>>, DomainError> {
    let mut certificates = Vec::new();
    for (label, body) in pem_blocks(pem) {
        if label != "CERTIFICATE" {
            continue;
        }
        let der = base64::engine::general_purpose::STANDARD
            .decode(body.as_bytes())
            .map_err(|error| DomainError::validation("pem", error.to_string()))?;
        certificates.push(CertificateDer::from(der));
    }
    if certificates.is_empty() {
        return Err(DomainError::validation("pem", "no certificate found"));
    }
    Ok(certificates)
}

fn private_key(pem: &str) -> Result<PrivateKeyDer<'static>, DomainError> {
    for (label, body) in pem_blocks(pem) {
        let der = base64::engine::general_purpose::STANDARD
            .decode(body.as_bytes())
            .map_err(|error| DomainError::validation("pem", error.to_string()))?;
        match label.as_str() {
            "PRIVATE KEY" => return Ok(PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(der))),
            "RSA PRIVATE KEY" => return Ok(PrivateKeyDer::Pkcs1(PrivatePkcs1KeyDer::from(der))),
            "EC PRIVATE KEY" => return Ok(PrivateKeyDer::Sec1(PrivateSec1KeyDer::from(der))),
            _ => {}
        }
    }
    Err(DomainError::validation("pem", "no private key found"))
}

fn pem_blocks(pem: &str) -> Vec<(String, String)> {
    let mut blocks = Vec::new();
    let mut current: Option<(String, String)> = None;
    for line in pem.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("-----BEGIN ") {
            let label = rest.trim_end_matches("-----").trim().to_owned();
            current = Some((label, String::new()));
        } else if trimmed.starts_with("-----END ") {
            if let Some((label, body)) = current.take() {
                blocks.push((label, body));
            }
        } else if let Some((_, body)) = current.as_mut() {
            body.push_str(trimmed);
        }
    }
    blocks
}

#[derive(serde::Deserialize)]
struct Uploaded {
    entry: agent_api::FileEntry,
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain_nodes::DataTlsMode;

    fn address(public: &str, listen: Option<&str>, tls: DataTlsMode) -> NodeAddress {
        NodeAddress {
            host: "10.0.0.5".to_owned(),
            port: 7171,
            server_name: "agent".to_owned(),
            data_base_url: public.to_owned(),
            data_listen_address: listen.map(str::to_owned),
            data_tls_mode: tls,
            identity: None,
        }
    }

    #[test]
    fn an_empty_public_url_dials_the_external_listener_over_plaintext() {
        let url = data_url(&address("", Some("127.0.0.1:7172"), DataTlsMode::External))
            .expect("a dialable data url");
        assert_eq!(url.as_str(), "http://127.0.0.1:7172/");
    }

    #[test]
    fn an_empty_public_url_dials_the_node_host_over_tls_in_certificate_mode() {
        let tls = DataTlsMode::Certificate {
            certificate_path: "/etc/leaf/pki/agent.pem".to_owned(),
            key_path: "/etc/leaf/pki/agent-key.pem".to_owned(),
        };
        let url = data_url(&address("", Some("0.0.0.0:7172"), tls)).expect("a dialable data url");
        assert_eq!(url.as_str(), "https://10.0.0.5:7172/");
    }

    #[test]
    fn the_listener_wins_over_the_public_base_url() {
        let url = data_url(&address(
            "https://data.example.com:8443",
            Some("127.0.0.1:7172"),
            DataTlsMode::External,
        ))
        .expect("a dialable data url");
        assert_eq!(url.as_str(), "http://127.0.0.1:7172/");
    }

    #[test]
    fn the_public_base_url_is_the_fallback_without_a_listener() {
        let url = data_url(&address(
            "https://data.example.com:8443",
            None,
            DataTlsMode::External,
        ))
        .expect("a dialable data url");
        assert_eq!(url.as_str(), "https://data.example.com:8443/");
    }

    #[test]
    fn a_node_without_a_data_endpoint_is_unavailable() {
        let error =
            data_url(&address("", None, DataTlsMode::External)).expect_err("no data endpoint");
        assert!(error.to_string().contains("no data endpoint"));
    }
}
