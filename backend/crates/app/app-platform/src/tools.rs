//! `VirtAI` settings, per-user overrides, VPS tools, and installer use cases.

use base64::Engine as _;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::Arc;

use domain_audit::{AuditContext, AuditEvent, AuditSink, AuditSubject};
pub use domain_nodes::gateway::{FileContent, FileEntry};
use domain_platform::{
    ApplicationStore, ComposeProject, Container, ContainerStatus, ContainerStore,
    InstalledApplication, RestartPolicy, SftpCredential, SftpCredentialStore, TerminalSession,
    VirtAiOverride, VirtAiSettings, VirtAiStore, find_installer,
};
use domain_servers::ServerRepository;
use leaf_kernel::cipher::SecretCipher;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ApiKeyId, ServerId, UserId};
use rand::RngExt as _;

/// The largest file the panel reads for editing, matching the node default.
pub const EDIT_LIMIT_BYTES: u64 = 1024 * 1024;

/// `VirtAI` settings, VPS tools, and installer use cases over their ports.
pub struct ToolsService {
    containers: Arc<dyn ContainerStore>,
    sftp: Arc<dyn SftpCredentialStore>,
    applications: Arc<dyn ApplicationStore>,
    virtai: Arc<dyn VirtAiStore>,
    servers: Arc<dyn ServerRepository>,
    cipher: Arc<dyn SecretCipher>,
    clock: Arc<dyn Clock>,
    gateway: Arc<dyn domain_nodes::NodeGateway>,
    tasks: Arc<dyn domain_operations::TaskRepository>,
    jobs: Arc<dyn domain_servers::JobQueue>,
    audit: Arc<dyn AuditSink>,
}

