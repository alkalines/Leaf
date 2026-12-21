use std::sync::Arc;

use rustls::crypto::{CryptoProvider, aws_lc_rs};
use rustls::pki_types::ServerName;
use rustls::server::WebPkiClientVerifier;
use rustls::{ClientConfig, ProtocolVersion, RootCertStore, ServerConfig};

use crate::TransportError;
use crate::material::TlsMaterial;

/// The provider restricted to the transport profile: TLS 1.3 cipher suites and
/// only the hybrid `X25519MLKEM768` key-exchange group.
fn profile_provider() -> Arc<CryptoProvider> {
    let mut provider = aws_lc_rs::default_provider();
    provider
        .cipher_suites
        .retain(|suite| suite.version().version == ProtocolVersion::TLSv1_3);
    provider.kx_groups = vec![aws_lc_rs::kx_group::X25519MLKEM768];
    Arc::new(provider)
}

fn root_store(material: &TlsMaterial) -> Result<RootCertStore, TransportError> {
    let mut roots = RootCertStore::empty();
    for cert in material.ca_certs() {
        roots.add(cert.clone())?;
    }
    Ok(roots)
}

/// Build the server configuration: TLS 1.3 only, `X25519MLKEM768` only,
/// mandatory client certificates from the material's CA, ALPN `h2`, no 0-RTT,
/// no half-RTT data, and no session tickets.
///
/// # Errors
///
/// Returns [`TransportError::Tls`] or [`TransportError::ClientVerifier`] when
/// the material cannot form a valid configuration.
pub fn server_config(material: &TlsMaterial) -> Result<Arc<ServerConfig>, TransportError> {
    let provider = profile_provider();
    let verifier = WebPkiClientVerifier::builder_with_provider(
        Arc::new(root_store(material)?),
        Arc::clone(&provider),
    )
    .build()?;
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_client_cert_verifier(verifier)
        .with_single_cert(material.cert_chain(), material.key())?;
    config.alpn_protocols = vec![b"h2".to_vec()];
    config.max_early_data_size = 0;
    config.send_half_rtt_data = false;
    config.send_tls13_tickets = 0;
    Ok(Arc::new(config))
}

/// Build the client configuration for `server_name`: TLS 1.3 only,
/// `X25519MLKEM768` only, the material's client certificate, ALPN `h2`, no
/// early data, and no session resumption.
///
/// `server_name` is validated here and must be the same name passed to
/// [`crate::connect`] or [`crate::connect_channel`] when dialing.
///
/// # Errors
///
/// Returns [`TransportError::ServerName`] when `server_name` is not a DNS name
/// or IP address, and [`TransportError::Tls`] when the material cannot form a
/// valid configuration.
pub fn client_config(
    material: &TlsMaterial,
    server_name: &str,
) -> Result<Arc<ClientConfig>, TransportError> {
    let _: ServerName<'static> =
        server_name
            .to_owned()
            .try_into()
            .map_err(|_| TransportError::ServerName {
                name: server_name.to_owned(),
            })?;
    let provider = profile_provider();
    let mut config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_root_certificates(root_store(material)?)
        .with_client_auth_cert(material.cert_chain(), material.key())?;
    config.alpn_protocols = vec![b"h2".to_vec()];
    config.resumption = rustls::client::Resumption::disabled();
    config.enable_early_data = false;
    Ok(Arc::new(config))
}
