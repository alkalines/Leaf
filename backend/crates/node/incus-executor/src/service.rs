//! The Incus executor service: validated pool and instance operations over the
//! Incus daemon's unix socket, with data-root and state-directory confinement.

use std::path::{Component, Path, PathBuf};

use provider_incus::{IncusApi, IncusCreate, IncusError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::protocol::{
    DeletePoolRequest, ExecutorRequest, ExecutorResponse, InstanceCreateRequest, InstanceLifecycle,
    InstanceNameRequest, InstanceStatus, InstanceSummary, PoolRequest, PoolSummary,
    validate_instance_create, validate_instance_name, validate_pool_driver, validate_pool_name,
};

/// The Incus state directory the executor must never read or write.
pub const INCUS_STATE_DIR: &str = "/var/lib/incus";

/// The default directory for the executor's own state.
pub const DEFAULT_STATE_DIR: &str = "/var/lib/leaf-incus-executor";

/// The storage pool the executor uses when an instance request names none.
const DEFAULT_POOL: &str = "leaf";

/// What daemon access the deployment grants the Incus executor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// The Incus unix socket only, never the Incus state directory.
    IncusSocketOnly,
}

/// The network namespace the executor runs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkMode {
    /// No network namespace of its own and no network access beyond the
    /// private Unix socket.
    None,
}

/// A Linux capability the executor holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {}

/// What the deployment must grant the Incus executor.
///
/// The executor holds the Incus unix socket and nothing else: no host
/// network, no Linux capabilities, and no Docker socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExecutorRequirements {
    /// The daemon access granted to the executor.
    pub access: Access,
    /// The network namespace the executor runs in.
    pub network: NetworkMode,
    /// The complete capability set granted to the executor.
    pub capabilities: &'static [Capability],
}

/// The requirements the Incus executor declares to its deployment.
pub const REQUIREMENTS: ExecutorRequirements = ExecutorRequirements {
    access: Access::IncusSocketOnly,
    network: NetworkMode::None,
    capabilities: &[],
};

/// A structured Incus executor failure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Error)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum ExecutorError {
    /// The request failed validation; `field` names the invalid input.
    #[error("invalid {field}: {reason}")]
    Validation {
        /// The invalid field.
        field: String,
        /// Why the field is invalid.
        reason: String,
    },
    /// The request tried to reach outside the executor's allowed paths.
    #[error("forbidden {field}: {reason}")]
    Forbidden {
        /// The refused field.
        field: String,
        /// Why the field is refused.
        reason: String,
    },
    /// The requested Incus resource does not exist.
    #[error("{resource} not found")]
    NotFound {
        /// The missing resource.
        resource: String,
    },
    /// The operation contradicts the current state.
    #[error("{message}")]
    Conflict {
        /// What conflicted.
        message: String,
    },
    /// The daemon or transport does not support the operation.
    #[error("unsupported: {reason}")]
    Unsupported {
        /// Why it is unsupported.
        reason: String,
    },
    /// Incus is unreachable or failed the operation.
    #[error("incus unavailable: {reason}")]
    Unavailable {
        /// Why Incus is unavailable.
        reason: String,
    },
    /// Incus refused the operation for another reason.
    #[error("{message}")]
    Rejected {
        /// Why the operation was rejected.
        message: String,
    },
    /// The caller did not present the node-local executor token.
    #[error("authentication failed")]
    Unauthorized,
    /// A frame exceeded the executor's frame bound.
    #[error("frame of {size} bytes exceeds the {limit}-byte limit")]
    FrameTooLarge {
        /// The frame size in bytes.
        size: usize,
        /// The maximum allowed size in bytes.
        limit: usize,
    },
    /// The IPC stream carried malformed data.
    #[error("protocol error: {message}")]
    Protocol {
        /// What went wrong on the stream.
        message: String,
    },
    /// The IPC transport failed.
    #[error("io error: {message}")]
    Io {
        /// The underlying transport error.
        message: String,
    },
}

