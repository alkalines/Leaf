//! The panel's Ed25519 grant signing key.
//!
//! Grants are panel-signed asymmetric tokens verified by nodes with public
//! material only. The private key stays on the panel in `PKI_DIR` with owner-only
//! permissions; nodes receive only the verifying key file.

use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::SigningKey;
use leaf_kernel::grants::{GrantClaims, GrantPublicKey};

use crate::{PkiError, write_atomic};

/// The file in the PKI directory holding the panel's grant signing key.
pub const GRANT_SIGNING_KEY_FILE: &str = "grant-signing-key";

/// The file holding the public grant verification key, the only material a
/// node receives.
pub const GRANT_VERIFYING_KEY_FILE: &str = "grant-verifying-key";

/// The panel's Ed25519 grant signing key and where it lives.
pub struct GrantSigningKey {
    key: SigningKey,
    signing_path: PathBuf,
    verifying_path: PathBuf,
}

impl std::fmt::Debug for GrantSigningKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GrantSigningKey")
            .field("signing_path", &self.signing_path)
            .field("verifying_path", &self.verifying_path)
            .finish_non_exhaustive()
    }
}

impl GrantSigningKey {
    /// Generate a fresh grant signing key in `dir`, writing the private key
    /// (mode `0600`) and the public verifying key (mode `0644`) atomically.
    ///
    /// # Errors
    ///
    /// Returns [`PkiError`] when the directory or either file cannot be
    /// written.
    pub fn generate(dir: impl AsRef<Path>) -> Result<Self, PkiError> {
        let dir = dir.as_ref();
        std::fs::create_dir_all(dir).map_err(|source| PkiError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        let seed: [u8; 32] = rand::random();
        let key = SigningKey::from_bytes(&seed);
        let signing_path = dir.join(GRANT_SIGNING_KEY_FILE);
        let verifying_path = dir.join(GRANT_VERIFYING_KEY_FILE);

        let private = format!("{}\n", URL_SAFE_NO_PAD.encode(key.to_bytes()));
        let public = format!(
            "{}\n",
            GrantPublicKey::from_bytes(key.verifying_key().to_bytes())
        );
        write_atomic(&signing_path, private.as_bytes(), 0o600)?;
        write_atomic(&verifying_path, public.as_bytes(), 0o644)?;

        Ok(Self {
            key,
            signing_path,
            verifying_path,
        })
    }

    /// Load the grant signing key from `dir`.
    ///
    /// # Errors
    ///
    /// Returns [`PkiError::GrantKey`] when the file is missing or malformed.
    pub fn load(dir: impl AsRef<Path>) -> Result<Self, PkiError> {
        let dir = dir.as_ref();
        let signing_path = dir.join(GRANT_SIGNING_KEY_FILE);
        let verifying_path = dir.join(GRANT_VERIFYING_KEY_FILE);
        let text = std::fs::read_to_string(&signing_path).map_err(|source| {
            if source.kind() == std::io::ErrorKind::NotFound {
                PkiError::GrantKey("grant signing key is missing".to_owned())
            } else {
                PkiError::Io {
                    path: signing_path.clone(),
                    source,
                }
            }
        })?;
        let bytes = URL_SAFE_NO_PAD
            .decode(text.trim())
            .map_err(|_| PkiError::GrantKey("grant signing key is malformed".to_owned()))?;
        let bytes: [u8; 32] = bytes
            .try_into()
            .map_err(|_| PkiError::GrantKey("grant signing key is malformed".to_owned()))?;

        Ok(Self {
            key: SigningKey::from_bytes(&bytes),
            signing_path,
            verifying_path,
        })
    }

    /// Load the grant signing key, generating it on first use.
    ///
    /// # Errors
    ///
    /// Returns [`PkiError`] when the key cannot be generated or read.
    pub fn load_or_init(dir: impl AsRef<Path>) -> Result<Self, PkiError> {
        let dir = dir.as_ref();
        if dir.join(GRANT_SIGNING_KEY_FILE).exists() {
            Self::load(dir)
        } else {
            Self::generate(dir)
        }
    }

    /// The public verification key nodes hold.
    #[must_use]
    pub fn public_key(&self) -> GrantPublicKey {
        GrantPublicKey::from_bytes(self.key.verifying_key().to_bytes())
    }

    /// Where the private signing key is stored.
    #[must_use]
    pub fn signing_key_path(&self) -> &Path {
        &self.signing_path
    }

    /// Where the public verifying key is stored.
    #[must_use]
    pub fn verifying_key_path(&self) -> &Path {
        &self.verifying_path
    }

    /// Sign claims into a grant token.
    ///
    /// # Errors
    ///
    /// Returns [`PkiError::GrantKey`] when the claims cannot be encoded.
    pub fn sign(&self, claims: &GrantClaims) -> Result<String, PkiError> {
        claims
            .sign(&self.key)
            .map_err(|error| PkiError::GrantKey(error.to_string()))
    }

    /// Write the public verification key to `path` for delivery to a node.
    ///
    /// # Errors
    ///
    /// Returns [`PkiError`] when the file cannot be written.
    pub fn export_verifying_key(&self, path: &Path) -> Result<(), PkiError> {
        let public = format!("{}\n", self.public_key());
        write_atomic(path, public.as_bytes(), 0o644)
    }
}

/// Read a node's public grant verification key file.
///
/// # Errors
///
/// Returns [`PkiError::GrantKey`] when the file is missing or malformed.
pub fn load_grant_public_key(path: &Path) -> Result<GrantPublicKey, PkiError> {
    let text = std::fs::read_to_string(path).map_err(|source| {
        if source.kind() == std::io::ErrorKind::NotFound {
            PkiError::GrantKey("grant verifying key is missing".to_owned())
        } else {
            PkiError::Io {
                path: path.to_path_buf(),
                source,
            }
        }
    })?;
    text.trim()
        .parse()
        .map_err(|_| PkiError::GrantKey("grant verifying key is malformed".to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claims() -> GrantClaims {
        GrantClaims::new("leaf-node", "node-1", "file.download", 1_000, 1_600)
            .expect("valid claims")
            .with_resource("/srv/file.txt")
            .expect("valid resource")
            .with_max_size(1_024)
            .single_use()
    }

    #[test]
    fn generated_key_signs_claims_that_verify_with_the_public_key_only() {
        let dir = tempfile::tempdir().expect("temp dir");
        let signer = GrantSigningKey::generate(dir.path()).expect("generates");
        let claims = claims();
        let token = signer.sign(&claims).expect("signs");

        let public = signer.public_key();
        let grant_verifier = public.verifier().expect("valid public key");
        let request =
            leaf_kernel::grants::GrantRequest::new("leaf-node", "node-1", "file.download")
                .expect("valid request")
                .with_resource("/srv/file.txt")
                .expect("valid resource")
                .with_size(512);
        let now = jiff::Timestamp::from_second(1_100).expect("timestamp");
        let verified = grant_verifier
            .authorize(&token, &request, now)
            .expect("verifies");
        assert_eq!(verified.id(), claims.id());
    }
    #[test]
    fn private_key_file_is_owner_only_and_reloads() {
        let dir = tempfile::tempdir().expect("temp dir");
        let signer = GrantSigningKey::generate(dir.path()).expect("generates");
        let reloaded = GrantSigningKey::load(dir.path()).expect("loads");
        assert_eq!(signer.public_key(), reloaded.public_key());

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(signer.signing_key_path())
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
    }

    #[test]
    fn verifying_key_file_round_trips_for_a_node() {
        let dir = tempfile::tempdir().expect("temp dir");
        let signer = GrantSigningKey::load_or_init(dir.path()).expect("initializes");
        let exported = dir.path().join("node-verifying-key");
        signer.export_verifying_key(&exported).expect("exports");
        let loaded = load_grant_public_key(&exported).expect("loads");
        assert_eq!(loaded, signer.public_key());
    }

    #[test]
    fn missing_or_malformed_key_files_are_refused() {
        let dir = tempfile::tempdir().expect("temp dir");
        assert!(matches!(
            GrantSigningKey::load(dir.path()),
            Err(PkiError::GrantKey(_))
        ));
        std::fs::write(dir.path().join(GRANT_SIGNING_KEY_FILE), "not a key\n").expect("writes");
        assert!(matches!(
            GrantSigningKey::load(dir.path()),
            Err(PkiError::GrantKey(_))
        ));
        assert!(matches!(
            load_grant_public_key(&dir.path().join("absent")),
            Err(PkiError::GrantKey(_))
        ));
    }
}
