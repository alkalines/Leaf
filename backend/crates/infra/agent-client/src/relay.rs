//! Panel relay to a node's data port over the panel's client certificate.
//!
//! Console and signed file routes use this path when the browser cannot reach
//! the node's direct data URL. The node accepts the panel certificate as an
//! alternative to a browser ticket.

use std::sync::Arc;

use base64::Engine as _;
use domain_nodes::gateway::{ConsoleFrame, FileEntry};
use futures::{SinkExt, StreamExt};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use rustls::pki_types::{
    CertificateDer, PrivateKeyDer, PrivatePkcs1KeyDer, PrivatePkcs8KeyDer, PrivateSec1KeyDer,
    ServerName,
};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use url::Url;

use crate::{AgentPool, NodeAddress};

impl AgentPool {
    /// Relay a console session to the node's data port over the panel
    /// certificate.
    pub(crate) async fn open_console_relay(
        &self,
        node: NodeId,
        provider_id: &str,
        input: tokio::sync::mpsc::UnboundedReceiver<ConsoleFrame>,
        output: tokio::sync::mpsc::UnboundedSender<ConsoleFrame>,
    ) -> Result<(), DomainError> {
        let address = self.address(node).await?;
        let url = data_url(&address)?;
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
                let target = format!("wss://{}:{port}{path}", address.server_name);
                let (socket, _) = tokio_tungstenite::client_async(target, stream)
                    .await
                    .map_err(|error| {
                        DomainError::unavailable(format!("node data port console: {error}"))
                    })?;
                relay_console_socket(socket, input, output).await
            }
            "http" => {
                let tcp = TcpStream::connect((host, port)).await.map_err(|error| {
                    DomainError::unavailable(format!("node data port: {error}"))
                })?;
                let target = format!("ws://{host}:{port}{path}");
                let (socket, _) =
                    tokio_tungstenite::client_async(target, tcp)
                        .await
                        .map_err(|error| {
                            DomainError::unavailable(format!("node data port console: {error}"))
                        })?;
                relay_console_socket(socket, input, output).await
            }
            other => Err(DomainError::validation(
                "data_endpoint",
                format!("unsupported data endpoint scheme `{other}`"),
            )),
        }
    }

    /// Relay a file download through the node's data port with the panel
    /// certificate.
    pub(crate) async fn relay_download_file(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
    ) -> Result<Vec<u8>, DomainError> {
        let (client, base) = self.data_http_client(node).await?;
        let mut url = Url::parse(&format!("{base}/v1/files/{provider_id}/download"))
            .map_err(|error| DomainError::validation("data_endpoint", error.to_string()))?;
        url.query_pairs_mut().append_pair("path", path);
        let response = client
            .get(url)
            .send()
            .await
            .map_err(|error| DomainError::unavailable(format!("node data port: {error}")))?;
        if !response.status().is_success() {
            return Err(DomainError::unavailable(format!(
                "node data port answered HTTP {}",
                response.status()
            )));
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|error| DomainError::unavailable(format!("node data port body: {error}")))?;
        Ok(bytes.to_vec())
    }

    /// Relay a file upload through the node's data port with the panel
    /// certificate.
    pub(crate) async fn relay_upload_file(
        &self,
        node: NodeId,
        provider_id: &str,
        path: &str,
        content: &[u8],
    ) -> Result<FileEntry, DomainError> {
        let (client, base) = self.data_http_client(node).await?;
        let mut url = Url::parse(&format!("{base}/v1/files/{provider_id}/upload"))
            .map_err(|error| DomainError::validation("data_endpoint", error.to_string()))?;
        url.query_pairs_mut().append_pair("path", path);
        let response = client
            .post(url)
            .body(content.to_vec())
            .send()
            .await
            .map_err(|error| DomainError::unavailable(format!("node data port: {error}")))?;
        if !response.status().is_success() {
            return Err(DomainError::unavailable(format!(
                "node data port answered HTTP {}",
                response.status()
            )));
        }

        let uploaded: Uploaded = response
            .json()
            .await
            .map_err(|error| DomainError::unavailable(format!("node data port answer: {error}")))?;
        Ok(crate::parity::file_entry_from_api(uploaded.entry))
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
    let raw = address.data_base_url.trim();
    if raw.is_empty() {
        return Err(DomainError::unavailable(
            "the node has no data endpoint configured",
        ));
    }
    Url::parse(raw).map_err(|error| DomainError::validation("data_endpoint", error.to_string()))
}

async fn relay_console_socket<S>(
    socket: tokio_tungstenite::WebSocketStream<S>,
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
                    if sender.send(Message::Binary(bytes.into())).await.is_err() {
                        break;
                    }
                }
                Some(ConsoleFrame::Resize { .. } | ConsoleFrame::Output(_)) => {}
                None => break,
            },
            message = receiver.next() => match message {
                Some(Ok(Message::Binary(bytes))) => {
                    if output.send(ConsoleFrame::Output(bytes.to_vec())).is_err() {
                        break;
                    }
                }
                Some(Ok(Message::Text(text))) => {
                    if output.send(ConsoleFrame::Output(text.as_bytes().to_vec())).is_err() {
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
