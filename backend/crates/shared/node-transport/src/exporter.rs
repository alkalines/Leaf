use rustls::crypto::SupportedKxGroup;
use rustls::pki_types::CertificateDer;
use rustls::{ConnectionCommon, NamedGroup, SideData};
use sha2::{Digest, Sha256};
use tokio::net::TcpStream;
use x509_parser::certificate::X509Certificate;
use x509_parser::extensions::GeneralName;

use crate::TransportError;

/// The authenticated peer: the leaf certificate's name and SHA-256 fingerprint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerIdentity {
    /// Common name of the leaf certificate, or its first DNS subject
    /// alternative name when the common name is absent.
    pub name: String,
    /// Lowercase hex SHA-256 of the leaf certificate's DER encoding.
    pub fingerprint_sha256: String,
}

/// Per-connection TLS facts that bind the body envelope to the handshake.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExporterBinding {
    /// 32 bytes exported under [`crate::EXPORTER_LABEL`].
    pub bytes: [u8; 32],
    /// The authenticated peer.
    pub peer: PeerIdentity,
    /// The negotiated key-exchange group, always [`crate::REQUIRED_GROUP`].
    pub negotiated_group: String,
}

/// Read the exporter binding from an accepted server-side TLS stream.
///
/// # Errors
///
/// Returns [`TransportError::HandshakeIncomplete`] before the handshake
/// completes, [`TransportError::UnexpectedGroup`] when the negotiated group is
/// not the required hybrid group, [`TransportError::MissingPeerCertificate`]
/// when the client presented none, and [`TransportError::PeerIdentity`] when
/// the certificate has no readable name.
pub fn server_exporter(
    stream: &tokio_rustls::server::TlsStream<TcpStream>,
) -> Result<ExporterBinding, TransportError> {
    let (_, connection) = stream.get_ref();
    exporter_binding(connection)
}

/// Read the exporter binding from a connected client-side TLS stream.
///
/// # Errors
///
/// Returns [`TransportError::HandshakeIncomplete`] before the handshake
/// completes, [`TransportError::UnexpectedGroup`] when the negotiated group is
/// not the required hybrid group, [`TransportError::MissingPeerCertificate`]
/// when the server presented none, and [`TransportError::PeerIdentity`] when
/// the certificate has no readable name.
pub fn client_exporter(
    stream: &tokio_rustls::client::TlsStream<TcpStream>,
) -> Result<ExporterBinding, TransportError> {
    let (_, connection) = stream.get_ref();
    exporter_binding(connection)
}

fn exporter_binding<T: SideData>(
    connection: &ConnectionCommon<T>,
) -> Result<ExporterBinding, TransportError> {
    if connection.is_handshaking() {
        return Err(TransportError::HandshakeIncomplete);
    }
    let group = connection
        .negotiated_key_exchange_group()
        .ok_or(TransportError::HandshakeIncomplete)?;
    let negotiated_group = group_name(group);
    if group.name() != NamedGroup::X25519MLKEM768 {
        return Err(TransportError::UnexpectedGroup {
            negotiated: negotiated_group,
        });
    }
    let leaf = connection
        .peer_certificates()
        .and_then(|certs| certs.first())
        .ok_or(TransportError::MissingPeerCertificate)?;
    let peer = peer_identity(leaf)?;
    let mut bytes = [0u8; 32];
    connection.export_keying_material(&mut bytes[..], crate::EXPORTER_LABEL, None)?;
    Ok(ExporterBinding {
        bytes,
        peer,
        negotiated_group,
    })
}

fn group_name(group: &'static dyn SupportedKxGroup) -> String {
    group.name().as_str().unwrap_or("unknown").to_owned()
}

fn peer_identity(leaf: &CertificateDer<'_>) -> Result<PeerIdentity, TransportError> {
    let (_, certificate) = x509_parser::parse_x509_certificate(leaf.as_ref()).map_err(|error| {
        TransportError::PeerIdentity {
            reason: error.to_string(),
        }
    })?;
    let name = certificate_name(&certificate)?;
    let fingerprint_sha256 = hex::encode(Sha256::digest(leaf.as_ref()));
    Ok(PeerIdentity {
        name,
        fingerprint_sha256,
    })
}

fn certificate_name(certificate: &X509Certificate<'_>) -> Result<String, TransportError> {
    if let Some(common_name) = certificate
        .subject()
        .iter_common_name()
        .next()
        .and_then(|name| name.as_str().ok())
    {
        return Ok(common_name.to_owned());
    }
    let alternative_names =
        certificate
            .subject_alternative_name()
            .map_err(|error| TransportError::PeerIdentity {
                reason: error.to_string(),
            })?;
    let dns_name = alternative_names.and_then(|extension| {
        extension
            .value
            .general_names
            .iter()
            .find_map(|name| match name {
                GeneralName::DNSName(dns) => Some((*dns).to_owned()),
                _ => None,
            })
    });
    dns_name.ok_or_else(|| TransportError::PeerIdentity {
        reason: "the certificate has no common name or DNS subject alternative name".to_owned(),
    })
}
