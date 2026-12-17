//! VPS tools: container manager, file manager, SFTP credentials, and
//! application installers.

use std::collections::BTreeMap;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The container runtime a server exposes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContainerRuntime {
    /// Docker.
    Docker,
    /// Podman.
    Podman,
}

impl ContainerRuntime {
    /// The wire form of the runtime.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Docker => "docker",
            Self::Podman => "podman",
        }
    }
}

/// A port mapping published by a container.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortMapping {
    /// The host port, 1 to 65535.
    pub host: u16,
    /// The container port, 1 to 65535.
    pub container: u16,
    /// `tcp` or `udp`.
    pub protocol: String,
}

impl PortMapping {
    /// Build a validated port mapping.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a port is zero or the protocol
    /// is not `tcp` or `udp`.
    pub fn new(host: u16, container: u16, protocol: String) -> Result<Self, DomainError> {
        if host == 0 || container == 0 {
            return Err(DomainError::validation(
                "port",
                "must be between 1 and 65535",
            ));
        }
        if protocol != "tcp" && protocol != "udp" {
            return Err(DomainError::validation("protocol", "must be tcp or udp"));
        }
        Ok(Self {
            host,
            container,
            protocol,
        })
    }
}

/// How a container restarts when it exits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RestartPolicy {
    /// Never restart.
    No,
    /// Restart on failure.
    OnFailure,
    /// Always restart.
    Always,
    /// Restart unless stopped explicitly.
    UnlessStopped,
}

impl RestartPolicy {
    /// The wire form.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::No => "no",
            Self::OnFailure => "on_failure",
            Self::Always => "always",
            Self::UnlessStopped => "unless_stopped",
        }
    }

    /// Parse a policy name.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unknown policy.
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        match text {
            "no" => Ok(Self::No),
            "on_failure" => Ok(Self::OnFailure),
            "always" => Ok(Self::Always),
            "unless_stopped" => Ok(Self::UnlessStopped),
            other => Err(DomainError::validation(
                "restart_policy",
                format!("unknown restart policy `{other}`"),
            )),
        }
    }
}

/// Where a container stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContainerStatus {
    /// Created but not started.
    Created,
    /// Running.
    Running,
    /// Stopped.
    Stopped,
    /// Removed.
    Removed,
}

impl ContainerStatus {
    /// The wire form.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Running => "running",
            Self::Stopped => "stopped",
            Self::Removed => "removed",
        }
    }
}

/// One container on a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Container {
    id: Uuid,
    server_id: ServerId,
    name: String,
    image: String,
    ports: Vec<PortMapping>,
    cores: u32,
    memory_mb: u64,
    restart_policy: RestartPolicy,
    status: ContainerStatus,
}

