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
    /// SHA-256 hex digest of the package bytes.
    pub checksum: String,
    /// HMAC signature over version and payload, hex encoded.
    pub signature: String,
    /// The package bytes.
    pub payload: Vec<u8>,
}

impl UpdateManifest {
    /// Sign an update package with `key`, producing its hex HMAC-SHA256 and
    /// SHA-256 checksum.
    #[must_use]
    pub fn sign(version: String, payload: Vec<u8>, key: &str) -> Self {
        let checksum = crate::updater::sha256_hex(&payload);
        let signature = compute_signature(&version, &payload, key);
        Self {
            version,
            checksum,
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

    /// Verify the package bytes against the manifest checksum.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the checksum does not match.
    pub fn verify_checksum(&self) -> Result<(), DomainError> {
        let expected = crate::updater::sha256_hex(&self.payload);
        if constant_time_eq(&expected, &self.checksum) {
            Ok(())
        } else {
            Err(DomainError::validation(
                "checksum",
                "the update archive checksum does not match",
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

/// The host resources an update preflight needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateReadiness {
    /// Whether the tools the update flow invokes are installed.
    pub tools_available: bool,
    /// Free disk space in gigabytes on the update volume.
    pub free_disk_gb: u64,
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

    /// The tools and free disk space the update preflight checks.
    ///
    /// # Errors
    ///
    /// Returns the adapter's failure.
    fn update_readiness(&self) -> Result<UpdateReadiness, DomainError>;

    /// Install the release's dependencies before replacement.
    ///
    /// # Errors
    ///
    /// Returns the adapter's failure.
    fn install_dependencies(&self, version: &str) -> Result<(), DomainError>;

    /// Enabled extensions whose declared compatibility excludes `target_version`.
    ///
    /// # Errors
    ///
    /// Returns the adapter's failure.
    fn incompatible_enabled_extensions(
        &self,
        target_version: &str,
    ) -> Result<Vec<String>, DomainError>;

    /// Persist the database backup taken before replacement.
    ///
    /// # Errors
    ///
    /// Returns the adapter's failure.
    fn store_update_backup(&self, version: &str, backup: &[u8]) -> Result<(), DomainError>;

    /// Restore the previous version after a failed update.
    ///
    /// # Errors
    ///
    /// Returns the adapter's failure.
    fn rollback(&self, version: &str) -> Result<(), DomainError>;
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

    /// Whether the database backup tool is installed on this host.
    fn backup_tool_available(&self) -> bool;

    /// Apply the panel database migrations.
    ///
    /// # Errors
    ///
    /// Returns the adapter's failure.
    async fn migrate(&self) -> Result<(), DomainError>;
}

/// In-memory host adapter for tests.
#[cfg(feature = "fakes")]
#[derive(Debug)]
pub struct FakePanelHost {
    info: Mutex<HostInfo>,
    applied: Mutex<Option<(String, Vec<u8>)>>,
    restart_scheduled: Mutex<bool>,
    readiness: Mutex<UpdateReadiness>,
    installed_dependencies: Mutex<Vec<String>>,
    incompatible_extensions: Mutex<Vec<(String, String)>>,
    backups: Mutex<Vec<(String, Vec<u8>)>>,
    rolled_back: Mutex<Vec<String>>,
    fail_dependencies: Mutex<bool>,
    fail_apply: Mutex<bool>,
    fail_rollback: Mutex<bool>,
}

#[cfg(feature = "fakes")]
impl Default for FakePanelHost {
    fn default() -> Self {
        Self {
            applied: Mutex::new(None),
            restart_scheduled: Mutex::new(false),
            readiness: Mutex::new(UpdateReadiness {
                tools_available: true,
                free_disk_gb: 100,
            }),
            installed_dependencies: Mutex::new(Vec::new()),
            incompatible_extensions: Mutex::new(Vec::new()),
            backups: Mutex::new(Vec::new()),
            rolled_back: Mutex::new(Vec::new()),
            fail_dependencies: Mutex::new(false),
            fail_apply: Mutex::new(false),
            fail_rollback: Mutex::new(false),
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

    /// Configure the tools and free disk space the preflight sees.
    pub fn set_update_readiness(&self, tools_available: bool, free_disk_gb: u64) {
        *self
            .readiness
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = UpdateReadiness {
            tools_available,
            free_disk_gb,
        };
    }

    /// Declare an enabled extension incompatible with a target version.
    pub fn mark_extension_incompatible(&self, extension: &str, target_version: &str) {
        self.incompatible_extensions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((extension.to_owned(), target_version.to_owned()));
    }

    /// Make dependency installation fail.
    pub fn set_fail_install_dependencies(&self, fail: bool) {
        *self
            .fail_dependencies
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = fail;
    }

    /// Make the replacement handoff fail.
    pub fn set_fail_apply(&self, fail: bool) {
        *self
            .fail_apply
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = fail;
    }

    /// Make rollback fail.
    pub fn set_fail_rollback(&self, fail: bool) {
        *self
            .fail_rollback
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = fail;
    }

    /// The versions whose dependencies the host installed.
    #[must_use]
    pub fn installed_dependencies(&self) -> Vec<String> {
        self.installed_dependencies
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The stored backup for a version, when one was taken.
    #[must_use]
    pub fn stored_backup(&self, version: &str) -> Option<Vec<u8>> {
        self.backups
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|(stored, _)| stored == version)
            .map(|(_, bytes)| bytes.clone())
    }

    /// The versions the host rolled back.
    #[must_use]
    pub fn rolled_back(&self) -> Vec<String> {
        self.rolled_back
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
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
        if *self
            .fail_apply
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
        {
            return Err(DomainError::unavailable("replacement"));
        }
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

    fn update_readiness(&self) -> Result<UpdateReadiness, DomainError> {
        Ok(self
            .readiness
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }

    fn install_dependencies(&self, version: &str) -> Result<(), DomainError> {
        if *self
            .fail_dependencies
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
        {
            return Err(DomainError::unavailable("dependency installation"));
        }
        self.installed_dependencies
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(version.to_owned());
        Ok(())
    }

    fn incompatible_enabled_extensions(
        &self,
        target_version: &str,
    ) -> Result<Vec<String>, DomainError> {
        Ok(self
            .incompatible_extensions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|(_, version)| version == target_version)
            .map(|(extension, _)| extension.clone())
            .collect())
    }

    fn store_update_backup(&self, version: &str, backup: &[u8]) -> Result<(), DomainError> {
        self.backups
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((version.to_owned(), backup.to_vec()));
        Ok(())
    }

    fn rollback(&self, version: &str) -> Result<(), DomainError> {
        if *self
            .fail_rollback
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
        {
            return Err(DomainError::unavailable("rollback"));
        }
        self.rolled_back
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(version.to_owned());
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
#[derive(Debug)]
pub struct FakeDatabaseMaintenance {
    backup: Mutex<Vec<u8>>,
    restored: Mutex<Option<Vec<u8>>>,
    backup_tool_available: Mutex<bool>,
    migrated: Mutex<bool>,
    fail_migrate: Mutex<bool>,
    backups_taken: Mutex<u32>,
}

#[cfg(feature = "fakes")]
impl Default for FakeDatabaseMaintenance {
    fn default() -> Self {
        Self {
            backup: Mutex::new(Vec::new()),
            restored: Mutex::new(None),
            backup_tool_available: Mutex::new(true),
            migrated: Mutex::new(false),
            fail_migrate: Mutex::new(false),
            backups_taken: Mutex::new(0),
        }
    }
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

    /// Whether the backup tool is reported as installed.
    pub fn set_backup_tool_available(&self, available: bool) {
        *self
            .backup_tool_available
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = available;
    }

    /// Make the migration step fail.
    pub fn set_fail_migrate(&self, fail: bool) {
        *self
            .fail_migrate
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = fail;
    }

    /// Whether the migration step ran.
    #[must_use]
    pub fn migrated(&self) -> bool {
        *self.migrated.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How many backups were taken.
    #[must_use]
    pub fn backups_taken(&self) -> u32 {
        *self
            .backups_taken
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(feature = "fakes")]
#[async_trait]
impl DatabaseMaintenance for FakeDatabaseMaintenance {
    async fn backup(&self) -> Result<Vec<u8>, DomainError> {
        *self
            .backups_taken
            .lock()
            .unwrap_or_else(PoisonError::into_inner) += 1;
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

    fn backup_tool_available(&self) -> bool {
        *self
            .backup_tool_available
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    async fn migrate(&self) -> Result<(), DomainError> {
        if *self
            .fail_migrate
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
        {
            return Err(DomainError::unavailable("migration"));
        }
        *self.migrated.lock().unwrap_or_else(PoisonError::into_inner) = true;
        Ok(())
    }
}

/// A shared fake host adapter.
#[cfg(feature = "fakes")]
#[must_use]
pub fn fake_panel_host() -> Arc<dyn PanelHost> {
    Arc::new(FakePanelHost::default())
}
