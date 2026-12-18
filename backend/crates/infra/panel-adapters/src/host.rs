//! Host information and panel service control through the local system.

use std::process::Command;
use std::sync::{Arc, Mutex, PoisonError};

use domain_extensions::ExtensionCompatibility;
use domain_platform::{HostInfo, PanelHost, ServiceState, UpdateReadiness};
use leaf_kernel::error::DomainError;

const DEFAULT_UPDATER: &str = "leaf-updater";
const DEFAULT_INSTALL_DIR: &str = "/opt/leaf";

/// Reads host facts from `sysinfo` and reports panel services through
/// `systemctl`.
pub struct SystemPanelHost {
    panel_version: String,
    services: Vec<String>,
    updates_dir: String,
    install_dir: String,
    updater: String,
    extensions: Option<Arc<dyn ExtensionCompatibility>>,
    last_staged: Mutex<Option<String>>,
}

impl SystemPanelHost {
    /// Build the adapter, reporting the given panel version and services.
    #[must_use]
    pub fn new(panel_version: impl Into<String>, services: Vec<String>) -> Self {
        Self {
            panel_version: panel_version.into(),
            services,
            updates_dir: "/var/lib/leaf/updates".to_owned(),
            install_dir: DEFAULT_INSTALL_DIR.to_owned(),
            updater: DEFAULT_UPDATER.to_owned(),
            extensions: None,
            last_staged: Mutex::new(None),
        }
    }

    /// Use a different directory for staged update packages.
    #[must_use]
    pub fn with_updates_dir(mut self, updates_dir: impl Into<String>) -> Self {
        self.updates_dir = updates_dir.into();
        self
    }

    /// Use a different installation directory for the external updater.
    #[must_use]
    pub fn with_install_dir(mut self, install_dir: impl Into<String>) -> Self {
        self.install_dir = install_dir.into();
        self
    }

    /// Use a different external updater program.
    #[must_use]
    pub fn with_updater_program(mut self, program: impl Into<String>) -> Self {
        self.updater = program.into();
        self
    }

    /// Check enabled extensions through the loaded extension host.
    #[must_use]
    pub fn with_extension_compatibility(
        mut self,
        compatibility: Arc<dyn ExtensionCompatibility>,
    ) -> Self {
        self.extensions = Some(compatibility);
        self
    }

    fn validate_version(version: &str) -> Result<(), DomainError> {
        if version.is_empty()
            || version.contains("..")
            || !version.chars().all(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_')
            })
        {
            return Err(DomainError::validation(
                "version",
                "the update version must be a plain name",
            ));
        }
        Ok(())
    }

    fn service_state(name: &str) -> ServiceState {
        let active = Command::new("systemctl")
            .args(["is-active", "--quiet", name])
            .status()
            .is_ok_and(|status| status.success());
        ServiceState {
            name: name.to_owned(),
            active,
        }
    }

    fn run_updater(&self, action: &str, args: &[&str]) -> Result<(), DomainError> {
        let output = Command::new(&self.updater)
            .arg(action)
            .args(args)
            .output()
            .map_err(|error| {
                DomainError::unavailable(format!("running the updater `{}`: {error}", self.updater))
            })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let detail = stderr.trim();
            let reason = if detail.is_empty() {
                format!(
                    "the updater `{}` {action} exited with {}",
                    self.updater, output.status
                )
            } else {
                format!("the updater `{}` {action} failed: {detail}", self.updater)
            };
            return Err(DomainError::unavailable(reason));
        }
        Ok(())
    }

    fn remove_staged(&self, version: &str) -> Result<(), DomainError> {
        let root = std::path::Path::new(&self.updates_dir);
        let package = root.join(format!("{version}.pkg"));
        if let Err(error) = std::fs::remove_file(&package)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            return Err(DomainError::unavailable(format!(
                "removing the staged update: {error}"
            )));
        }
        let directory = root.join(version);
        if let Err(error) = std::fs::remove_dir_all(&directory)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            return Err(DomainError::unavailable(format!(
                "removing the staged update: {error}"
            )));
        }
        Ok(())
    }
}

impl PanelHost for SystemPanelHost {
    fn info(&self) -> Result<HostInfo, DomainError> {
        let system = sysinfo::System::new_all()
            .map_err(|error| DomainError::unavailable(format!("host info: {error}")))?;
        let disks = sysinfo::Disks::new_with_refreshed_list()
            .map_err(|error| DomainError::unavailable(format!("host disks: {error}")))?;
        let disk_total_gb: u64 =
            disks.iter().map(sysinfo::Disk::total_space).sum::<u64>() / (1024 * 1024 * 1024);
        let cpu_model = system
            .cpus()
            .first()
            .map_or_else(String::new, |cpu| cpu.brand().to_owned());
        let os = sysinfo::System::long_os_version()
            .or_else(|_| sysinfo::System::name())
            .unwrap_or_else(|_| "unknown".to_owned());
        let services = self
            .services
            .iter()
            .map(|name| Self::service_state(name))
            .collect();
        Ok(HostInfo {
            os,
            cpu_model,
            cpu_count: u32::try_from(system.cpus().len()).unwrap_or(u32::MAX),
            memory_total_mb: system.total_memory() / (1024 * 1024),
            disk_total_gb,
            panel_version: self.panel_version.clone(),
            agent_version: self.panel_version.clone(),
            node_version: self.panel_version.clone(),
            services,
        })
    }