impl Container {
    /// Create a container after checking it against the server's allocation and
    /// the ports already in use.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank name or image or a quota
    /// above the server's allocation, and [`DomainError::Conflict`] for a
    /// duplicate name or host port.
    #[expect(
        clippy::too_many_arguments,
        reason = "a container definition is one value"
    )]
    pub fn new(
        server_id: ServerId,
        name: String,
        image: String,
        ports: Vec<PortMapping>,
        cores: u32,
        memory_mb: u64,
        restart_policy: RestartPolicy,
        existing: &[Container],
        server_cores: u32,
        server_memory_mb: u64,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        if image.trim().is_empty() {
            return Err(DomainError::validation("image", "blank"));
        }
        if cores == 0 || memory_mb == 0 {
            return Err(DomainError::validation(
                "quota",
                "cores and memory must be positive",
            ));
        }
        if cores > server_cores || memory_mb > server_memory_mb {
            return Err(DomainError::validation(
                "quota",
                "the container exceeds the server's allocation",
            ));
        }
        if existing
            .iter()
            .any(|container| container.status != ContainerStatus::Removed && container.name == name)
        {
            return Err(DomainError::conflict(
                "a container with this name already exists on the server",
            ));
        }
        for port in &ports {
            if existing.iter().any(|container| {
                container.status != ContainerStatus::Removed
                    && container
                        .ports
                        .iter()
                        .any(|used| used.host == port.host && used.protocol == port.protocol)
            }) {
                return Err(DomainError::conflict(format!(
                    "host port {} is already mapped",
                    port.host
                )));
            }
        }
        Ok(Self {
            id: Uuid::now_v7(),
            server_id,
            name,
            image,
            ports,
            cores,
            memory_mb,
            restart_policy,
            status: ContainerStatus::Created,
        })
    }

    /// The container id.
    #[must_use]
    pub fn id(&self) -> Uuid {
        self.id
    }

    /// The server that hosts it.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.server_id
    }

    /// The container name, unique per server.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The image it runs.
    #[must_use]
    pub fn image(&self) -> &str {
        &self.image
    }

    /// The published ports.
    #[must_use]
    pub fn ports(&self) -> &[PortMapping] {
        &self.ports
    }

    /// CPU cores granted.
    #[must_use]
    pub fn cores(&self) -> u32 {
        self.cores
    }

    /// Memory granted, in megabytes.
    #[must_use]
    pub fn memory_mb(&self) -> u64 {
        self.memory_mb
    }

    /// The restart policy.
    #[must_use]
    pub fn restart_policy(&self) -> RestartPolicy {
        self.restart_policy
    }

    /// The current status.
    #[must_use]
    pub fn status(&self) -> ContainerStatus {
        self.status
    }

    /// Start the container.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when it was removed.
    pub fn start(&mut self) -> Result<(), DomainError> {
        if self.status == ContainerStatus::Removed {
            return Err(DomainError::conflict("the container was removed"));
        }
        self.status = ContainerStatus::Running;
        Ok(())
    }

    /// Stop the container.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when it was removed.
    pub fn stop(&mut self) -> Result<(), DomainError> {
        if self.status == ContainerStatus::Removed {
            return Err(DomainError::conflict("the container was removed"));
        }
        self.status = ContainerStatus::Stopped;
        Ok(())
    }

    /// Remove the container.
    pub fn remove(&mut self) {
        self.status = ContainerStatus::Removed;
    }

    /// Change the restart policy.
    pub fn set_restart_policy(&mut self, policy: RestartPolicy) {
        self.restart_policy = policy;
    }
}

/// A parsed docker-compose project, validated to have at least one service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposeProject {
    name: String,
    services: Vec<ComposeService>,
}

/// One service inside a compose file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposeService {
    /// The service name.
    pub name: String,
    /// The image to run.
    pub image: String,
    /// Published ports.
    pub ports: Vec<PortMapping>,
    /// CPU cores requested.
    pub cores: u32,
    /// Memory requested, in megabytes.
    pub memory_mb: u64,
}