/// The executor's socket path, state directory, and allowed data roots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutorSettings {
    socket_path: PathBuf,
    state_dir: PathBuf,
    allowed_roots: Vec<PathBuf>,
}

impl ExecutorSettings {
    /// Build settings after validating and canonicalizing the paths.
    ///
    /// The socket path may sit under the Incus state directory because the
    /// deployment mounts the socket file itself. The state directory and the
    /// allowed data roots may not, so no data path can reach Incus' own state.
    ///
    /// # Errors
    ///
    /// Returns [`ExecutorError::Validation`] for a relative or missing path,
    /// and [`ExecutorError::Forbidden`] when a root or the state directory
    /// lies inside [`INCUS_STATE_DIR`] or contains `..`.
    pub fn new(
        socket_path: PathBuf,
        state_dir: PathBuf,
        allowed_roots: Vec<PathBuf>,
    ) -> Result<Self, ExecutorError> {
        validate_absolute("socket_path", &socket_path)?;
        validate_absolute("state_dir", &state_dir)?;
        if is_incus_state(&state_dir) {
            return Err(ExecutorError::Forbidden {
                field: "state_dir".to_owned(),
                reason: format!("must not be inside {INCUS_STATE_DIR}"),
            });
        }
        let state_dir = resolve_existing_prefix("state_dir", state_dir)?;
        if is_incus_state(&state_dir) {
            return Err(ExecutorError::Forbidden {
                field: "state_dir".to_owned(),
                reason: format!("must not be inside {INCUS_STATE_DIR}"),
            });
        }

        if allowed_roots.is_empty() {
            return Err(ExecutorError::Validation {
                field: "allowed_roots".to_owned(),
                reason: "must name at least one data root".to_owned(),
            });
        }
        let mut roots = Vec::with_capacity(allowed_roots.len());
        for root in allowed_roots {
            validate_absolute("allowed_roots", &root)?;
            if is_incus_state(&root) {
                return Err(ExecutorError::Forbidden {
                    field: "allowed_roots".to_owned(),
                    reason: format!("must not be inside {INCUS_STATE_DIR}"),
                });
            }
            let resolved = resolve_existing_prefix("allowed_roots", root)?;
            if is_incus_state(&resolved) {
                return Err(ExecutorError::Forbidden {
                    field: "allowed_roots".to_owned(),
                    reason: format!("must not be inside {INCUS_STATE_DIR}"),
                });
            }
            roots.push(resolved);
        }

        Ok(Self {
            socket_path,
            state_dir,
            allowed_roots: roots,
        })
    }

    /// The Incus daemon unix socket path.
    #[must_use]
    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    /// The executor's own state directory.
    #[must_use]
    pub fn state_dir(&self) -> &Path {
        &self.state_dir
    }

    /// The canonicalized data roots the executor may touch.
    #[must_use]
    pub fn allowed_roots(&self) -> &[PathBuf] {
        &self.allowed_roots
    }

    /// Resolve a path relative to the state directory, refusing escapes.
    ///
    /// # Errors
    ///
    /// Returns [`ExecutorError::Validation`] for an empty or absolute path,
    /// and [`ExecutorError::Forbidden`] for traversal, a symlink escape, or a
    /// path inside [`INCUS_STATE_DIR`].
    pub fn state_path(&self, relative: &str) -> Result<PathBuf, ExecutorError> {
        if relative.is_empty() {
            return Err(ExecutorError::Validation {
                field: "path".to_owned(),
                reason: "must not be empty".to_owned(),
            });
        }
        let relative_path = Path::new(relative);
        if relative_path.is_absolute() {
            return Err(ExecutorError::Validation {
                field: "path".to_owned(),
                reason: "must be relative to the state directory".to_owned(),
            });
        }
        if relative_path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
        {
            return Err(ExecutorError::Forbidden {
                field: "path".to_owned(),
                reason: "must stay inside the state directory".to_owned(),
            });
        }
        let resolved = resolve_existing_prefix("path", self.state_dir.join(relative_path))?;
        if !resolved.starts_with(&self.state_dir) {
            return Err(ExecutorError::Forbidden {
                field: "path".to_owned(),
                reason: "resolves outside the state directory".to_owned(),
            });
        }
        if is_incus_state(&resolved) {
            return Err(ExecutorError::Forbidden {
                field: "path".to_owned(),
                reason: format!("must not be inside {INCUS_STATE_DIR}"),
            });
        }
        Ok(resolved)
    }

