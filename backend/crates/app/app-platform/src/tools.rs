//! `VirtAI` settings, per-user overrides, VPS tools, and installer use cases.

use base64::Engine as _;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::Arc;

use domain_platform::{
    ApplicationStore, ComposeProject, Container, ContainerStatus, ContainerStore, FileEntry,
    FileStore, InstalledApplication, RestartPolicy, SftpCredential, SftpCredentialStore,
    TerminalSession, VirtAiOverride, VirtAiSettings, VirtAiStore, find_installer,
};
use domain_servers::ServerRepository;
use leaf_kernel::cipher::SecretCipher;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};
use rand::RngExt as _;

/// , VPS tools, and installer use cases over their ports.
pub struct ToolsService {
    containers: Arc<dyn ContainerStore>,
    files: Arc<dyn FileStore>,
    sftp: Arc<dyn SftpCredentialStore>,
    applications: Arc<dyn ApplicationStore>,
    virtai: Arc<dyn VirtAiStore>,
    servers: Arc<dyn ServerRepository>,
    cipher: Arc<dyn SecretCipher>,
    clock: Arc<dyn Clock>,
    gateway: Arc<dyn domain_nodes::NodeGateway>,
    tasks: Arc<dyn domain_operations::TaskRepository>,
    jobs: Arc<dyn domain_servers::JobQueue>,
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
        files: Arc<dyn FileStore>,
        sftp: Arc<dyn SftpCredentialStore>,
        applications: Arc<dyn ApplicationStore>,
        virtai: Arc<dyn VirtAiStore>,
        servers: Arc<dyn ServerRepository>,
        cipher: Arc<dyn SecretCipher>,
        clock: Arc<dyn Clock>,
        gateway: Arc<dyn domain_nodes::NodeGateway>,
        tasks: Arc<dyn domain_operations::TaskRepository>,
        jobs: Arc<dyn domain_servers::JobQueue>,
    ) -> Self {
        Self {
            containers,
            files,
            sftp,
            applications,
            virtai,
            servers,
            cipher,
            clock,
            gateway,
            tasks,
            jobs,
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
    /// Returns [`DomainError::NotFound`] for an unknown server and
    /// [`DomainError::Validation`] for a non-absolute path.
    pub async fn files(
        &self,
        server_id: ServerId,
        path: &str,
    ) -> Result<Vec<FileEntry>, DomainError> {
        if !path.starts_with('/') {
            return Err(DomainError::validation("path", "must be absolute"));
        }
        let server = self.load_server(server_id).await?;
        let output = self
            .node_exec(
                &server,
                vec![
                    "sh".to_owned(),
                    "-c".to_owned(),
                    LIST_FILES_SCRIPT.to_owned(),
                    "--".to_owned(),
                    path.to_owned(),
                ],
            )
            .await?;
        Ok(parse_listing(&output.stdout))
    }

    /// Upload a file at an absolute path, in chunks under the argv limit.
    ///
    /// # Errors
    ///
    /// Returns the domain validation from [`FileEntry::new`].
    pub async fn upload_file(
        &self,
        server_id: ServerId,
        path: String,
        content: String,
        permissions: String,
    ) -> Result<FileEntry, DomainError> {
        let size_bytes = u64::try_from(content.len()).unwrap_or(u64::MAX);
        let entry = FileEntry::new(
            path.clone(),
            false,
            size_bytes,
            permissions.clone(),
            Some(content.clone()),
        )?;
        self.write_file_bytes(server_id, &path, content.as_bytes(), &permissions)
            .await?;
        self.files.create(server_id, &entry).await?;
        Ok(entry)
    }

    /// Write raw bytes to a file on the node, in chunks under the argv limit.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a non-absolute path or
    /// malformed permissions, and the node failure when a chunk fails.
    pub async fn write_file_bytes(
        &self,
        server_id: ServerId,
        path: &str,
        data: &[u8],
        permissions: &str,
    ) -> Result<(), DomainError> {
        let server = self.load_server(server_id).await?;
        FileEntry::new(path.to_owned(), false, 0, permissions.to_owned(), None)?;
        let mut chunks = data.chunks(UPLOAD_CHUNK_BYTES).peekable();
        if chunks.peek().is_none() {
            self.node_exec(
                &server,
                vec![
                    "sh".to_owned(),
                    "-c".to_owned(),
                    "printf '' > \"$1\" && chmod \"$2\" \"$1\"".to_owned(),
                    "--".to_owned(),
                    path.to_owned(),
                    permissions.to_owned(),
                ],
            )
            .await?;
        } else {
            let mut first = true;
            for chunk in chunks {
                let encoded = base64::engine::general_purpose::STANDARD.encode(chunk);
                let script = if first {
                    "printf %s \"$1\" | base64 -d > \"$2\" && chmod \"$3\" \"$2\""
                } else {
                    "printf %s \"$1\" | base64 -d >> \"$2\""
                };
                let mut command = vec![
                    "sh".to_owned(),
                    "-c".to_owned(),
                    script.to_owned(),
                    "--".to_owned(),
                    encoded,
                    path.to_owned(),
                ];
                if first {
                    command.push(permissions.to_owned());
                    first = false;
                }
                self.node_exec(&server, command).await?;
            }
        }
        Ok(())
    }

    /// Read raw bytes from a file on the node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a non-absolute path and the node
    /// failure when the file cannot be read.
    pub async fn read_file_bytes(
        &self,
        server_id: ServerId,
        path: &str,
    ) -> Result<Vec<u8>, DomainError> {
        let encoded = self.download_file(server_id, path).await?;
        base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|error| {
                DomainError::unavailable(format!("the file content is not base64: {error}"))
            })
    }

    /// Stat one path on the node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server and
    /// [`DomainError::Validation`] for a non-absolute path.
    pub async fn file_info(
        &self,
        server_id: ServerId,
        path: &str,
    ) -> Result<Option<FileEntry>, DomainError> {
        if !path.starts_with('/') {
            return Err(DomainError::validation("path", "must be absolute"));
        }
        let server = self.load_server(server_id).await?;
        self.stat_path(&server, path).await
    }

    /// Create a directory (and parents) on the node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a non-absolute path.
    pub async fn make_directory(&self, server_id: ServerId, path: &str) -> Result<(), DomainError> {
        if !path.starts_with('/') {
            return Err(DomainError::validation("path", "must be absolute"));
        }
        let server = self.load_server(server_id).await?;
        self.node_exec(
            &server,
            vec![
                "mkdir".to_owned(),
                "-p".to_owned(),
                "--".to_owned(),
                path.to_owned(),
            ],
        )
        .await?;
        Ok(())
    }

    /// Remove an empty directory on the node.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a non-absolute path or `/`.
    pub async fn remove_directory(
        &self,
        server_id: ServerId,
        path: &str,
    ) -> Result<(), DomainError> {
        if !path.starts_with('/') || path == "/" {
            return Err(DomainError::validation("path", "must be a directory path"));
        }
        let server = self.load_server(server_id).await?;
        self.node_exec(
            &server,
            vec!["rmdir".to_owned(), "--".to_owned(), path.to_owned()],
        )
        .await?;
        Ok(())
    }

    /// Read a file's content from the server as compact base64.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server and
    /// [`DomainError::Validation`] for a non-absolute path.
    pub async fn download_file(
        &self,
        server_id: ServerId,
        path: &str,
    ) -> Result<String, DomainError> {
        if !path.starts_with('/') {
            return Err(DomainError::validation("path", "must be absolute"));
        }
        let server = self.load_server(server_id).await?;
        let output = self
            .node_exec(
                &server,
                vec![
                    "sh".to_owned(),
                    "-c".to_owned(),
                    "base64 < \"$1\"".to_owned(),
                    "--".to_owned(),
                    path.to_owned(),
                ],
            )
            .await?;
        Ok(output
            .stdout
            .chars()
            .filter(|character| !character.is_whitespace())
            .collect())
    }

    /// Rename a file on the node; a stored record is moved with it.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a non-absolute path.
    pub async fn rename_file(
        &self,
        server_id: ServerId,
        path: &str,
        new_path: String,
    ) -> Result<FileEntry, DomainError> {
        if !path.starts_with('/') || !new_path.starts_with('/') {
            return Err(DomainError::validation("path", "must be absolute"));
        }
        let server = self.load_server(server_id).await?;
        self.node_exec(
            &server,
            vec![
                "mv".to_owned(),
                "--".to_owned(),
                path.to_owned(),
                new_path.clone(),
            ],
        )
        .await?;
        let mut entry = self
            .stat_path(&server, &new_path)
            .await?
            .unwrap_or(FileEntry::new(
                new_path.clone(),
                false,
                0,
                "644".to_owned(),
                None,
            )?);
        entry.path = new_path;
        let stored = self.files.list_for_server(server_id).await?;
        if let Some((id, _)) = stored.into_iter().find(|(_, entry)| entry.path == path) {
            self.files.update(id, &entry).await?;
        } else {
            self.files.create(server_id, &entry).await?;
        }
        Ok(entry)
    }

    /// Change a file's permissions on the node.
    ///
    /// # Errors
    ///
    /// Returns the domain validation for a malformed mode or non-absolute path.
    pub async fn chmod_file(
        &self,
        server_id: ServerId,
        path: &str,
        permissions: String,
    ) -> Result<FileEntry, DomainError> {
        let fallback = FileEntry::new(path.to_owned(), false, 0, permissions.clone(), None)?;
        let server = self.load_server(server_id).await?;
        self.node_exec(
            &server,
            vec![
                "chmod".to_owned(),
                permissions.clone(),
                "--".to_owned(),
                path.to_owned(),
            ],
        )
        .await?;
        let entry = self.stat_path(&server, path).await?.unwrap_or(fallback);
        let stored = self.files.list_for_server(server_id).await?;
        if let Some((id, _)) = stored.into_iter().find(|(_, stored)| stored.path == path) {
            self.files.update(id, &entry).await?;
        } else {
            self.files.create(server_id, &entry).await?;
        }
        Ok(entry)
    }

    /// Delete a file on the node; a stored record is removed with it.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a non-absolute path or `/`.
    pub async fn delete_file(&self, server_id: ServerId, path: &str) -> Result<(), DomainError> {
        if !path.starts_with('/') || path == "/" {
            return Err(DomainError::validation("path", "must be a file path"));
        }
        let server = self.load_server(server_id).await?;
        self.node_exec(
            &server,
            vec![
                "rm".to_owned(),
                "-rf".to_owned(),
                "--".to_owned(),
                path.to_owned(),
            ],
        )
        .await?;
        let stored = self.files.list_for_server(server_id).await?;
        if let Some((id, _)) = stored.into_iter().find(|(_, entry)| entry.path == path) {
            self.files.delete(id).await?;
        }
        Ok(())
    }

    async fn stat_path(
        &self,
        server: &domain_servers::Server,
        path: &str,
    ) -> Result<Option<FileEntry>, DomainError> {
        let output = self
            .node_exec(
                server,
                vec![
                    "sh".to_owned(),
                    "-c".to_owned(),
                    "stat -c \"%F|%s|%a|%n\" -- \"$1\" 2>/dev/null || true".to_owned(),
                    "--".to_owned(),
                    path.to_owned(),
                ],
            )
            .await?;
        Ok(parse_listing(&output.stdout).into_iter().next())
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

/// The shell loop that renders one directory listing as `kind|size|mode|path`.
const LIST_FILES_SCRIPT: &str =
    r#"for f in "$1"/* "$1"/.[!.]*; do [ -e "$f" ] || continue; stat -c "%F|%s|%a|%n" "$f"; done"#;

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

/// How much file content one upload command carries; base64 keeps it well
/// under the kernel's per-argument limit.
const UPLOAD_CHUNK_BYTES: usize = 32 * 1024;

/// Parse `kind|size|mode|path` lines from a `stat` listing into entries.
fn parse_listing(stdout: &str) -> Vec<FileEntry> {
    let mut entries = Vec::new();
    for line in stdout.lines() {
        let mut fields = line.splitn(4, '|');
        let (Some(kind), Some(size), Some(mode), Some(path)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let Ok(entry) = FileEntry::new(
            path.to_owned(),
            kind.contains("directory"),
            size.parse::<u64>().unwrap_or(0),
            mode.to_owned(),
            None,
        ) else {
            continue;
        };
        entries.push(entry);
    }
    entries
}

fn installer_supports(installer: &domain_platform::Installer, os: &str) -> bool {
    installer
        .supported_os
        .iter()
        .any(|supported| supported == os)
}