impl ComposeProject {
    /// Build a validated compose project.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the project has no services or
    /// a service has no image.
    pub fn new(name: String, services: Vec<ComposeService>) -> Result<Self, DomainError> {
        if name.trim().is_empty()
            || !name.chars().all(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '-' | '_')
            })
        {
            return Err(DomainError::validation(
                "name",
                "the project name must be letters, digits, dashes or underscores",
            ));
        }
        if services.is_empty() {
            return Err(DomainError::validation(
                "services",
                "a compose project needs at least one service",
            ));
        }
        for service in &services {
            if service.image.trim().is_empty() {
                return Err(DomainError::validation(
                    "image",
                    format!("service `{}` has no image", service.name),
                ));
            }
        }
        Ok(Self { name, services })
    }

    /// Parse a minimal YAML compose document.
    ///
    /// The document must contain a `services:` mapping with at least one entry
    /// carrying an `image:`. A document without a services section is refused.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the document has no services or
    /// cannot be read.
    pub fn parse_yaml(name: String, document: &str) -> Result<Self, DomainError> {
        let mut in_services = false;
        let mut current: Option<ComposeService> = None;
        let mut services = Vec::new();
        for raw in document.lines() {
            let line = raw.trim_end();
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let indent = line.len() - line.trim_start().len();
            if indent == 0 {
                if let Some(service) = current.take() {
                    services.push(service);
                }
                in_services = trimmed == "services:";
                continue;
            }
            if !in_services {
                continue;
            }
            if indent == 2 && trimmed.ends_with(':') {
                if let Some(service) = current.take() {
                    services.push(service);
                }
                current = Some(ComposeService {
                    name: trimmed.trim_end_matches(':').to_owned(),
                    image: String::new(),
                    ports: Vec::new(),
                    cores: 0,
                    memory_mb: 0,
                });
                continue;
            }
            if let Some(service) = current.as_mut() {
                if let Some(value) = trimmed.strip_prefix("image:") {
                    value
                        .trim()
                        .trim_matches('"')
                        .clone_into(&mut service.image);
                } else if let Some(value) = trimmed.strip_prefix("cpus:") {
                    service.cores = value
                        .trim()
                        .parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite() && *v >= 0.0 && *v <= f64::from(u32::MAX))
                        .map_or(0, |v| {
                            #[expect(
                                clippy::cast_possible_truncation,
                                clippy::cast_sign_loss,
                                reason = "filtered to the u32 range"
                            )]
                            (v.ceil() as u32)
                        });
                } else if let Some(value) = trimmed.strip_prefix("mem_limit:") {
                    service.memory_mb = value.trim().parse().unwrap_or(0);
                } else if let Some(value) = trimmed.strip_prefix("- \"")
                    && let Some(mapping) = parse_port_mapping(value)
                {
                    service.ports.push(mapping);
                }
            }
        }
        if let Some(service) = current.take() {
            services.push(service);
        }
        Self::new(name, services)
    }

    /// The project name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The services.
    #[must_use]
    pub fn services(&self) -> &[ComposeService] {
        &self.services
    }
}

fn parse_port_mapping(text: &str) -> Option<PortMapping> {
    let cleaned = text.trim_end_matches('"');
    let (host, container) = cleaned.split_once(':')?;
    let host = host.parse::<u16>().ok()?;
    let container = container.parse::<u16>().ok()?;
    PortMapping::new(host, container, "tcp".to_owned()).ok()
}

/// One entry in a server's file manager.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    /// The absolute path.
    pub path: String,
    /// Whether it is a directory.
    pub is_dir: bool,
    /// Size in bytes; zero for directories.
    pub size_bytes: u64,
    /// Permission bits, as octal text (`644`, `755`).
    pub permissions: String,
    /// The content for files, when uploaded.
    #[serde(default)]
    pub content: Option<String>,
}

impl FileEntry {
    /// Build a file entry.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a relative or blank path or a
    /// permissions string that is not 3 or 4 octal digits.
    pub fn new(
        path: String,
        is_dir: bool,
        size_bytes: u64,
        permissions: String,
        content: Option<String>,
    ) -> Result<Self, DomainError> {
        if !path.starts_with('/') {
            return Err(DomainError::validation("path", "must be absolute"));
        }
        if permissions.len() < 3
            || permissions.len() > 4
            || !permissions.chars().all(|c| ('0'..='7').contains(&c))
        {
            return Err(DomainError::validation(
                "permissions",
                "must be octal digits",
            ));
        }
        Ok(Self {
            path,
            is_dir,
            size_bytes,
            permissions,
            content,
        })
    }

    /// Change the permission bits.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a malformed mode.
    pub fn set_permissions(&mut self, permissions: String) -> Result<(), DomainError> {
        if permissions.len() < 3
            || permissions.len() > 4
            || !permissions.chars().all(|c| ('0'..='7').contains(&c))
        {
            return Err(DomainError::validation(
                "permissions",
                "must be octal digits",
            ));
        }
        self.permissions = permissions;
        Ok(())
    }
}

/// Credentials generated for a server's SFTP access.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SftpCredential {
    server_id: ServerId,
    user_id: UserId,
    username: String,
    password_ciphertext: String,
    fingerprint: String,
}