    /// Resolve a source path and require it to stay under an allowed root.
    fn resolve_source_path(&self, field: &str, raw: &str) -> Result<PathBuf, ExecutorError> {
        if raw.is_empty() {
            return Err(ExecutorError::Validation {
                field: field.to_owned(),
                reason: "must not be empty".to_owned(),
            });
        }
        let path = Path::new(raw);
        validate_absolute(field, path)?;
        if is_incus_state(path) {
            return Err(ExecutorError::Forbidden {
                field: field.to_owned(),
                reason: format!("must not be inside {INCUS_STATE_DIR}"),
            });
        }
        let resolved = resolve_existing_prefix(field, path.to_path_buf())?;
        if is_incus_state(&resolved) {
            return Err(ExecutorError::Forbidden {
                field: field.to_owned(),
                reason: format!("must not be inside {INCUS_STATE_DIR}"),
            });
        }
        if !self
            .allowed_roots
            .iter()
            .any(|root| resolved.starts_with(root))
        {
            return Err(ExecutorError::Forbidden {
                field: field.to_owned(),
                reason: "resolves outside the allowed data roots".to_owned(),
            });
        }
        if let Ok(metadata) = std::fs::metadata(&resolved)
            && !metadata.is_dir()
        {
            return Err(ExecutorError::Validation {
                field: field.to_owned(),
                reason: "must be a directory".to_owned(),
            });
        }
        Ok(resolved)
    }
}

/// The Incus executor: validated pool and instance operations over the daemon.
///
/// The executor never opens the Incus state directory. Its only daemon access
/// is the transport behind [`IncusApi`], which the composition root builds
/// over the configured unix socket.
pub struct IncusExecutor {
    api: IncusApi,
    settings: ExecutorSettings,
}

impl IncusExecutor {
    /// Build an executor over an Incus API and its settings.
    #[must_use]
    pub fn new(api: IncusApi, settings: ExecutorSettings) -> Self {
        Self { api, settings }
    }

    /// The executor's settings.
    #[must_use]
    pub fn settings(&self) -> &ExecutorSettings {
        &self.settings
    }

    /// The canonicalized data roots the executor may touch.
    #[must_use]
    pub fn allowed_roots(&self) -> &[PathBuf] {
        self.settings.allowed_roots()
    }

    /// The Incus daemon unix socket path.
    #[must_use]
    pub fn socket_path(&self) -> &Path {
        self.settings.socket_path()
    }

    /// The executor's own state directory.
    #[must_use]
    pub fn state_dir(&self) -> &Path {
        self.settings.state_dir()
    }