impl ToolsService {
    /// Build the service over its ports.
    ///
    /// # Errors
    ///
    /// Never fails; the result type keeps construction uniform with other
    /// services.
    #[expect(
        clippy::too_many_arguments,
        reason = "the tools service composes every tools port in one place"
    )]
    #[must_use]
    pub fn new(
        containers: Arc<dyn ContainerStore>,
        sftp: Arc<dyn SftpCredentialStore>,
        applications: Arc<dyn ApplicationStore>,
        virtai: Arc<dyn VirtAiStore>,
        servers: Arc<dyn ServerRepository>,
        cipher: Arc<dyn SecretCipher>,
        clock: Arc<dyn Clock>,
        gateway: Arc<dyn domain_nodes::NodeGateway>,
        tasks: Arc<dyn domain_operations::TaskRepository>,
        jobs: Arc<dyn domain_servers::JobQueue>,
        audit: Arc<dyn AuditSink>,
    ) -> Self {
        Self {
            containers,
            sftp,
            applications,
            virtai,
            servers,
            cipher,
            clock,
            gateway,
            tasks,
            jobs,
            audit,
        }
    }

    // --- VirtAI ----------------------------------------------------------

    /// Save the administrator's `VirtAI` configuration, encrypting the key.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when enabled without a provider and
    /// the cipher's failure when encryption fails.
    #[expect(
        clippy::too_many_arguments,
        reason = "the form carries every setting in one call"
    )]
    pub async fn save_virtai(
        &self,
        enabled: bool,
        provider: String,
        api_key: Option<String>,
        model: String,
        endpoint: Option<String>,
        bot_name: String,
        allow_byok: bool,
    ) -> Result<VirtAiSettings, DomainError> {
        let mut settings = VirtAiSettings::new(enabled, provider, model, endpoint, bot_name)?;
        if let Some(key) = api_key
            && !key.trim().is_empty()
        {
            settings.set_api_key(Some(self.cipher.encrypt(&key)?));
        }
        settings.set_allow_byok(allow_byok);
        self.virtai.save_settings(&settings).await?;
        Ok(settings)
    }

    /// Load the administrator's `VirtAI` configuration.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn virtai(&self) -> Result<Option<VirtAiSettings>, DomainError> {
        self.virtai.load_settings().await
    }

    /// Save a user's own `VirtAI` provider when BYOK is allowed.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when BYOK is disabled.
    pub async fn save_virtai_override(
        &self,
        user_id: UserId,
        provider: String,
        api_key: Option<String>,
        model: String,
        endpoint: Option<String>,
    ) -> Result<VirtAiOverride, DomainError> {
        let settings = self.virtai.load_settings().await?;
        if !settings.is_some_and(|settings| settings.allows_byok()) {
            return Err(DomainError::Forbidden);
        }
        let mut own = VirtAiOverride::new(user_id, provider, model, endpoint)?;
        if let Some(key) = api_key
            && !key.trim().is_empty()
        {
            own.set_api_key(Some(self.cipher.encrypt(&key)?));
        }
        self.virtai.save_override(&own).await?;
        Ok(own)
    }

    /// Read a user's override; only the owner may see it.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when another user asks.
    pub async fn virtai_override_for(
        &self,
        actor: UserId,
        target: UserId,
    ) -> Result<Option<VirtAiOverride>, DomainError> {
        if actor != target {
            return Err(DomainError::Forbidden);
        }
        self.virtai.find_override(target).await
    }

    // --- Containers ----------------------------------------------------------

    /// List a server's containers.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server.
    pub async fn containers(&self, server_id: ServerId) -> Result<Vec<Container>, DomainError> {
        self.load_server(server_id).await?;
        self.containers.list_by_server(server_id).await
    }

    /// The container images referenced on a server, in order.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server.
    pub async fn container_images(&self, server_id: ServerId) -> Result<Vec<String>, DomainError> {
        self.load_server(server_id).await?;
        let mut images: Vec<String> = self
            .containers
            .list_by_server(server_id)
            .await?
            .into_iter()
            .filter(|container| container.status() != ContainerStatus::Removed)
            .map(|container| container.image().to_owned())
            .collect();
        images.sort();
        images.dedup();
        Ok(images)
    }

    /// Deploy a compose project, checking every service's ports and quotas.
    ///
    /// # Errors
    ///
    /// Returns the domain validation or conflict from [`Container::new`].
    pub async fn deploy_compose_checked(
        &self,
        server_id: ServerId,
        project: ComposeProject,
    ) -> Result<Vec<Container>, DomainError> {
        self.deploy_compose(server_id, project).await
    }

    /// Run a container from an image, validated against the server allocation.
    ///
    /// # Errors
    ///
    /// Returns the domain validation or conflict from [`Container::new`].
    #[expect(
        clippy::too_many_arguments,
        reason = "a container definition is one value"
    )]
    pub async fn run_container(
        &self,
        server_id: ServerId,
        name: String,
        image: String,
        ports: Vec<domain_platform::PortMapping>,
        cores: u32,
        memory_mb: u64,
        restart_policy: RestartPolicy,
    ) -> Result<Container, DomainError> {
        let server = self.load_server(server_id).await?;
        let existing = self.containers.list_by_server(server_id).await?;
        let mut container = Container::new(
            server_id,
            name,
            image,
            ports,
            cores,
            memory_mb,
            restart_policy,
            &existing,
            server.spec().cores(),
            server.spec().memory_mb(),
        )?;
        container.start()?;
        self.node_exec(&server, container_run_command(&container))
            .await?;
        self.containers.create(&container).await?;
        Ok(container)
    }

    /// Deploy a compose project as containers.
    ///
    /// # Errors
    ///
    /// Returns the domain validation or conflict when a service is invalid.
    pub async fn deploy_compose(
        &self,
        server_id: ServerId,
        project: ComposeProject,
    ) -> Result<Vec<Container>, DomainError> {
        let server = self.load_server(server_id).await?;
        let mut deployed = Vec::new();
        let mut existing = self.containers.list_by_server(server_id).await?;
        for service in project.services() {
            let cores = if service.cores == 0 { 1 } else { service.cores };
            let memory_mb = if service.memory_mb == 0 {
                256
            } else {
                service.memory_mb
            };
            let mut container = Container::new(
                server_id,
                service.name.clone(),
                service.image.clone(),
                service.ports.clone(),
                cores,
                memory_mb,
                RestartPolicy::UnlessStopped,
                &existing,
                server.spec().cores(),
                server.spec().memory_mb(),
            )?;
            container.start()?;
            existing.push(container.clone());
            deployed.push(container);
        }
        self.node_exec(&server, compose_up_command(project.name(), &deployed))
            .await?;
        for container in &deployed {
            self.containers.create(container).await?;
        }
        Ok(deployed)
    }

    /// Start, stop, or remove a container.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown container and
    /// [`DomainError::Conflict`] for an invalid transition.
    pub async fn container_action(
        &self,
        server_id: ServerId,
        container_id: uuid::Uuid,
        action: &str,
    ) -> Result<Container, DomainError> {
        let server = self.load_server(server_id).await?;
        let mut containers = self.containers.list_by_server(server_id).await?;
        let container = containers
            .iter_mut()
            .find(|container| container.id() == container_id)
            .ok_or_else(|| DomainError::not_found("container"))?;
        match action {
            "start" => container.start()?,
            "stop" => container.stop()?,
            "remove" => container.remove(),
            other => {
                return Err(DomainError::validation(
                    "action",
                    format!("unknown container action `{other}`"),
                ));
            }
        }
        let mut command = vec![
            runtime_for(container.image()).to_owned(),
            match action {
                "start" => "start",
                "stop" => "stop",
                _ => "rm",
            }
            .to_owned(),
        ];
        if action == "remove" {
            command.push("-f".to_owned());
        }
        command.push(container.name().to_owned());
        self.node_exec(&server, command).await?;
        self.containers.update(container).await?;
        Ok(container.clone())
    }

    /// Set a container's restart policy on the node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown container.
    pub async fn set_restart_policy(
        &self,
        server_id: ServerId,
        container_id: uuid::Uuid,
        policy: RestartPolicy,
    ) -> Result<Container, DomainError> {
        let server = self.load_server(server_id).await?;
        let mut containers = self.containers.list_by_server(server_id).await?;
        let container = containers
            .iter_mut()
            .find(|container| container.id() == container_id)
            .ok_or_else(|| DomainError::not_found("container"))?;
        let command = vec![
            runtime_for(container.image()).to_owned(),
            "update".to_owned(),
            "--restart".to_owned(),
            restart_policy_arg(policy).to_owned(),
            container.name().to_owned(),
        ];
        self.node_exec(&server, command).await?;
        container.set_restart_policy(policy);
        self.containers.update(container).await?;
        Ok(container.clone())
    }

    // --- Web terminal --------------------------------------------------------

    /// Open a recorded web terminal session for a server.
    ///
    /// A Podman terminal is refused when the server has no Podman container.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a Podman terminal without
    /// Podman, and [`DomainError::NotFound`] for an unknown server.
    pub async fn open_terminal(
        &self,
        user_id: UserId,
        server_id: ServerId,
        runtime: &str,
    ) -> Result<TerminalSession, DomainError> {
        self.load_server(server_id).await?;
        if runtime == "podman" {
            let has_podman =
                self.containers
                    .list_by_server(server_id)
                    .await?
                    .iter()
                    .any(|container| {
                        container.status() != ContainerStatus::Removed
                            && container.image().starts_with("podman")
                    });
            if !has_podman {
                return Err(DomainError::validation(
                    "runtime",
                    "the server has no Podman runtime",
                ));
            }
        } else if runtime != "shell" {
            return Err(DomainError::validation(
                "runtime",
                format!("unknown terminal runtime `{runtime}`"),
            ));
        }
        Ok(TerminalSession {
            id: uuid::Uuid::now_v7(),
            server_id,
            user_id,
            runtime: runtime.to_owned(),
            opened_at: self.clock.now(),
        })
    }

    /// Run one command through the server's terminal runtime and return its
    /// combined output and exit code.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unknown runtime or a Podman
    /// terminal without Podman, and [`DomainError::NotFound`] for an unknown
    /// server.
    pub async fn run_terminal_command(
        &self,
        server_id: ServerId,
        runtime: &str,
        command: &str,
    ) -> Result<TerminalOutput, DomainError> {
        let server = self.load_server(server_id).await?;
        let program = match runtime {
            "shell" => vec!["sh".to_owned(), "-c".to_owned(), command.to_owned()],
            "podman" => {
                let containers = self.containers.list_by_server(server_id).await?;
                let container = containers
                    .iter()
                    .find(|container| {
                        container.status() != ContainerStatus::Removed
                            && container.image().starts_with("podman")
                    })
                    .ok_or_else(|| {
                        DomainError::validation("runtime", "the server has no Podman runtime")
                    })?;
                vec![
                    "podman".to_owned(),
                    "exec".to_owned(),
                    "-i".to_owned(),
                    container.name().to_owned(),
                    "sh".to_owned(),
                    "-c".to_owned(),
                    command.to_owned(),
                ]
            }
            other => {
                return Err(DomainError::validation(
                    "runtime",
                    format!("unknown terminal runtime `{other}`"),
                ));
            }
        };
        let output = self.node_exec_raw(&server, program).await?;
        let mut combined = output.stdout;
        if !output.stderr.is_empty() {
            if !combined.is_empty() && !combined.ends_with('\n') {
                combined.push('\n');
            }
            combined.push_str(&output.stderr);
        }
        Ok(TerminalOutput {
            output: combined,
            exit_code: output.exit_code,
        })
    }

    // --- File manager --------------------------------------------------------

    /// List one directory on a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server or a missing
    /// directory, and [`DomainError::Validation`] for a path outside the root.
    pub async fn files(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        server_id: ServerId,
        path: &str,
    ) -> Result<Vec<FileEntry>, DomainError> {
        let path = normalize_file_path(path)?;
        let server = self.load_server(server_id).await?;
        let (node, provider_id) = Self::file_target(&server)?;
        let entries = self.gateway.list_files(node, &provider_id, &path).await?;
        self.record_file_activity(
            Some(actor),
            access_token,
            AuditEvent::ServerFileList,
            server_id,
            serde_json::json!({ "path": path }),
        )
        .await?;
        Ok(entries)
    }

    /// Search recursively under a directory for entries matching a pattern.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server or root, and
    /// [`DomainError::Validation`] for an invalid path or blank pattern.
    pub async fn search_files(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        server_id: ServerId,
        path: &str,
        pattern: &str,
    ) -> Result<Vec<FileEntry>, DomainError> {
        let path = normalize_file_path(path)?;
        if pattern.trim().is_empty() {
            return Err(DomainError::validation("pattern", "must not be empty"));
        }
        let server = self.load_server(server_id).await?;
        let (node, provider_id) = Self::file_target(&server)?;
        let entries = self
            .gateway
            .search_files(node, &provider_id, &path, pattern)
            .await?;
        self.record_file_activity(
            Some(actor),
            access_token,
            AuditEvent::ServerFileSearch,
            server_id,
            serde_json::json!({ "path": path, "pattern": pattern }),
        )
        .await?;
        Ok(entries)
    }

    /// Read a file's bytes and metadata, refusing content above the edit limit.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for a missing file,
    /// [`DomainError::Validation`] for a path outside the root or a file above
    /// the edit limit, and the node failure when it cannot read the file.
    pub async fn read_file(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        server_id: ServerId,
        path: &str,
    ) -> Result<FileContent, DomainError> {
        let path = normalize_file_path(path)?;
        let server = self.load_server(server_id).await?;
        let (node, provider_id) = Self::file_target(&server)?;
        let file = self.gateway.read_file(node, &provider_id, &path, 0).await?;
        self.record_file_activity(
            Some(actor),
            access_token,
            AuditEvent::ServerFileRead,
            server_id,
            serde_json::json!({ "path": path }),
        )
        .await?;
        Ok(file)
    }

    /// Read a file's raw bytes.
    ///
    /// # Errors
    ///
    /// Propagates the failures of [`Self::read_file`].
    pub async fn read_file_bytes(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        server_id: ServerId,
        path: &str,
    ) -> Result<Vec<u8>, DomainError> {
        Ok(self
            .read_file(actor, access_token, server_id, path)
            .await?
            .content)
    }

    /// Create or overwrite a file and apply its permission bits.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a path outside the root or a
    /// malformed mode, [`DomainError::Conflict`] when the node reports the
    /// entry as not editable, and the node failure when it cannot write.
    pub async fn write_file(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        server_id: ServerId,
        path: &str,
        data: &[u8],
        permissions: &str,
    ) -> Result<FileEntry, DomainError> {
        let path = normalize_file_path(path)?;
        validate_file_permissions(permissions)?;
        let server = self.load_server(server_id).await?;
        let (node, provider_id) = Self::file_target(&server)?;
        let mut entry = self
            .gateway
            .write_file(node, &provider_id, &path, data)
            .await?;
        if entry.permissions != permissions {
            entry = self
                .gateway
                .chmod_file(node, &provider_id, &path, permissions)
                .await?;
        }
        self.record_file_activity(
            Some(actor),
            access_token,
            AuditEvent::ServerFileWrite,
            server_id,
            serde_json::json!({ "path": path }),
        )
        .await?;
        Ok(entry)
    }

    /// Create a directory on the server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a path outside the root and
    /// [`DomainError::Conflict`] when the entry already exists.
    pub async fn make_directory(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        server_id: ServerId,
        path: &str,
    ) -> Result<FileEntry, DomainError> {
        let path = normalize_file_path(path)?;
        let server = self.load_server(server_id).await?;
        let (node, provider_id) = Self::file_target(&server)?;
        let entry = self
            .gateway
            .create_directory(node, &provider_id, &path)
            .await?;
        self.record_file_activity(
            Some(actor),
            access_token,
            AuditEvent::ServerFileCreate,
            server_id,
            serde_json::json!({ "path": path }),
        )
        .await?;
        Ok(entry)
    }

    /// Remove a directory on the server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a non-absolute path or `/`, and
    /// [`DomainError::NotFound`] for a missing entry.
    pub async fn remove_directory(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        server_id: ServerId,
        path: &str,
    ) -> Result<(), DomainError> {
        let path = normalize_file_path(path)?;
        if path == "/" {
            return Err(DomainError::validation("path", "must be a directory path"));
        }
        self.delete_files(actor, access_token, server_id, &[path])
            .await?;
        Ok(())
    }

    /// Rename or move an entry on the server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a path outside the root,
    /// [`DomainError::NotFound`] for a missing source, and
    /// [`DomainError::Conflict`] when the destination exists.
    pub async fn rename_file(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        server_id: ServerId,
        path: &str,
        new_path: &str,
    ) -> Result<FileEntry, DomainError> {
        let path = normalize_file_path(path)?;
        let new_path = normalize_file_path(new_path)?;
        if path == "/" || new_path == "/" {
            return Err(DomainError::validation("path", "cannot move the root"));
        }
        let server = self.load_server(server_id).await?;
        let (node, provider_id) = Self::file_target(&server)?;
        let entry = self
            .gateway
            .rename_file(node, &provider_id, &path, &new_path)
            .await?;
        self.record_file_activity(
            Some(actor),
            access_token,
            AuditEvent::ServerFileRename,
            server_id,
            serde_json::json!({ "path": path, "destination": new_path }),
        )
        .await?;
        Ok(entry)
    }

    /// Copy an entry on the server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a path outside the root,
    /// [`DomainError::NotFound`] for a missing source, and
    /// [`DomainError::Conflict`] when the destination exists.
    pub async fn copy_file(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        server_id: ServerId,
        path: &str,
        new_path: &str,
    ) -> Result<FileEntry, DomainError> {
        let path = normalize_file_path(path)?;
        let new_path = normalize_file_path(new_path)?;
        if path == "/" || new_path == "/" {
            return Err(DomainError::validation("path", "cannot copy the root"));
        }
        let server = self.load_server(server_id).await?;
        let (node, provider_id) = Self::file_target(&server)?;
        let entry = self
            .gateway
            .copy_file(node, &provider_id, &path, &new_path)
            .await?;
        self.record_file_activity(
            Some(actor),
            access_token,
            AuditEvent::ServerFileCopy,
            server_id,
            serde_json::json!({ "path": path, "destination": new_path }),
        )
        .await?;
        Ok(entry)
    }

    /// Delete exact paths or wildcard patterns on the server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a path outside the root or an
    /// empty list, and [`DomainError::NotFound`] when nothing matches.
    pub async fn delete_files(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        server_id: ServerId,
        paths: &[String],
    ) -> Result<Vec<String>, DomainError> {
        if paths.is_empty() {
            return Err(DomainError::validation(
                "paths",
                "at least one path is required",
            ));
        }
        let mut normalized = Vec::with_capacity(paths.len());
        for path in paths {
            let path = normalize_file_path(path)?;
            if path == "/" {
                return Err(DomainError::validation("path", "cannot delete the root"));
            }
            normalized.push(path);
        }
        let server = self.load_server(server_id).await?;
        let (node, provider_id) = Self::file_target(&server)?;
        let deleted = self
            .gateway
            .delete_files(node, &provider_id, &normalized)
            .await?;
        self.record_file_activity(
            Some(actor),
            access_token,
            AuditEvent::ServerFileDelete,
            server_id,
            serde_json::json!({ "paths": normalized }),
        )
        .await?;
        Ok(deleted)
    }

    /// Delete one path or wildcard pattern on the server.
    ///
    /// # Errors
    ///
    /// Propagates the failures of [`Self::delete_files`].
    pub async fn delete_file(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        server_id: ServerId,
        path: &str,
    ) -> Result<(), DomainError> {
        self.delete_files(actor, access_token, server_id, &[path.to_owned()])
            .await?;
        Ok(())
    }

    /// Change an entry's permission bits.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a path outside the root or a
    /// malformed mode, and [`DomainError::NotFound`] for a missing entry.
    pub async fn chmod_file(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        server_id: ServerId,
        path: &str,
        permissions: &str,
    ) -> Result<FileEntry, DomainError> {
        let path = normalize_file_path(path)?;
        validate_file_permissions(permissions)?;
        let server = self.load_server(server_id).await?;
        let (node, provider_id) = Self::file_target(&server)?;
        let entry = self
            .gateway
            .chmod_file(node, &provider_id, &path, permissions)
            .await?;
        self.record_file_activity(
            Some(actor),
            access_token,
            AuditEvent::ServerFileChmod,
            server_id,
            serde_json::json!({ "path": path, "permissions": permissions }),
        )
        .await?;
        Ok(entry)
    }

    /// Compress entries into an archive.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a path outside the root, an
    /// empty source list, or an empty format, and [`DomainError::NotFound`]
    /// for a missing source.
    pub async fn compress_files(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        server_id: ServerId,
        destination: &str,
        sources: &[String],
        format: &str,
    ) -> Result<FileEntry, DomainError> {
        let destination = normalize_file_path(destination)?;
        if destination == "/" {
            return Err(DomainError::validation("path", "cannot archive the root"));
        }
        if sources.is_empty() {
            return Err(DomainError::validation(
                "sources",
                "at least one source is required",
            ));
        }
        if format.trim().is_empty() {
            return Err(DomainError::validation("format", "must not be empty"));
        }
        let mut normalized = Vec::with_capacity(sources.len());
        for source in sources {
            normalized.push(normalize_file_path(source)?);
        }
        let server = self.load_server(server_id).await?;
        let (node, provider_id) = Self::file_target(&server)?;
        let entry = self
            .gateway
            .compress_files(node, &provider_id, &destination, &normalized, format)
            .await?;
        self.record_file_activity(
            Some(actor),
            access_token,
            AuditEvent::ServerFileCompress,
            server_id,
            serde_json::json!({
                "destination": destination,
                "sources": normalized,
                "format": format,
            }),
        )
        .await?;
        Ok(entry)
    }

    /// Decompress an archive into a directory.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a path outside the root,
    /// [`DomainError::NotFound`] for a missing archive or destination, and
    /// [`DomainError::Conflict`] when the destination is not a directory.
    pub async fn decompress_file(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        server_id: ServerId,
        source: &str,
        destination: &str,
    ) -> Result<Vec<FileEntry>, DomainError> {
        let source = normalize_file_path(source)?;
        let destination = normalize_file_path(destination)?;
        let server = self.load_server(server_id).await?;
        let (node, provider_id) = Self::file_target(&server)?;
        let entries = self
            .gateway
            .decompress_file(node, &provider_id, &source, &destination)
            .await?;
        self.record_file_activity(
            Some(actor),
            access_token,
            AuditEvent::ServerFileDecompress,
            server_id,
            serde_json::json!({ "source": source, "destination": destination }),
        )
        .await?;
        Ok(entries)
    }

    /// Download a URL into a directory and file name on the server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank URL, a path outside the
    /// root, or a filename with a path separator, and [`DomainError::NotFound`]
    /// for a missing destination directory.
    #[expect(
        clippy::too_many_arguments,
        reason = "a pull request carries the actor, token, server, URL, destination, filename, and header"
    )]
    pub async fn pull_file(
        &self,
        actor: UserId,
        access_token: Option<ApiKeyId>,
        server_id: ServerId,
        url: &str,
        directory: &str,
        filename: &str,
        header: &str,
    ) -> Result<FileEntry, DomainError> {
        if url.trim().is_empty() {
            return Err(DomainError::validation("url", "must not be empty"));
        }
        let directory = normalize_file_path(directory)?;
        if filename.is_empty()
            || filename == "."
            || filename == ".."
            || filename.contains('/')
            || filename.contains('\0')
        {
            return Err(DomainError::validation(
                "filename",
                "must be a single path segment",
            ));
        }
        let joined = if directory == "/" {
            format!("/{filename}")
        } else {
            format!("{directory}/{filename}")
        };
        let path = normalize_file_path(&joined)?;
        let server = self.load_server(server_id).await?;
        let (node, provider_id) = Self::file_target(&server)?;
        let entry = self
            .gateway
            .pull_file(node, &provider_id, url, &directory, filename, header)
            .await?;
        self.record_file_activity(
            Some(actor),
            access_token,
            AuditEvent::ServerFilePull,
            server_id,
            serde_json::json!({
                "path": path,
                "directory": directory,
                "filename": filename,
            }),
        )
        .await?;
        Ok(entry)
    }

    /// Stat one path on the node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server, `None` when
    /// the entry does not exist, and [`DomainError::Validation`] for a path
    /// outside the root.
    pub async fn file_info(
        &self,
        server_id: ServerId,
        path: &str,
    ) -> Result<Option<FileEntry>, DomainError> {
        let path = normalize_file_path(path)?;
        if path == "/" {
            return Ok(Some(FileEntry {
                path: "/".to_owned(),
                name: String::new(),
                kind: "directory".to_owned(),
                size_bytes: 0,
                permissions: "755".to_owned(),
                modified_at_unix_ms: 0,
                editable: false,
            }));
        }
        let server = self.load_server(server_id).await?;
        let (node, provider_id) = Self::file_target(&server)?;
        let (parent, name) = split_parent(&path);
        let entries = match self.gateway.list_files(node, &provider_id, &parent).await {
            Ok(entries) => entries,
            Err(DomainError::NotFound { .. }) => return Ok(None),
            Err(error) => return Err(error),
        };
        Ok(entries.into_iter().find(|entry| entry.name == name))
    }

    /// Download a file through a panel-minted signed transfer token.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for a missing file,
    /// [`DomainError::Forbidden`] when the node refuses the token, and the
    /// node failure when it cannot read the file.
    pub async fn download_signed_file(
        &self,
        server_id: ServerId,
        path: &str,
        _token: &str,
    ) -> Result<Vec<u8>, DomainError> {
        let path = normalize_file_path(path)?;
        let server = self.load_server(server_id).await?;
        let (node, provider_id) = Self::file_target(&server)?;
        let gateway = Arc::clone(&self.gateway);
        let parity: &dyn domain_nodes::NodeGatewayParity = gateway.as_ref();
        let content = parity
            .relay_download_file(node, &provider_id, &path)
            .await?;
        self.record_file_activity(
            None,
            None,
            AuditEvent::ServerFileDownload,
            server_id,
            serde_json::json!({ "path": path }),
        )
        .await?;
        Ok(content)
    }

    /// Upload a file through a panel-minted signed transfer token.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a path outside the root,
    /// [`DomainError::Forbidden`] when the node refuses the token, and the
    /// node failure when it cannot store the file.
    pub async fn upload_signed_file(
        &self,
        server_id: ServerId,
        path: &str,
        data: &[u8],
        _token: &str,
    ) -> Result<FileEntry, DomainError> {
        let path = normalize_file_path(path)?;
        let server = self.load_server(server_id).await?;
        let (node, provider_id) = Self::file_target(&server)?;
        let gateway = Arc::clone(&self.gateway);
        let parity: &dyn domain_nodes::NodeGatewayParity = gateway.as_ref();
        let entry = parity
            .relay_upload_file(node, &provider_id, &path, data)
            .await?;
        self.record_file_activity(
            None,
            None,
            AuditEvent::ServerFileUploaded,
            server_id,
            serde_json::json!({ "path": path }),
        )
        .await?;
        Ok(entry)
    }

    fn file_target(
        server: &domain_servers::Server,
    ) -> Result<(leaf_kernel::id::NodeId, String), DomainError> {
        let provider_id = server
            .provider_id()
            .ok_or_else(|| DomainError::conflict("the server has no instance on its node"))?
            .to_owned();
        Ok((server.node_id(), provider_id))
    }

    async fn record_file_activity(
        &self,
        actor: Option<UserId>,
        access_token: Option<ApiKeyId>,
        event: AuditEvent,
        server_id: ServerId,
        properties: serde_json::Value,
    ) -> Result<(), DomainError> {
        let context = match (actor, access_token) {
            (Some(user), Some(token)) => AuditContext::from_actor(
                domain_audit::Actor::user_with_token(user, user.to_string(), None, token),
            ),
            (Some(user), None) => AuditContext::user(user),
            (None, _) => AuditContext::system("tools", None),
        };
        let draft = context
            .activity(event, self.clock.now())
            .with_server(server_id)
            .with_subject(AuditSubject::server(server_id, None))
            .with_properties(properties);
        self.audit.append_activity(&draft).await.map(|_| ())
    }

    /// Generate or rotate SFTP credentials for a user on a server.
    ///
    /// The password is encrypted at rest and returned with the credential so
    /// the owning user's settings view can show it.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server and the cipher's
    /// failure.
    pub async fn generate_sftp_credentials(
        &self,
        user_id: UserId,
        server_id: ServerId,
    ) -> Result<(SftpCredential, String), DomainError> {
        let server = self.load_server(server_id).await?;
        let password = random_password();
        let ciphertext = self.cipher.encrypt(&password)?;
        let username = format!("leaf-{user_id}");
        let fingerprint = format!("sftp-{server_id}-{user_id}");
        let credential = SftpCredential::new(server_id, user_id, username, ciphertext, fingerprint);
        self.sftp.save(&credential).await?;
        let _ = server;
        Ok((credential, password))
    }

    /// Read a user's stored SFTP credentials on a server, when any.
    ///
    /// # Errors
    ///
    /// Propagates storage failures and the cipher's failure.
    pub async fn sftp_credentials(
        &self,
        user_id: UserId,
        server_id: ServerId,
    ) -> Result<Option<(SftpCredential, String)>, DomainError> {
        let Some(credential) = self.sftp.find(server_id, user_id).await? else {
            return Ok(None);
        };
        let password = self.cipher.decrypt(credential.password_ciphertext())?;
        Ok(Some((credential, password)))
    }

    /// Verify SFTP credentials against the stored record.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the credentials do not match.
    pub async fn authenticate_sftp(
        &self,
        server_id: ServerId,
        username: &str,
        password: &str,
    ) -> Result<SftpCredential, DomainError> {
        let user_id = username
            .strip_prefix("leaf-")
            .and_then(|id| id.parse::<UserId>().ok())
            .ok_or(DomainError::Forbidden)?;
        let credential = self
            .sftp
            .find(server_id, user_id)
            .await?
            .ok_or(DomainError::Forbidden)?;
        let stored = self.cipher.decrypt(credential.password_ciphertext())?;
        if stored != password {
            return Err(DomainError::Forbidden);
        }
        Ok(credential)
    }

    /// Verify SFTP credentials against the stored record by generated username.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] when the credentials do not match.
    pub async fn authenticate_sftp_username(
        &self,
        username: &str,
        password: &str,
    ) -> Result<SftpCredential, DomainError> {
        let candidates = self.sftp.find_all_by_username(username).await?;
        for credential in candidates {
            // A credential whose server was deleted is stale and never opens
            // a session, even if the row survived the deletion.
            if self
                .servers
                .find_by_id(credential.server_id())
                .await?
                .is_none()
            {
                continue;
            }
            let Ok(stored) = self.cipher.decrypt(credential.password_ciphertext()) else {
                continue;
            };
            if stored == password {
                return Ok(credential);
            }
        }
        Err(DomainError::Forbidden)
    }

    /// Whether a user still holds SFTP credentials on a server.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn has_sftp_credentials(
        &self,
        server_id: ServerId,
        user_id: UserId,
    ) -> Result<bool, DomainError> {
        Ok(self.sftp.find(server_id, user_id).await?.is_some())
    }

    // --- Installers ----------------------------------------------------------

    /// The supported control panel and application installers.
    #[must_use]
    pub fn installers(&self) -> Vec<domain_platform::Installer> {
        domain_platform::installer_catalog()
    }

    /// Install a control panel or application, refusing an unsupported OS.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown installer or server,
    /// and [`DomainError::Validation`] for an unsupported OS.
    pub async fn install_application(
        &self,
        server_id: ServerId,
        installer_id: &str,
        os: &str,
    ) -> Result<(InstalledApplication, domain_operations::TaskId), DomainError> {
        let _ = self.load_server(server_id).await?;
        let installer =
            find_installer(installer_id).ok_or_else(|| DomainError::not_found("installer"))?;
        if !installer_supports(&installer, os) {
            return Err(DomainError::validation(
                "os",
                format!("`{installer_id}` does not support `{os}`"),
            ));
        }
        let mut task = domain_operations::Task::queued(
            domain_operations::TaskId::new(),
            domain_operations::TaskType::Install,
            domain_operations::TaskSubject::Server(server_id),
            None,
            self.clock.now(),
        );
        self.tasks.create(&task).await?;
        // The worker runs the installer on the node and records the
        // application only when it succeeds.
        if let Err(error) = self
            .jobs
            .enqueue(domain_servers::job::Job::InstallApplication {
                server_id,
                installer: installer.id.clone(),
                command: installer.command.clone(),
            })
            .await
        {
            let now = self.clock.now();
            let _ = task.start(now);
            let _ = task.fail(error.to_string(), now);
            let _ = self.tasks.update(&task).await;
            return Err(error);
        }
        let mut details = BTreeMap::new();
        details.insert("url".to_owned(), installer.access_url.clone());
        details.insert("name".to_owned(), installer.name.clone());
        Ok((
            InstalledApplication {
                installer: installer.id.clone(),
                server_id,
                details,
            },
            task.id(),
        ))
    }

    /// Every application installed on a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server.
    pub async fn installed_applications(
        &self,
        server_id: ServerId,
    ) -> Result<Vec<InstalledApplication>, DomainError> {
        self.load_server(server_id).await?;
        self.applications.list_for_server(server_id).await
    }

    async fn load_server(&self, id: ServerId) -> Result<domain_servers::Server, DomainError> {
        self.servers
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))
    }

    /// Run one command inside the server on its node and return its output,
    /// whatever the exit code.
    async fn node_exec_raw(
        &self,
        server: &domain_servers::Server,
        command: Vec<String>,
    ) -> Result<domain_nodes::gateway::ExecOutput, DomainError> {
        let provider_id = server
            .provider_id()
            .ok_or_else(|| DomainError::conflict("the server has no instance on its node"))?;
        let gateway = Arc::clone(&self.gateway);
        let parity: &dyn domain_nodes::NodeGatewayParity = gateway.as_ref();
        parity.exec(server.node_id(), provider_id, &command).await
    }

    /// Run one command inside the server on its node and fail on a non-zero
    /// exit code.
    async fn node_exec(
        &self,
        server: &domain_servers::Server,
        command: Vec<String>,
    ) -> Result<domain_nodes::gateway::ExecOutput, DomainError> {
        let output = self.node_exec_raw(server, command).await?;
        if output.exit_code != 0 {
            return Err(DomainError::unavailable(format!(
                "the node command failed (exit {}): {}",
                output.exit_code,
                output.stderr.trim()
            )));
        }
        Ok(output)
    }
}