    fn restart_services(&self) -> Result<Vec<ServiceState>, DomainError> {
        for name in &self.services {
            let status = Command::new("systemctl")
                .args(["restart", name])
                .status()
                .map_err(|error| DomainError::unavailable(format!("systemctl: {error}")))?;
            if !status.success() {
                return Err(DomainError::unavailable(format!(
                    "restarting {name} was refused"
                )));
            }
        }
        Ok(self
            .services
            .iter()
            .map(|name| Self::service_state(name))
            .collect())
    }

    fn apply_update(&self, version: &str, payload: &[u8]) -> Result<(), DomainError> {
        Self::validate_version(version)?;
        std::fs::create_dir_all(&self.updates_dir)
            .map_err(|error| DomainError::unavailable(format!("update directory: {error}")))?;
        let package = std::path::Path::new(&self.updates_dir).join(format!("{version}.pkg"));
        let temp = std::path::Path::new(&self.updates_dir).join(format!("{version}.pkg.tmp"));
        std::fs::write(&temp, payload)
            .map_err(|error| DomainError::unavailable(format!("staging the update: {error}")))?;
        std::fs::rename(&temp, &package)
            .map_err(|error| DomainError::unavailable(format!("staging the update: {error}")))?;
        *self
            .last_staged
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(version.to_owned());

        // The verified package is a gzip-compressed tar archive; unpack it into
        // its own versioned directory next to the package so the external
        // updater can replace the installation from the staged files.
        let target = std::path::Path::new(&self.updates_dir).join(version);
        std::fs::create_dir_all(&target)
            .map_err(|error| DomainError::unavailable(format!("update directory: {error}")))?;
        let file = std::fs::File::open(&package)
            .map_err(|error| DomainError::unavailable(format!("reading the update: {error}")))?;
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(file));
        archive
            .unpack(&target)
            .map_err(|error| DomainError::unavailable(format!("unpacking the update: {error}")))?;

        let package_arg = package.to_string_lossy().into_owned();
        let target_arg = target.to_string_lossy().into_owned();
        self.run_updater(
            "apply",
            &[
                "--version",
                version,
                "--package",
                &package_arg,
                "--staging",
                &target_arg,
                "--install-dir",
                &self.install_dir,
            ],
        )
    }

    fn schedule_restart(&self) -> Result<(), DomainError> {
        // systemd-run detaches the restart from this process's cgroup, so the
        // API answering the request is not killed mid-response. It returns as
        // soon as the transient timer is created, so its status tells whether
        // the restart was actually scheduled.
        let unit = format!("leaf-update-restart-{}", jiff::Timestamp::now().as_second());
        let scheduled = Command::new("systemd-run")
            .args([
                "--on-active=2",
                &format!("--unit={unit}"),
                "systemctl",
                "restart",
            ])
            .args(self.services.iter().map(String::as_str))
            .status()
            .is_ok_and(|status| status.success());
        if scheduled {
            return Ok(());
        }
        let services = self.services.join(" ");
        Command::new("sh")
            .args(["-c", &format!("sleep 2; systemctl restart {services}")])
            .spawn()
            .map(|_child| ())
            .map_err(|error| DomainError::unavailable(format!("scheduling the restart: {error}")))
    }

    fn update_readiness(&self) -> Result<UpdateReadiness, DomainError> {
        let tools_available =
            tool_available("systemctl", &["--version"]) && tool_available("sh", &["-c", "true"]);
        let disks = sysinfo::Disks::new_with_refreshed_list()
            .map_err(|error| DomainError::unavailable(format!("host disks: {error}")))?;
        let free_disk_gb = disks
            .iter()
            .map(sysinfo::Disk::available_space)
            .max()
            .unwrap_or(0)
            / (1024 * 1024 * 1024);
        Ok(UpdateReadiness {
            tools_available,
            free_disk_gb,
        })
    }

    fn install_dependencies(&self, _version: &str) -> Result<(), DomainError> {
        // The panel binary is self-contained; the external updater stages any
        // package-specific dependencies during replacement.
        Ok(())
    }

    fn incompatible_enabled_extensions(
        &self,
        target_version: &str,
    ) -> Result<Vec<String>, DomainError> {
        let Some(extensions) = &self.extensions else {
            return Ok(Vec::new());
        };
        extensions.incompatible_enabled_extensions(target_version)
    }

    fn store_update_backup(&self, version: &str, backup: &[u8]) -> Result<(), DomainError> {
        Self::validate_version(version)?;
        std::fs::create_dir_all(&self.updates_dir)
            .map_err(|error| DomainError::unavailable(format!("update directory: {error}")))?;
        let path = std::path::Path::new(&self.updates_dir).join(format!("{version}.backup"));
        std::fs::write(&path, backup).map_err(|error| {
            DomainError::unavailable(format!("storing the update backup: {error}"))
        })
    }

    fn rollback(&self, version: &str) -> Result<(), DomainError> {
        Self::validate_version(version)?;
        self.run_updater(
            "rollback",
            &["--version", version, "--install-dir", &self.install_dir],
        )?;
        let staged = self
            .last_staged
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .unwrap_or_else(|| version.to_owned());
        self.remove_staged(&staged)
    }
}

fn tool_available(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}