    /// Resolve a path relative to the state directory, refusing escapes.
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`ExecutorSettings::state_path`].
    pub fn state_path(&self, relative: &str) -> Result<PathBuf, ExecutorError> {
        self.settings.state_path(relative)
    }

    /// Create a storage pool backed by a confined data-root path.
    ///
    /// # Errors
    ///
    /// Returns [`ExecutorError::Validation`] for an invalid name or driver,
    /// [`ExecutorError::Forbidden`] when the source escapes the allowed data
    /// roots or lies inside [`INCUS_STATE_DIR`], or the mapped daemon error.
    pub async fn create_pool(&self, request: PoolRequest) -> Result<PoolSummary, ExecutorError> {
        validate_pool_name("name", &request.name)?;
        validate_pool_driver(&request.driver)?;
        let source = self
            .settings
            .resolve_source_path("source", &request.source)?;
        let source_text = source
            .to_str()
            .ok_or_else(|| ExecutorError::Rejected {
                message: "the source path is not valid UTF-8".to_owned(),
            })?
            .to_owned();
        let body = serde_json::json!({
            "name": request.name,
            "driver": request.driver,
            "config": { "source": source_text },
        });
        self.api
            .request("POST", "/storage-pools", Some(body))
            .await
            .map_err(|error| map_incus(error, "storage pool"))?;
        Ok(PoolSummary {
            name: request.name,
            driver: request.driver,
            source: Some(source_text),
        })
    }

    /// Remove a storage pool by name.
    ///
    /// # Errors
    ///
    /// Returns [`ExecutorError::Validation`] for an invalid name, or the
    /// mapped daemon error.
    pub async fn delete_pool(&self, name: &str) -> Result<(), ExecutorError> {
        validate_pool_name("name", name)?;
        self.api
            .request("DELETE", &format!("/storage-pools/{name}"), None)
            .await
            .map_err(|error| map_incus(error, &format!("storage pool `{name}`")))
            .map(|_| ())
    }

    /// List the daemon's storage pools.
    ///
    /// # Errors
    ///
    /// Returns the mapped daemon error or [`ExecutorError::Rejected`] when
    /// the answer is not a metadata list.
    pub async fn list_pools(&self) -> Result<Vec<PoolSummary>, ExecutorError> {
        let response = self
            .api
            .request("GET", "/storage-pools?recursion=1", None)
            .await
            .map_err(|error| map_incus(error, "storage pools"))?;
        let entries = metadata_array(&response)?;
        let mut pools = Vec::with_capacity(entries.len());
        for entry in entries {
            let name = required_string(&entry, "name")?;
            let driver = required_string(&entry, "driver")?;
            let source = entry
                .pointer("/config/source")
                .and_then(Value::as_str)
                .map(str::to_owned);
            pools.push(PoolSummary {
                name,
                driver,
                source,
            });
        }
        Ok(pools)
    }

    /// List the daemon's instances.
    ///
    /// # Errors
    ///
    /// Returns the mapped daemon error or [`ExecutorError::Rejected`] when
    /// the answer is not a metadata list.
    pub async fn list_instances(&self) -> Result<Vec<InstanceSummary>, ExecutorError> {
        let response = self
            .api
            .request("GET", "/instances?recursion=1", None)
            .await
            .map_err(|error| map_incus(error, "instances"))?;
        let entries = metadata_array(&response)?;
        let mut instances = Vec::with_capacity(entries.len());
        for entry in entries {
            let name = required_string(&entry, "name")?;
            let word = entry
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or_default();
            instances.push(InstanceSummary {
                name,
                status: InstanceLifecycle::from_word(word),
            });
        }
        Ok(instances)
    }

    /// Read one instance's status.
    ///
    /// # Errors
    ///
    /// Returns [`ExecutorError::Validation`] for an invalid name, or the
    /// mapped daemon error.
    pub async fn instance_status(&self, name: &str) -> Result<InstanceStatus, ExecutorError> {
        validate_instance_name("name", name)?;
        let instance = self
            .api
            .get(name)
            .await
            .map_err(|error| map_incus(error, &format!("instance `{name}`")))?;
        Ok(InstanceStatus {
            name: instance.name,
            status: InstanceLifecycle::from_incus(instance.status),
            memory_limit_mb: instance.memory_limit_mb,
        })
    }

    /// Create one instance in a pool confined to the allowed data roots.
    ///
    /// # Errors
    ///
    /// Returns [`ExecutorError::Validation`] for invalid fields,
    /// [`ExecutorError::Forbidden`] when the pool's source escapes the
    /// allowed data roots, or the mapped daemon error.
    pub async fn create_instance(
        &self,
        request: InstanceCreateRequest,
    ) -> Result<(), ExecutorError> {
        validate_instance_create(&request)?;
        let pool = request.pool.as_deref().unwrap_or(DEFAULT_POOL);
        validate_pool_name("pool", pool)?;
        self.ensure_pool_confined(pool).await?;
        let kind = request.kind.to_incus();
        let create = IncusCreate {
            name: request.name.clone(),
            kind,
            image: request.image,
            cores: request.cores,
            memory_mb: request.memory_mb,
            disk_gb: request.disk_gb,
            network: request.network,
            pool: Some(pool.to_owned()),
        };
        self.api
            .create(create)
            .await
            .map_err(|error| map_incus(error, &format!("instance `{}`", request.name)))?;
        Ok(())
    }

    /// Start one instance.
    ///
    /// # Errors
    ///
    /// Returns [`ExecutorError::Validation`] for an invalid name, or the
    /// mapped daemon error.
    pub async fn start_instance(&self, name: &str) -> Result<(), ExecutorError> {
        validate_instance_name("name", name)?;
        self.api
            .start(name)
            .await
            .map_err(|error| map_incus(error, &format!("instance `{name}`")))
    }

    /// Stop one instance gracefully.
    ///
    /// # Errors
    ///
    /// Returns [`ExecutorError::Validation`] for an invalid name, or the
    /// mapped daemon error.
    pub async fn stop_instance(&self, name: &str) -> Result<(), ExecutorError> {
        validate_instance_name("name", name)?;
        self.api
            .stop(name)
            .await
            .map_err(|error| map_incus(error, &format!("instance `{name}`")))
    }

    /// Stop one instance without waiting for the guest to cooperate.
    ///
    /// # Errors
    ///
    /// Returns [`ExecutorError::Validation`] for an invalid name, or the
    /// mapped daemon error.
    pub async fn force_stop_instance(&self, name: &str) -> Result<(), ExecutorError> {
        validate_instance_name("name", name)?;
        self.api
            .force_stop(name)
            .await
            .map_err(|error| map_incus(error, &format!("instance `{name}`")))
    }

    /// Remove one instance.
    ///
    /// # Errors
    ///
    /// Returns [`ExecutorError::Validation`] for an invalid name, or the
    /// mapped daemon error.
    pub async fn delete_instance(&self, name: &str) -> Result<(), ExecutorError> {
        validate_instance_name("name", name)?;
        self.api
            .delete(name)
            .await
            .map_err(|error| map_incus(error, &format!("instance `{name}`")))
    }

    /// Execute one protocol request, encoding errors as a response.
    pub async fn execute(&self, request: ExecutorRequest) -> ExecutorResponse {
        match request {
            ExecutorRequest::CreatePool(request) => match self.create_pool(request).await {
                Ok(pool) => ExecutorResponse::Pool { pool },
                Err(error) => ExecutorResponse::Error { error },
            },
            ExecutorRequest::DeletePool(DeletePoolRequest { name }) => {
                done(self.delete_pool(&name).await)
            }
            ExecutorRequest::ListPools => match self.list_pools().await {
                Ok(pools) => ExecutorResponse::Pools { pools },
                Err(error) => ExecutorResponse::Error { error },
            },
            ExecutorRequest::ListInstances => match self.list_instances().await {
                Ok(instances) => ExecutorResponse::Instances { instances },
                Err(error) => ExecutorResponse::Error { error },
            },
            ExecutorRequest::InstanceStatus(InstanceNameRequest { name }) => {
                match self.instance_status(&name).await {
                    Ok(instance) => ExecutorResponse::Instance { instance },
                    Err(error) => ExecutorResponse::Error { error },
                }
            }
            ExecutorRequest::CreateInstance(request) => done(self.create_instance(request).await),
            ExecutorRequest::StartInstance(InstanceNameRequest { name }) => {
                done(self.start_instance(&name).await)
            }
            ExecutorRequest::StopInstance(InstanceNameRequest { name }) => {
                done(self.stop_instance(&name).await)
            }
            ExecutorRequest::ForceStopInstance(InstanceNameRequest { name }) => {
                done(self.force_stop_instance(&name).await)
            }
            ExecutorRequest::DeleteInstance(InstanceNameRequest { name }) => {
                done(self.delete_instance(&name).await)
            }
        }
    }

    /// Require the named pool's source to sit under an allowed data root.
    async fn ensure_pool_confined(&self, pool: &str) -> Result<(), ExecutorError> {
        let response = self
            .api
            .request("GET", &format!("/storage-pools/{pool}"), None)
            .await
            .map_err(|error| map_incus(error, &format!("storage pool `{pool}`")))?;
        let source = response
            .pointer("/metadata/config/source")
            .and_then(Value::as_str)
            .ok_or_else(|| ExecutorError::Forbidden {
                field: "pool".to_owned(),
                reason: format!("storage pool `{pool}` has no source under the allowed data roots"),
            })?;
        self.settings.resolve_source_path("pool", source)?;
        Ok(())
    }
}

