//! The node's authenticated VNC endpoint.
//!
//! VNC and SFTP bytes never traverse the panel. The node exposes a TLS
//! WebSocket endpoint that requires a panel-issued `tunnel.vnc` capability,
//! verifies it with public material only, asks the panel to confirm the
//! session, then bridges RFB bytes to the VM's loopback QEMU VNC socket.
//! QEMU VNC, RFB, and QMP stay loopback-only.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use agent_core::NodeGrantAuthority;
use agent_core::direct_session::{
    DirectSessionCloseReason, DirectSessionGate, DirectSessionLimits, SessionConsultant,
    SessionControlHub,
};
use anyhow::Context;
use futures::{SinkExt, StreamExt};
use leaf_config::AgentConfig;
use leaf_kernel::clock::SystemClock;
use leaf_kernel::grants::{GrantInstance, GrantPublicKey};
use node_protocol::tunnel::TunnelKind;
use rustls::ServerConfig;
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};

/// Build the direct-session gate used by the VNC endpoint.
///
/// # Errors
///
/// Returns an error when the node id is blank or the public grant key is not a
/// valid Ed25519 key.
pub fn build_gate(
    node_id: &str,
    grant_key: GrantPublicKey,
    hub: Arc<SessionControlHub>,
    limits: DirectSessionLimits,
) -> anyhow::Result<Arc<DirectSessionGate>> {
    let authority = Arc::new(
        NodeGrantAuthority::for_node(grant_key, node_id)
            .map_err(|error| anyhow::anyhow!(error))
            .context("building the node grant authority")?,
    );
    Ok(Arc::new(DirectSessionGate::new(
        authority,
        hub as Arc<dyn SessionConsultant>,
        Arc::new(SystemClock),
        limits,
    )))
}

/// Load a TLS server configuration for the browser-facing VNC endpoint.
///
/// The endpoint authenticates each connection with a panel-issued capability,
/// not a client certificate, so the node certificate is presented without
/// requesting a client certificate.
///
/// # Errors
///
/// Returns an error when the node certificate or key is missing, malformed, or
/// cannot form a TLS configuration.
pub fn server_config(pki_dir: &Path, node_id: &str) -> anyhow::Result<Arc<ServerConfig>> {
    let cert_path = pki_dir.join(format!("{node_id}.pem"));
    let key_path = pki_dir.join(format!("{node_id}-key.pem"));
    let cert_file = File::open(&cert_path)
        .with_context(|| format!("opening the node certificate {}", cert_path.display()))?;
    let certs = rustls_pemfile::certs(&mut BufReader::new(cert_file))
        .collect::<Result<Vec<_>, _>>()
        .with_context(|| format!("parsing the node certificate {}", cert_path.display()))?;
    let key_file = File::open(&key_path)
        .with_context(|| format!("opening the node key {}", key_path.display()))?;
    let key = rustls_pemfile::private_key(&mut BufReader::new(key_file))
        .with_context(|| format!("parsing the node key {}", key_path.display()))?
        .ok_or_else(|| anyhow::anyhow!("the node key {} has no private key", key_path.display()))?;
    let provider = rustls::crypto::aws_lc_rs::default_provider();
    let config = ServerConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .context("building the VNC endpoint TLS profile")?
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .context("building the VNC endpoint certificate")?;
    Ok(Arc::new(config))
}

/// Serve the node's authenticated VNC endpoint until the listener fails.
///
/// # Errors
///
/// Returns an error when the bind address is invalid or the listener cannot be
/// bound. Per-connection failures are logged and do not stop the listener.
pub async fn serve(
    config: &AgentConfig,
    tls: Arc<ServerConfig>,
    gate: Arc<DirectSessionGate>,
    hub: Arc<SessionControlHub>,
) -> anyhow::Result<()> {
    let listener = TcpListener::bind(&config.vnc_bind)
        .await
        .with_context(|| format!("binding the VNC endpoint at {}", config.vnc_bind))?;
    let acceptor = TlsAcceptor::from(tls);
    let resolver = TargetResolver {
        provider: config.provider.clone(),
    };
    loop {
        let (tcp, peer) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(error) => {
                tracing::warn!(%error, "accepting a VNC endpoint connection failed");
                continue;
            }
        };
        let acceptor = acceptor.clone();
        let gate = Arc::clone(&gate);
        let hub = Arc::clone(&hub);
        let resolver = resolver.clone();
        tokio::spawn(async move {
            if let Err(error) = handle_connection(tcp, acceptor, gate, hub, resolver).await {
                tracing::debug!(%peer, %error, "a VNC endpoint connection ended");
            }
        });
    }
}

#[derive(Clone)]
struct TargetResolver {
    provider: String,
}