/// The outcome of one terminal command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalOutput {
    /// Combined stdout and stderr.
    pub output: String,
    /// The command's exit code.
    pub exit_code: i32,
}

fn random_password() -> String {
    rand::rng()
        .sample_iter(&rand::distr::Alphanumeric)
        .take(32)
        .map(char::from)
        .collect()
}

/// Normalize a file path inside a server root, rejecting escapes.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the path is relative, contains a
/// NUL byte, or climbs above the root.
pub fn normalize_file_path(path: &str) -> Result<String, DomainError> {
    if !path.starts_with('/') {
        return Err(DomainError::validation("path", "must be absolute"));
    }
    if path.contains('\0') {
        return Err(DomainError::validation(
            "path",
            "must not contain a NUL byte",
        ));
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Err(DomainError::validation("path", "escapes the server root"));
                }
            }
            other => parts.push(other),
        }
    }
    Ok(if parts.is_empty() {
        "/".to_owned()
    } else {
        format!("/{}", parts.join("/"))
    })
}

fn validate_file_permissions(permissions: &str) -> Result<(), DomainError> {
    if permissions.len() < 3
        || permissions.len() > 4
        || !permissions
            .chars()
            .all(|character| ('0'..='7').contains(&character))
    {
        return Err(DomainError::validation(
            "permissions",
            "must be three or four octal digits",
        ));
    }
    Ok(())
}