fn done(result: Result<(), ExecutorError>) -> ExecutorResponse {
    match result {
        Ok(()) => ExecutorResponse::Done,
        Err(error) => ExecutorResponse::Error { error },
    }
}

/// Turn an Incus failure into the executor's structured vocabulary.
fn map_incus(error: IncusError, resource: &str) -> ExecutorError {
    match error {
        IncusError::Refused { status: 404, .. } => ExecutorError::NotFound {
            resource: resource.to_owned(),
        },
        IncusError::Refused {
            status: 409,
            detail,
        } => ExecutorError::Conflict { message: detail },
        IncusError::Refused {
            status: 501,
            detail,
        } => ExecutorError::Unsupported { reason: detail },
        IncusError::Refused { status, detail } if (400..500).contains(&status) => {
            ExecutorError::Rejected {
                message: format!("incus refused with status {status}: {detail}"),
            }
        }
        IncusError::Refused { status, detail } => ExecutorError::Unavailable {
            reason: format!("incus answered {status}: {detail}"),
        },
        IncusError::Transport(detail) => ExecutorError::Unavailable { reason: detail },
    }
}

/// Reject a relative path or a `..` component.
fn validate_absolute(field: &str, path: &Path) -> Result<(), ExecutorError> {
    if !path.is_absolute() {
        return Err(ExecutorError::Validation {
            field: field.to_owned(),
            reason: "must be an absolute path".to_owned(),
        });
    }
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(ExecutorError::Forbidden {
            field: field.to_owned(),
            reason: "must not contain `..`".to_owned(),
        });
    }
    Ok(())
}