impl SftpCredential {
    /// Build SFTP credentials for a user on a server.
    #[must_use]
    pub fn new(
        server_id: ServerId,
        user_id: UserId,
        username: String,
        password_ciphertext: String,
        fingerprint: String,
    ) -> Self {
        Self {
            server_id,
            user_id,
            username,
            password_ciphertext,
            fingerprint,
        }
    }

    /// The server the credentials are rooted at.
    #[must_use]
    pub fn server_id(&self) -> ServerId {
        self.server_id
    }

    /// The account the credentials belong to.
    #[must_use]
    pub fn user_id(&self) -> UserId {
        self.user_id
    }

    /// The SFTP username.
    #[must_use]
    pub fn username(&self) -> &str {
        &self.username
    }

    /// The encrypted password.
    #[must_use]
    pub fn password_ciphertext(&self) -> &str {
        &self.password_ciphertext
    }

    /// The credential fingerprint, which is what reads return.
    #[must_use]
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }
}

/// A control panel or application that can be installed on a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Installer {
    /// The installer slug.
    pub id: String,
    /// The display name.
    pub name: String,
    /// Whether it is a control panel (`panel`) or one-click app (`app`).
    pub kind: String,
    /// The operating systems it supports.
    pub supported_os: Vec<String>,
    /// Access details reported after installation.
    pub access_url: String,
    /// The shell command the node runs to install it.
    pub command: String,
}

/// The catalog of supported installers.
#[must_use]
pub fn installer_catalog() -> Vec<Installer> {
    let panels = [
        (
            "cpanel",
            "cPanel",
            "cd /home && curl -o latest -L https://securedownloads.cpanel.net/latest && sh latest",
        ),
        (
            "plesk",
            "Plesk",
            "curl -sS https://autoinstall.plesk.com/plesk-installer -o /tmp/plesk-installer && sh /tmp/plesk-installer --silent --all-versions",
        ),
        (
            "cwp",
            "CWP",
            "curl -sS https://centos-webpanel.com/cwp-el9-latest -o /tmp/cwp.sh && sh /tmp/cwp.sh",
        ),
        (
            "interworx",
            "InterWorx",
            "curl -sS https://updates.interworx.com/iworx/sbin/iworx-installer.sh -o /tmp/iworx.sh && sh /tmp/iworx.sh",
        ),
        (
            "ispconfig",
            "ISPConfig",
            "curl -sS https://www.ispconfig.org/downloads/ISPConfig-3-stable.tar.gz -o /tmp/ispconfig.tar.gz && tar -xzf /tmp/ispconfig.tar.gz -C /tmp && php /tmp/ispconfig3_install/install/install.php",
        ),
        (
            "webmin",
            "Webmin",
            "curl -sS https://download.webmin.com/download/Webmin-Install-Script/webmin-setup-repo.sh -o /tmp/webmin.sh && sh /tmp/webmin.sh",
        ),
        (
            "vestacp",
            "VestaCP",
            "curl -sS https://raw.githubusercontent.com/serghey-rodin/vesta/master/install/vst-install.sh -o /tmp/vesta.sh && sh /tmp/vesta.sh",
        ),
    ];
    let apps = [
        (
            "wordpress",
            "WordPress",
            "DEBIAN_FRONTEND=noninteractive apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y wordpress",
        ),
        (
            "joomla",
            "Joomla",
            "DEBIAN_FRONTEND=noninteractive apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y joomla3",
        ),
        (
            "mattermost",
            "Mattermost",
            "curl -sS https://deb.packages.mattermost.com/repo-setup.sh -o /tmp/mattermost.sh && sh /tmp/mattermost.sh && DEBIAN_FRONTEND=noninteractive apt-get install -y mattermost",
        ),
        ("nextcloud", "Nextcloud", "snap install nextcloud"),
    ];
    let mut catalog: Vec<Installer> = panels
        .iter()
        .map(|(id, name, command)| Installer {
            id: (*id).to_owned(),
            name: (*name).to_owned(),
            kind: "panel".to_owned(),
            supported_os: vec![
                "ubuntu-22.04".to_owned(),
                "ubuntu-24.04".to_owned(),
                "debian-12".to_owned(),
                "almalinux-9".to_owned(),
            ],
            access_url: "https://panel:2087".to_owned(),
            command: (*command).to_owned(),
        })
        .collect();
    catalog.extend(apps.iter().map(|(id, name, command)| Installer {
        id: (*id).to_owned(),
        name: (*name).to_owned(),
        kind: "app".to_owned(),
        supported_os: vec![
            "ubuntu-22.04".to_owned(),
            "ubuntu-24.04".to_owned(),
            "debian-12".to_owned(),
        ],
        access_url: format!("https://app.local/{id}"),
        command: (*command).to_owned(),
    }));
    catalog
}