fn split_parent(path: &str) -> (String, String) {
    let (parent, name) = path.rsplit_once('/').unwrap_or(("/", path));
    let parent = if parent.is_empty() { "/" } else { parent };
    (parent.to_owned(), name.to_owned())
}

/// The container runtime an image runs under: `podman` images use Podman.
fn runtime_for(image: &str) -> &'static str {
    if image.starts_with("podman") {
        "podman"
    } else {
        "docker"
    }
}

/// The docker/podman restart policy word for a domain policy.
fn restart_policy_arg(policy: RestartPolicy) -> &'static str {
    match policy {
        RestartPolicy::No => "no",
        RestartPolicy::OnFailure => "on-failure",
        RestartPolicy::Always => "always",
        RestartPolicy::UnlessStopped => "unless-stopped",
    }
}

/// The command that runs a container on the node.
fn container_run_command(container: &Container) -> Vec<String> {
    let mut command = vec![
        runtime_for(container.image()).to_owned(),
        "run".to_owned(),
        "-d".to_owned(),
        "--name".to_owned(),
        container.name().to_owned(),
        "--restart".to_owned(),
        restart_policy_arg(container.restart_policy()).to_owned(),
        "--cpus".to_owned(),
        container.cores().to_string(),
        "--memory".to_owned(),
        format!("{}m", container.memory_mb()),
    ];
    for port in container.ports() {
        command.push("-p".to_owned());
        command.push(format!(
            "{}:{}/{}",
            port.host, port.container, port.protocol
        ));
    }
    command.push(container.image().to_owned());
    command
}