/// Whether a path is the Incus state directory or lies inside it.
fn is_incus_state(path: &Path) -> bool {
    path.starts_with(Path::new(INCUS_STATE_DIR))
}

/// Canonicalize the deepest existing ancestor and append the missing suffix.
///
/// This resolves symlinks for the part of the path that exists, so a symlink
/// escape is caught even when the final file has not been created yet.
fn resolve_existing_prefix(field: &str, path: PathBuf) -> Result<PathBuf, ExecutorError> {
    let mut suffix = Vec::new();
    let mut current = path;
    loop {
        match std::fs::canonicalize(&current) {
            Ok(mut resolved) => {
                for part in suffix.iter().rev() {
                    resolved.push(part);
                }
                return Ok(resolved);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let Some(name) = current.file_name().map(std::ffi::OsStr::to_os_string) else {
                    return Err(ExecutorError::Forbidden {
                        field: field.to_owned(),
                        reason: "cannot resolve the path".to_owned(),
                    });
                };
                suffix.push(name);
                if !current.pop() {
                    return Err(ExecutorError::Forbidden {
                        field: field.to_owned(),
                        reason: "cannot resolve the path".to_owned(),
                    });
                }
            }
            Err(error) => {
                return Err(ExecutorError::Rejected {
                    message: format!("cannot resolve {field}: {error}"),
                });
            }
        }
    }
}

/// The metadata array of a recursive Incus list response.
fn metadata_array(response: &Value) -> Result<Vec<Value>, ExecutorError> {
    response
        .get("metadata")
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| ExecutorError::Rejected {
            message: "the incus answer carries no metadata list".to_owned(),
        })
}

/// Read one required string field from a JSON object.
fn required_string(value: &Value, field: &str) -> Result<String, ExecutorError> {
    value
        .get(field)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| ExecutorError::Rejected {
            message: format!("the incus answer carries no `{field}`"),
        })
}