impl TargetResolver {
    fn target(&self, instance: &GrantInstance) -> String {
        if let Ok(explicit) = std::env::var("AGENT_VNC_TARGET")
            && !explicit.trim().is_empty()
        {
            return explicit;
        }
        if self.provider == "real" {
            #[cfg(unix)]
            {
                let name = format!("leaf-{}", instance.id());
                let ports = provider_incus::vnc_ports(&name);
                return format!("ws://127.0.0.1:{}/", ports.websocket);
            }
        }
        "ws://127.0.0.1:5900/".to_owned()
    }
}

async fn handle_connection(
    tcp: tokio::net::TcpStream,
    acceptor: TlsAcceptor,
    gate: Arc<DirectSessionGate>,
    hub: Arc<SessionControlHub>,
    resolver: TargetResolver,
) -> anyhow::Result<()> {
    let tls = acceptor.accept(tcp).await.context("TLS handshake")?;
    let mut capability: Option<String> = None;
    let mut socket =
        tokio_tungstenite::accept_hdr_async(tls, |request: &Request, response: Response| {
            capability = query_param(request.uri().query(), "capability");
            Ok(response)
        })
        .await
        .context("WebSocket handshake")?;
    let Some(capability) = capability else {
        let _ = socket.close(None).await;
        return Ok(());
    };
    let permit = match gate.open(TunnelKind::Vnc, &capability, None, None).await {
        Ok(permit) => permit,
        Err(error) => {
            tracing::info!(%error, "refusing a VNC endpoint connection");
            let _ = socket.close(None).await;
            return Ok(());
        }
    };
    let target_url = resolver.target(permit.instance());
    let target = match tokio_tungstenite::connect_async(&target_url).await {
        Ok((target, _)) => target,
        Err(error) => {
            tracing::warn!(%error, %target_url, "the local VNC attachment is unavailable");
            permit.close(DirectSessionCloseReason::Refused);
            let _ = socket.close(None).await;
            return Ok(());
        }
    };
    relay(socket, target, permit, gate, hub).await;
    Ok(())
}

async fn relay(
    browser: tokio_tungstenite::WebSocketStream<
        tokio_rustls::server::TlsStream<tokio::net::TcpStream>,
    >,
    target: tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    permit: agent_core::DirectSessionPermit,
    gate: Arc<DirectSessionGate>,
    hub: Arc<SessionControlHub>,
) {
    let (mut browser_sink, mut browser_stream) = browser.split();
    let (mut target_sink, mut target_stream) = target.split();
    let mut revocations = hub.subscribe_revocations();
    let mut cancellation = permit.cancellation();
    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    let reason = loop {
        if let Some(reason) = permit.check_limits() {
            break reason;
        }
        if permit.is_cancelled() {
            break DirectSessionCloseReason::Revoked;
        }
        tokio::select! {
            biased;
            changed = cancellation.changed() => {
                if changed.is_ok() && *cancellation.borrow() {
                    break DirectSessionCloseReason::Revoked;
                }
            }
            payload = revocations.recv() => {
                if let Ok(payload) = payload {
                    let _ = gate.revoke_payload(&payload);
                }
            }
            _ = ticker.tick() => {}
            message = browser_stream.next() => match message {
                Some(Ok(Message::Binary(bytes))) => {
                    let len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
                    if target_sink.send(Message::Binary(bytes)).await.is_err() {
                        break DirectSessionCloseReason::Completed;
                    }
                    permit.record_bytes(len, 0);
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => {
                    break DirectSessionCloseReason::ClientClosed;
                }
                Some(Ok(_)) => {}
            },
            message = target_stream.next() => match message {
                Some(Ok(Message::Binary(bytes))) => {
                    let len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
                    if browser_sink.send(Message::Binary(bytes)).await.is_err() {
                        break DirectSessionCloseReason::ClientClosed;
                    }
                    permit.record_bytes(0, len);
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => {
                    break DirectSessionCloseReason::Completed;
                }
                Some(Ok(_)) => {}
            },
        }
    };
    let _ = browser_sink.close().await;
    let _ = target_sink.close().await;
    permit.close(reason);
}

fn query_param(query: Option<&str>, name: &str) -> Option<String> {
    let query = query?;
    for pair in query.split('&') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        if key == name && !value.is_empty() {
            return Some(value.to_owned());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_parameter_extracts_the_capability() {
        assert_eq!(
            query_param(Some("foo=1&capability=abc.def.ghi"), "capability"),
            Some("abc.def.ghi".to_owned())
        );
        assert_eq!(query_param(Some("capability="), "capability"), None);
        assert_eq!(query_param(None, "capability"), None);
    }
}
