//! The node's static ML-KEM-768 identity key file.
//!
//! The private seed stays on the node in `{node_id}-pq.key` with owner-only
//! permissions. Its public key is published to `{node_id}-pq.pub` as base64url
//! text so the panel and development tests can read it. A malformed key file is
//! a startup error; it never falls back to generating a fresh key silently.

use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use pq_envelope::{NodePublicKey, NodeStaticKey, SECRET_KEY_LEN};

use crate::{PkiError, validate_node_identity, write_atomic};

/// The suffix of the node's private PQ key file.
pub const PQ_KEY_FILE_SUFFIX: &str = "-pq.key";
/// The suffix of the node's published PQ public key file.
pub const PQ_PUBLIC_KEY_FILE_SUFFIX: &str = "-pq.pub";

/// A node's static post-quantum key and the files it lives in.
#[derive(Debug)]
pub struct NodePqKey {
    key: NodeStaticKey,
    key_path: PathBuf,
    public_path: PathBuf,
}

impl NodePqKey {
    /// Load the node's PQ key from `dir`, generating it on first start.
    ///
    /// The private seed is written to `{node_id}-pq.key` (mode `0600`) and the
    /// public key to `{node_id}-pq.pub` (mode `0644`) as base64url text, both
    /// atomically. The public file is rewritten from the loaded key so it always
    /// matches the private key.
    ///
    /// # Errors
    ///
    /// Returns [`PkiError::Parse`] when the existing key file is malformed and
    /// [`PkiError::Io`] when the directory or either file cannot be read or
    /// written.
    pub fn load_or_generate(dir: impl AsRef<Path>, node_id: &str) -> Result<Self, PkiError> {
        validate_node_identity(node_id)?;
        let dir = dir.as_ref();
        std::fs::create_dir_all(dir).map_err(|source| PkiError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        let key = if dir.join(key_file_name(node_id)).exists() {
            Self::load(dir, node_id)?
        } else {
            Self::generate(dir, node_id)?
        };
        key.publish_public_key()?;
        Ok(key)
    }

    /// Load the node's PQ key from `dir`.
    ///
    /// # Errors
    ///
    /// Returns [`PkiError::Parse`] when the key file is missing or malformed and
    /// [`PkiError::Io`] when it cannot be read.
    pub fn load(dir: impl AsRef<Path>, node_id: &str) -> Result<Self, PkiError> {
        validate_node_identity(node_id)?;
        let dir = dir.as_ref();
        let key_path = dir.join(key_file_name(node_id));
        let public_path = dir.join(public_file_name(node_id));
        let text = std::fs::read_to_string(&key_path).map_err(|source| {
            if source.kind() == std::io::ErrorKind::NotFound {
                PkiError::Parse {
                    path: key_path.clone(),
                    reason: "the node PQ key is missing".to_owned(),
                }
            } else {
                PkiError::Io {
                    path: key_path.clone(),
                    source,
                }
            }
        })?;
        let bytes = URL_SAFE_NO_PAD
            .decode(text.trim())
            .map_err(|_| PkiError::Parse {
                path: key_path.clone(),
                reason: "the node PQ key is not base64url".to_owned(),
            })?;
        if bytes.len() != SECRET_KEY_LEN {
            return Err(PkiError::Parse {
                path: key_path,
                reason: format!(
                    "the node PQ key must be {SECRET_KEY_LEN} bytes, got {}",
                    bytes.len()
                ),
            });
        }
        let key = NodeStaticKey::from_secret_bytes(&bytes).map_err(|error| PkiError::Parse {
            path: key_path.clone(),
            reason: error.to_string(),
        })?;
        Ok(Self {
            key,
            key_path,
            public_path,
        })
    }

    /// Generate a fresh PQ key in `dir` and write both files.
    ///
    /// # Errors
    ///
    /// Returns [`PkiError::Io`] when the directory or either file cannot be
    /// written.
    pub fn generate(dir: impl AsRef<Path>, node_id: &str) -> Result<Self, PkiError> {
        validate_node_identity(node_id)?;
        let dir = dir.as_ref();
        std::fs::create_dir_all(dir).map_err(|source| PkiError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        let key = NodeStaticKey::generate();
        let key_path = dir.join(key_file_name(node_id));
        let public_path = dir.join(public_file_name(node_id));
        let secret = key.secret_bytes();
        let secret_text = format!("{}\n", URL_SAFE_NO_PAD.encode(secret.as_slice()));
        write_atomic(&key_path, secret_text.as_bytes(), 0o600)?;
        let node_key = Self {
            key,
            key_path,
            public_path,
        };
        node_key.publish_public_key()?;
        Ok(node_key)
    }

    /// Write the public key file from the loaded private key.
    ///
    /// # Errors
    ///
    /// Returns [`PkiError::Io`] when the file cannot be written.
    pub fn publish_public_key(&self) -> Result<(), PkiError> {
        let public_text = format!(
            "{}\n",
            URL_SAFE_NO_PAD.encode(self.key.public_key().as_bytes())
        );
        write_atomic(&self.public_path, public_text.as_bytes(), 0o644)
    }

    /// The node's static private key.
    #[must_use]
    pub fn key(&self) -> &NodeStaticKey {
        &self.key
    }

    /// Consume the file handle for its static private key.
    #[must_use]
    pub fn into_key(self) -> NodeStaticKey {
        self.key
    }

    /// The public key clients use to begin the envelope handshake.
    #[must_use]
    pub fn public_key(&self) -> NodePublicKey {
        self.key.public_key()
    }

    /// Where the private key file lives.
    #[must_use]
    pub fn key_path(&self) -> &Path {
        &self.key_path
    }

    /// Where the published public key file lives.
    #[must_use]
    pub fn public_path(&self) -> &Path {
        &self.public_path
    }
}

fn key_file_name(node_id: &str) -> String {
    format!("{node_id}{PQ_KEY_FILE_SUFFIX}")
}

fn public_file_name(node_id: &str) -> String {
    format!("{node_id}{PQ_PUBLIC_KEY_FILE_SUFFIX}")
}

#[cfg(test)]
mod tests {
    use base64::Engine;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;

    use super::*;

    #[test]
    fn load_or_generate_writes_both_files_and_reloads_the_same_key() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let first = NodePqKey::load_or_generate(dir.path(), "node-1").expect("generates a key");
        let key_path = dir.path().join("node-1-pq.key");
        let public_path = dir.path().join("node-1-pq.pub");
        assert_eq!(first.key_path(), key_path);
        assert_eq!(first.public_path(), public_path);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&key_path)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
        let public_text = std::fs::read_to_string(&public_path).expect("the public key file");
        let public_bytes = URL_SAFE_NO_PAD
            .decode(public_text.trim())
            .expect("base64url text");
        assert_eq!(public_bytes, first.public_key().as_bytes());

        let expected = first.public_key();
        drop(first);
        let second = NodePqKey::load_or_generate(dir.path(), "node-1").expect("reloads the key");
        assert_eq!(second.public_key(), expected);
    }

    #[test]
    fn a_malformed_key_file_fails_instead_of_generating_a_new_key() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join("node-1-pq.key");
        std::fs::write(&path, "not a key\n").expect("a malformed key file");

        let outcome = NodePqKey::load_or_generate(dir.path(), "node-1");

        assert!(
            matches!(outcome, Err(PkiError::Parse { .. })),
            "{outcome:?}"
        );
        assert_eq!(
            std::fs::read_to_string(&path).expect("the original file"),
            "not a key\n"
        );
    }
}
