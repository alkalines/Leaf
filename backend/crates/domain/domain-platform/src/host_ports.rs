//! Ports for panel operations: host information, updates, certificates, and
//! database maintenance.

#[cfg(feature = "fakes")]
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// What the panel reports about the host it runs on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostInfo {
    /// Operating system name and version.
    pub os: String,
    /// CPU model.
    pub cpu_model: String,
    /// Logical CPU count.
    pub cpu_count: u32,
    /// Total memory in megabytes.
    pub memory_total_mb: u64,
    /// Total disk space in gigabytes.
    pub disk_total_gb: u64,
    /// Panel version.
    pub panel_version: String,
    /// Agent version reported by the nodes.
    pub agent_version: String,
    /// Node software version.
    pub node_version: String,
    /// Panel services and their state.
    pub services: Vec<ServiceState>,
}

/// One panel service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceState {
    /// Service name.
    pub name: String,
    /// Whether the service is active.
    pub active: bool,
}

/// An available update package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateManifest {
    /// The target version.
    pub version: String,
    /// HMAC signature over version and payload, hex encoded.
    pub signature: String,
    /// The package bytes.
    pub payload: Vec<u8>,
}

impl UpdateManifest {
    /// Sign an update package with `key`, producing its hex HMAC-SHA256.
    #[must_use]
    pub fn sign(version: String, payload: Vec<u8>, key: &str) -> Self {
        let signature = compute_signature(&version, &payload, key);
        Self {
            version,
            signature,
            payload,
        }
    }

    /// Verify the package signature against `key`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the signature does not match.
    pub fn verify(&self, key: &str) -> Result<(), DomainError> {
        let expected = compute_signature(&self.version, &self.payload, key);
        if constant_time_eq(&expected, &self.signature) {
            Ok(())
        } else {
            Err(DomainError::validation(
                "signature",
                "the update package signature does not verify",
            ))
        }
    }
}

fn compute_signature(version: &str, payload: &[u8], key: &str) -> String {
    use hmac::{Hmac, KeyInit, Mac};
    use sha2::Sha256;

    let mut mac =
        Hmac::<Sha256>::new_from_slice(key.as_bytes()).expect("HMAC accepts keys of any length");
    mac.update(version.as_bytes());
    mac.update(b"\n");
    mac.update(payload);
    hex::encode(mac.finalize().into_bytes())
}

fn constant_time_eq(left: &str, right: &str) -> bool {
    let left = left.as_bytes();
    let right = right.as_bytes();
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}

/// A certificate issued for the panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssuedCertificate {
    /// Certificate PEM.
    pub certificate_pem: String,
    /// Private key PEM, before encryption.
    pub private_key_pem: String,
    /// Issuer name.
    pub issuer: String,
    /// Expiry instant.
    pub expires_at: jiff::Timestamp,
    /// Whether the certificate was self-signed.
    pub self_signed: bool,
}

/// The panel host adapter: information, services, and versions.
pub trait PanelHost: Send + Sync {
    /// Read the host information.
    ///
    /// # Errors
    ///
    /// Returns the adapter's failure.
    fn info(&self) -> Result<HostInfo, DomainError>;

    /// Restart the panel services.
    ///
    /// # Errors
    ///
    /// Returns the adapter's failure.
    fn restart_services(&self) -> Result<Vec<ServiceState>, DomainError>;

    /// Install an update package and make the panel pick it up.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the host cannot apply updates,
    /// or the adapter's failure.
    fn apply_update(&self, _version: &str, _payload: &[u8]) -> Result<(), DomainError> {
        Err(DomainError::unsupported("apply update"))
    }

    /// Restart the panel services after the response has been sent, detached
    /// from the request that triggered it.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unsupported`] when the host cannot schedule a
    /// restart, or the adapter's failure.
    fn schedule_restart(&self) -> Result<(), DomainError> {
        Err(DomainError::unsupported("schedule restart"))
    }
}

/// The update source: where new package manifests come from.
#[async_trait]
pub trait UpdateSource: Send + Sync {
    /// Check for an available update.
    ///
    /// # Errors
    ///
    /// Returns the adapter's failure.
    async fn latest(&self) -> Result<Option<UpdateManifest>, DomainError>;
}

/// Issues SSL certificates for the panel.
#[async_trait]
pub trait CertificateIssuer: Send + Sync {
    /// Issue a self-signed certificate.
    ///
    /// # Errors
    ///
    /// Returns the adapter's failure.
    async fn issue_self_signed(&self, domain: &str) -> Result<IssuedCertificate, DomainError>;

    /// Issue a Let's Encrypt certificate.
    ///
    /// # Errors
    ///
    /// Returns the adapter's failure.
    async fn issue_lets_encrypt(&self, domain: &str) -> Result<IssuedCertificate, DomainError>;
}

/// Panel database maintenance.
#[async_trait]
pub trait DatabaseMaintenance: Send + Sync {
    /// Dump the panel database.
    ///
    /// # Errors
    ///
    /// Returns the adapter's failure.
    async fn backup(&self) -> Result<Vec<u8>, DomainError>;

    /// Restore the panel database from a dump.
    ///
    /// # Errors
    ///
    /// Returns the adapter's failure.
    async fn restore(&self, backup: &[u8]) -> Result<(), DomainError>;

    /// Repair the panel database.
    ///
    /// # Errors
    ///
    /// Returns the adapter's failure.
    async fn repair(&self) -> Result<String, DomainError>;
}

/// In-memory host adapter for tests.
#[cfg(feature = "fakes")]
#[derive(Debug)]
pub struct FakePanelHost {
    info: Mutex<HostInfo>,
    applied: Mutex<Option<(String, Vec<u8>)>>,
    restart_scheduled: Mutex<bool>,
}