/// Find one installer by slug.
#[must_use]
pub fn find_installer(id: &str) -> Option<Installer> {
    installer_catalog().into_iter().find(|item| item.id == id)
}

/// A record of one installed application on a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledApplication {
    /// The installer slug.
    pub installer: String,
    /// The server it was installed on.
    pub server_id: ServerId,
    /// The access details reported.
    pub details: BTreeMap<String, String>,
}

/// One terminal session opened for a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalSession {
    /// The session id.
    pub id: Uuid,
    /// The server.
    pub server_id: ServerId,
    /// The user that opened it.
    pub user_id: UserId,
    /// The runtime (`shell` or `podman`).
    pub runtime: String,
    /// When it opened.
    pub opened_at: jiff::Timestamp,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_container_cannot_exceed_the_server_allocation() {
        let server = ServerId::new();
        let error = Container::new(
            server,
            "web".to_owned(),
            "nginx".to_owned(),
            Vec::new(),
            8,
            1024,
            RestartPolicy::No,
            &[],
            2,
            2048,
        )
        .expect_err("quota too large");
        assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    }

    #[test]
    fn duplicate_host_port_and_name_are_refused() {
        let server = ServerId::new();
        let first = Container::new(
            server,
            "web".to_owned(),
            "nginx".to_owned(),
            vec![PortMapping::new(8080, 80, "tcp".to_owned()).expect("valid")],
            1,
            512,
            RestartPolicy::Always,
            &[],
            2,
            2048,
        )
        .expect("valid");
        let duplicate_port = Container::new(
            server,
            "other".to_owned(),
            "nginx".to_owned(),
            vec![PortMapping::new(8080, 80, "tcp".to_owned()).expect("valid")],
            1,
            512,
            RestartPolicy::Always,
            std::slice::from_ref(&first),
            2,
            2048,
        )
        .expect_err("port in use");
        assert!(matches!(duplicate_port, DomainError::Conflict(_)));
    }

    #[test]
    fn compose_without_services_is_refused() {
        let error = ComposeProject::parse_yaml("app".to_owned(), "version: '3'\n")
            .expect_err("no services");
        assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    }

    #[test]
    fn compose_with_services_parses() {
        let document =
            "services:\n  web:\n    image: nginx:latest\n    ports:\n      - \"8080:80\"\n";
        let project = ComposeProject::parse_yaml("app".to_owned(), document).expect("valid");
        assert_eq!(project.services().len(), 1);
        assert_eq!(project.services()[0].image, "nginx:latest");
    }

    #[test]
    fn file_paths_must_be_absolute_and_permissions_octal() {
        assert!(FileEntry::new("relative".to_owned(), false, 1, "644".to_owned(), None).is_err());
        assert!(FileEntry::new("/etc".to_owned(), true, 0, "9z9".to_owned(), None).is_err());
        let mut entry = FileEntry::new("/etc/hosts".to_owned(), false, 10, "644".to_owned(), None)
            .expect("valid");
        entry.set_permissions("755".to_owned()).expect("valid mode");
        assert_eq!(entry.permissions, "755");
    }

    #[test]
    fn the_installer_catalog_has_panels_and_apps() {
        assert!(find_installer("cpanel").is_some());
        assert!(find_installer("wordpress").is_some());
        assert!(find_installer("unknown").is_none());
    }
}