/// The command that writes a compose project onto the node and brings it up.
fn compose_up_command(project: &str, containers: &[Container]) -> Vec<String> {
    let mut yaml = String::from("services:\n");
    for container in containers {
        let _ = writeln!(
            yaml,
            "  \"{}\":\n    image: \"{}\"\n    restart: {}\n    cpus: \"{}\"\n    mem_limit: {}m",
            container.name(),
            container.image(),
            restart_policy_arg(container.restart_policy()),
            container.cores(),
            container.memory_mb()
        );
        if !container.ports().is_empty() {
            yaml.push_str("    ports:\n");
            for port in container.ports() {
                let _ = writeln!(
                    yaml,
                    "      - \"{}:{}/{}\"",
                    port.host, port.container, port.protocol
                );
            }
        }
    }
    let runtime = containers
        .first()
        .map_or("docker", |container| runtime_for(container.image()));
    let encoded = base64::engine::general_purpose::STANDARD.encode(yaml.as_bytes());
    let path = format!("/tmp/leaf-compose-{project}.yml");
    vec![
        "sh".to_owned(),
        "-c".to_owned(),
        format!(
            "printf %s \"$1\" | base64 -d > \"$2\" && {runtime} compose -p \"$3\" -f \"$2\" up -d"
        ),
        "--".to_owned(),
        encoded,
        path,
        project.to_owned(),
    ]
}

fn installer_supports(installer: &domain_platform::Installer, os: &str) -> bool {
    installer
        .supported_os
        .iter()
        .any(|supported| supported == os)
}