#[cfg(feature = "fakes")]
impl Default for FakePanelHost {
    fn default() -> Self {
        Self {
            applied: Mutex::new(None),
            restart_scheduled: Mutex::new(false),
            info: Mutex::new(HostInfo {
                os: "Linux 6.8".to_owned(),
                cpu_model: "Fake CPU".to_owned(),
                cpu_count: 4,
                memory_total_mb: 8192,
                disk_total_gb: 100,
                panel_version: env!("CARGO_PKG_VERSION").to_owned(),
                agent_version: "0.1.0".to_owned(),
                node_version: "0.1.0".to_owned(),
                services: vec![ServiceState {
                    name: "leaf-api".to_owned(),
                    active: true,
                }],
            }),
        }
    }
}

#[cfg(feature = "fakes")]
impl FakePanelHost {
    fn lock(&self) -> MutexGuard<'_, HostInfo> {
        self.info.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The last update package the host was asked to apply.
    #[must_use]
    pub fn applied(&self) -> Option<(String, Vec<u8>)> {
        self.applied
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Whether the host was asked to schedule a restart.
    #[must_use]
    pub fn restart_scheduled(&self) -> bool {
        *self
            .restart_scheduled
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(feature = "fakes")]
impl PanelHost for FakePanelHost {
    fn info(&self) -> Result<HostInfo, DomainError> {
        Ok(self.lock().clone())
    }

    fn restart_services(&self) -> Result<Vec<ServiceState>, DomainError> {
        Ok(self.lock().services.clone())
    }

    fn apply_update(&self, version: &str, payload: &[u8]) -> Result<(), DomainError> {
        *self.applied.lock().unwrap_or_else(PoisonError::into_inner) =
            Some((version.to_owned(), payload.to_vec()));
        Ok(())
    }

    fn schedule_restart(&self) -> Result<(), DomainError> {
        *self
            .restart_scheduled
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = true;
        Ok(())
    }
}

/// In-memory update source for tests.
#[cfg(feature = "fakes")]
#[derive(Debug, Default)]
pub struct FakeUpdateSource {
    manifest: Mutex<Option<UpdateManifest>>,
}

#[cfg(feature = "fakes")]
impl FakeUpdateSource {
    /// Publish a manifest.
    pub fn set(&self, manifest: Option<UpdateManifest>) {
        *self.manifest.lock().unwrap_or_else(PoisonError::into_inner) = manifest;
    }
}

#[cfg(feature = "fakes")]
#[async_trait]
impl UpdateSource for FakeUpdateSource {
    async fn latest(&self) -> Result<Option<UpdateManifest>, DomainError> {
        Ok(self
            .manifest
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }
}

/// In-memory certificate issuer for tests.
#[cfg(feature = "fakes")]
#[derive(Debug, Default)]
pub struct FakeCertificateIssuer;

#[cfg(feature = "fakes")]
#[async_trait]
impl CertificateIssuer for FakeCertificateIssuer {
    async fn issue_self_signed(&self, domain: &str) -> Result<IssuedCertificate, DomainError> {
        Ok(IssuedCertificate {
            certificate_pem: format!(
                "-----BEGIN CERTIFICATE-----\n{domain}\n-----END CERTIFICATE-----"
            ),
            private_key_pem: format!(
                "-----BEGIN PRIVATE KEY-----\n{domain}\n-----END PRIVATE KEY-----"
            ),
            issuer: "self-signed".to_owned(),
            expires_at: jiff::Timestamp::now() + jiff::SignedDuration::from_hours(24 * 365),
            self_signed: true,
        })
    }

    async fn issue_lets_encrypt(&self, domain: &str) -> Result<IssuedCertificate, DomainError> {
        Ok(IssuedCertificate {
            certificate_pem: format!(
                "-----BEGIN CERTIFICATE-----\n{domain}\n-----END CERTIFICATE-----"
            ),
            private_key_pem: format!(
                "-----BEGIN PRIVATE KEY-----\n{domain}\n-----END PRIVATE KEY-----"
            ),
            issuer: "Let's Encrypt".to_owned(),
            expires_at: jiff::Timestamp::now() + jiff::SignedDuration::from_hours(24 * 90),
            self_signed: false,
        })
    }
}

/// In-memory database maintenance adapter for tests.
#[cfg(feature = "fakes")]
#[derive(Debug, Default)]
pub struct FakeDatabaseMaintenance {
    backup: Mutex<Vec<u8>>,
    restored: Mutex<Option<Vec<u8>>>,
}

#[cfg(feature = "fakes")]
impl FakeDatabaseMaintenance {
    /// The bytes passed to the last restore.
    #[must_use]
    pub fn restored(&self) -> Option<Vec<u8>> {
        self.restored
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
    /// Seed the bytes the next backup returns.
    pub fn set_backup(&self, bytes: Vec<u8>) {
        *self.backup.lock().unwrap_or_else(PoisonError::into_inner) = bytes;
    }
}

#[cfg(feature = "fakes")]
#[async_trait]
impl DatabaseMaintenance for FakeDatabaseMaintenance {
    async fn backup(&self) -> Result<Vec<u8>, DomainError> {
        Ok(self
            .backup
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }

    async fn restore(&self, backup: &[u8]) -> Result<(), DomainError> {
        *self.restored.lock().unwrap_or_else(PoisonError::into_inner) = Some(backup.to_vec());
        Ok(())
    }

    async fn repair(&self) -> Result<String, DomainError> {
        Ok("repair completed".to_owned())
    }
}

/// A shared fake host adapter.
#[cfg(feature = "fakes")]
#[must_use]
pub fn fake_panel_host() -> Arc<dyn PanelHost> {
    Arc::new(FakePanelHost::default())
}
