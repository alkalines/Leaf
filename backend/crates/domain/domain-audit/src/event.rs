//! The closed audit event vocabulary, its categories, outcomes, and sources.

use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// The broad family an audit event belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditCategory {
    /// Administrator actions on the panel and its managed records.
    Admin,
    /// Organization lifecycle, membership, invitations, and keys.
    Organization,
    /// User account administration.
    User,
    /// Server lifecycle, power, files, and daemon reports.
    Server,
    /// Automatic decisions made by the panel or worker.
    System,
    /// Authentication, sessions, passwords, and second factors.
    Security,
    /// API calls authenticated with credentials.
    Api,
    /// IP allocation, release, and change.
    Ip,
    /// Asynchronous task queue lifecycle.
    Task,
}

impl AuditCategory {
    /// Every category, in declaration order.
    pub const ALL: [Self; 9] = [
        Self::Admin,
        Self::Organization,
        Self::User,
        Self::Server,
        Self::System,
        Self::Security,
        Self::Api,
        Self::Ip,
        Self::Task,
    ];

    /// The wire form of the category.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Organization => "organization",
            Self::User => "user",
            Self::Server => "server",
            Self::System => "system",
            Self::Security => "security",
            Self::Api => "api",
            Self::Ip => "ip",
            Self::Task => "task",
        }
    }
}

impl fmt::Display for AuditCategory {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for AuditCategory {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "admin" => Ok(Self::Admin),
            "organization" => Ok(Self::Organization),
            "user" => Ok(Self::User),
            "server" => Ok(Self::Server),
            "system" => Ok(Self::System),
            "security" => Ok(Self::Security),
            "api" => Ok(Self::Api),
            "ip" => Ok(Self::Ip),
            "task" => Ok(Self::Task),
            _ => Err(DomainError::validation("category", "unknown")),
        }
    }
}

/// How an audited operation ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditOutcome {
    /// The operation completed.
    Success,
    /// The operation failed.
    Failure,
    /// The operation was refused by a rule.
    Denied,
    /// The operation was interrupted before an outcome was recorded.
    Interrupted,
    /// The operation was requested and its outcome is still pending.
    Pending,
}

impl AuditOutcome {
    /// Every outcome, in declaration order.
    pub const ALL: [Self; 5] = [
        Self::Success,
        Self::Failure,
        Self::Denied,
        Self::Interrupted,
        Self::Pending,
    ];

    /// The wire form of the outcome.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failure => "failure",
            Self::Denied => "denied",
            Self::Interrupted => "interrupted",
            Self::Pending => "pending",
        }
    }
}

impl fmt::Display for AuditOutcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for AuditOutcome {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "success" => Ok(Self::Success),
            "failure" => Ok(Self::Failure),
            "denied" => Ok(Self::Denied),
            "interrupted" => Ok(Self::Interrupted),
            "pending" => Ok(Self::Pending),
            _ => Err(DomainError::validation("outcome", "unknown")),
        }
    }
}

/// Where an audit entry came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditSource {
    /// The panel HTTP API.
    Panel,
    /// An API call authenticated with a credential.
    Api,
    /// A node daemon report.
    Agent,
    /// An automatic panel or worker decision.
    System,
}

impl AuditSource {
    /// The wire form of the source.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Panel => "panel",
            Self::Api => "api",
            Self::Agent => "agent",
            Self::System => "system",
        }
    }
}

impl fmt::Display for AuditSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for AuditSource {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "panel" => Ok(Self::Panel),
            "api" => Ok(Self::Api),
            "agent" => Ok(Self::Agent),
            "system" => Ok(Self::System),
            _ => Err(DomainError::validation("source", "unknown")),
        }
    }
}

/// How the actor authenticated for this operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthMethod {
    /// Username and password at login.
    Password,
    /// A tracked browser session.
    Session,
    /// A bearer API key.
    ApiKey,
    /// A single-use auth token.
    Token,
    /// A linked identity provider.
    Sso,
    /// A registered passkey.
    Passkey,
    /// A node agent over mTLS.
    Agent,
    /// An automatic system component.
    System,
    /// An unidentified caller.
    Anonymous,
}

impl AuthMethod {
    /// The wire form of the authentication method.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Password => "password",
            Self::Session => "session",
            Self::ApiKey => "api_key",
            Self::Token => "token",
            Self::Sso => "sso",
            Self::Passkey => "passkey",
            Self::Agent => "agent",
            Self::System => "system",
            Self::Anonymous => "anonymous",
        }
    }
}

impl fmt::Display for AuthMethod {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for AuthMethod {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "password" => Ok(Self::Password),
            "session" => Ok(Self::Session),
            "api_key" => Ok(Self::ApiKey),
            "token" => Ok(Self::Token),
            "sso" => Ok(Self::Sso),
            "passkey" => Ok(Self::Passkey),
            "agent" => Ok(Self::Agent),
            "system" => Ok(Self::System),
            "anonymous" => Ok(Self::Anonymous),
            _ => Err(DomainError::validation("auth_method", "unknown")),
        }
    }
}

macro_rules! audit_events {
    ($($variant:ident => $wire:literal),* $(,)?) => {
        /// A closed audit and activity event name.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum AuditEvent {
            $(
                #[doc = concat!("The `", $wire, "` event.")]
                $variant,
            )*
        }

        impl AuditEvent {
            /// Every event, in declaration order.
            pub const ALL: &'static [Self] = &[
                $(Self::$variant,)*
            ];

            /// The wire form of the event.
            #[must_use]
            pub fn as_str(&self) -> &'static str {
                match self {
                    $(Self::$variant => $wire,)*
                }
            }

            /// The category the event belongs to.
            #[must_use]
            pub fn category(&self) -> AuditCategory {
                let wire = self.as_str();
                if wire.starts_with("admin.") {
                    AuditCategory::Admin
                } else if wire.starts_with("organization.") {
                    AuditCategory::Organization
                } else if wire.starts_with("user.") {
                    AuditCategory::User
                } else if wire.starts_with("server.") || wire.starts_with("server:") {
                    AuditCategory::Server
                } else if wire.starts_with("system.") {
                    AuditCategory::System
                } else if wire.starts_with("security.") {
                    AuditCategory::Security
                } else if wire.starts_with("api.") {
                    AuditCategory::Api
                } else if wire.starts_with("task.") {
                    AuditCategory::Task
                } else {
                    AuditCategory::Ip
                }
            }
        }

        impl fmt::Display for AuditEvent {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(self.as_str())
            }
        }

        impl FromStr for AuditEvent {
            type Err = DomainError;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                match text {
                    $($wire => Ok(Self::$variant),)*
                    _ => Err(DomainError::validation("event", "unknown")),
                }
            }
        }

        impl Serialize for AuditEvent {
            fn serialize<S: serde::Serializer>(
                &self,
                serializer: S,
            ) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> Deserialize<'de> for AuditEvent {
            fn deserialize<D: serde::Deserializer<'de>>(
                deserializer: D,
            ) -> Result<Self, D::Error> {
                let text = String::deserialize(deserializer)?;
                Self::from_str(&text).map_err(serde::de::Error::custom)
            }
        }
    };
}

audit_events! {
    // Administrator actions.
    AdminSettingsUpdated => "admin.settings_updated",
    AdminHostnameChanged => "admin.hostname_changed",
    AdminServicesRestarted => "admin.services_restarted",
    AdminUpdateApplied => "admin.update_applied",
    AdminCertificateInstalled => "admin.certificate_installed",
    AdminSupportAccessGranted => "admin.support_access_granted",
    AdminSupportAccessRevoked => "admin.support_access_revoked",
    AdminDatabaseBackedUp => "admin.database_backed_up",
    AdminDatabaseRestored => "admin.database_restored",
    AdminDatabaseRepaired => "admin.database_repaired",
    AdminNodeVirtualizationConfigured => "admin.node_virtualization_configured",
    AdminLicenseSaved => "admin.license_saved",
    AdminCloudSetupSaved => "admin.cloud_setup_saved",
    AdminMailSent => "admin.mail_sent",
    AdminRoleCreated => "admin.role_created",
    AdminRoleUpdated => "admin.role_updated",
    AdminRoleDeleted => "admin.role_deleted",
    AdminRoleAssigned => "admin.role_assigned",
    AdminRoleUnassigned => "admin.role_unassigned",
    AdminSelfPasswordChanged => "admin.self_password_changed",
    AdminSelfProfileUpdated => "admin.self_profile_updated",
    AdminNodeCreated => "admin.node_created",
    AdminNodeUpdated => "admin.node_updated",
    AdminNodeDeleted => "admin.node_deleted",
    AdminNodeMaintenanceChanged => "admin.node_maintenance_changed",
    AdminAllocationBulkCreated => "admin.allocation_bulk_created",
    AdminAllocationCreated => "admin.allocation_created",
    AdminAllocationDeleted => "admin.allocation_deleted",
    AdminBackupHostUpdated => "admin.backup_host_updated",
    AdminBackupDestinationCreated => "admin.backup_destination_created",
    AdminBackupDestinationDeleted => "admin.backup_destination_deleted",
    AdminBackupHostCreated => "admin.backup_host_created",
    AdminBackupHostDeleted => "admin.backup_host_deleted",
    AdminBackupPlanCreated => "admin.backup_plan_created",
    AdminBackupPlanDeleted => "admin.backup_plan_deleted",
    AdminBackupSettingsUpdated => "admin.backup_settings_updated",
    AdminDatabaseHostUpdated => "admin.database_host_updated",
    AdminDatabaseHostCreated => "admin.database_host_created",
    AdminDatabaseHostDeleted => "admin.database_host_deleted",
    AdminEggCreated => "admin.egg_created",
    AdminEggUpdated => "admin.egg_updated",
    AdminEggDeleted => "admin.egg_deleted",
    AdminExtensionDisabled => "admin.extension_disabled",
    AdminExtensionEnabled => "admin.extension_enabled",
    AdminExtensionHubInstalled => "admin.extension_hub_installed",
    AdminExtensionHubUpdated => "admin.extension_hub_updated",
    AdminExtensionImported => "admin.extension_imported",
    AdminExtensionInstalled => "admin.extension_installed",
    AdminExtensionReordered => "admin.extension_reordered",
    AdminExtensionSettingsUpdated => "admin.extension_settings_updated",
    AdminExtensionUninstalled => "admin.extension_uninstalled",
    AdminExtensionUpdated => "admin.extension_updated",
    AdminMountCreated => "admin.mount_created",
    AdminMountUpdated => "admin.mount_updated",
    AdminMountDeleted => "admin.mount_deleted",
    AdminNodeDhcpRebuilt => "admin.node_dhcp_rebuilt",
    AdminNodeTerminal => "admin.node_terminal",
    AdminNodeTerminalOpened => "admin.node_terminal_opened",
    AdminServerInstallStateUpdated => "admin.server_install_state_updated",
    AdminServerLabelsUpdated => "admin.server_labels_updated",
    AdminServerLimitsUpdated => "admin.server_limits_updated",
    AdminServerSkipScriptsUpdated => "admin.server_skip_scripts_updated",
    AdminWebhookCreated => "admin.webhook_created",
    AdminWebhookUpdated => "admin.webhook_updated",
    AdminWebhookDeleted => "admin.webhook_deleted",
    AdminPanelBackupCreated => "admin.panel_backup_created",

    // Organization lifecycle and membership.
    OrganizationCreated => "organization.created",
    OrganizationUpdated => "organization.updated",
    OrganizationDeleted => "organization.deleted",
    OrganizationStatusChanged => "organization.status_changed",
    OrganizationMemberAdded => "organization.member_added",
    OrganizationMemberRemoved => "organization.member_removed",
    OrganizationMemberRoleChanged => "organization.member_role_changed",
    OrganizationInvitationSent => "organization.invitation_sent",
    OrganizationInvitationAccepted => "organization.invitation_accepted",
    OrganizationInvitationRejected => "organization.invitation_rejected",
    OrganizationInvitationExpired => "organization.invitation_expired",
    OrganizationOwnershipTransferred => "organization.ownership_transferred",
    OrganizationApiKeyCreated => "organization.api_key_created",
    OrganizationApiKeyUpdated => "organization.api_key_updated",
    OrganizationApiKeyRevoked => "organization.api_key_revoked",

    // User account administration.
    UserCreated => "user.created",
    UserUpdated => "user.updated",
    UserSuspended => "user.suspended",
    UserDeleted => "user.deleted",
    UserProfileUpdated => "user.profile_updated",
    UserEmailChanged => "user.email_changed",
    UserApiKeyCreated => "user.api_key_created",
    UserApiKeyUpdated => "user.api_key_updated",
    UserApiKeyRevoked => "user.api_key_revoked",
    UserEmailVerified => "user.email_verified",
    UserUsernameChanged => "user.username_changed",

    // Authentication and session security.
    SecurityLoginSucceeded => "security.login_succeeded",
    SecurityLoginFailed => "security.login_failed",
    SecurityLogout => "security.logout",
    SecurityPasswordChanged => "security.password_changed",
    SecurityTwoFactorEnabled => "security.two_factor_enabled",
    SecurityTwoFactorDisabled => "security.two_factor_disabled",
    SecuritySessionRevoked => "security.session_revoked",
    SecurityPasskeyAdded => "security.passkey_added",
    SecurityPasskeyRemoved => "security.passkey_removed",
    SecuritySsoLinked => "security.sso_linked",
    SecuritySsoUnlinked => "security.sso_unlinked",
    SecurityPasswordReset => "security.password_reset",
    SecurityEmailTwoFactorEnabled => "security.email_two_factor_enabled",
    SecurityEmailTwoFactorDisabled => "security.email_two_factor_disabled",
    SecurityExternalIdentityUpdated => "security.external_identity_updated",
    SecurityRecoveryCodesRegenerated => "security.recovery_codes_regenerated",

    // API credentials and calls.
    ApiCall => "api.call",
    ApiAllowlistDenied => "api.allowlist_denied",

    // IP allocations.
    IpAllocationCreated => "ip.allocation_created",
    IpAllocationUpdated => "ip.allocation_updated",
    IpAllocationReleased => "ip.allocation_released",

    // Server lifecycle and external side effects.
    ServerCreated => "server.created",
    ServerUpdated => "server.updated",
    ServerDeleted => "server.deleted",
    ServerSuspended => "server.suspended",
    ServerUnsuspended => "server.unsuspended",
    ServerStatusChanged => "server.status_changed",
    ServerNotesArchived => "server.notes_archived",
    ServerPowerRequested => "server.power_requested",
    ServerPowerSucceeded => "server.power_succeeded",
    ServerPowerFailed => "server.power_failed",
    ServerProvisioningRequested => "server.provisioning_requested",
    ServerProvisioningSucceeded => "server.provisioning_succeeded",
    ServerProvisioningFailed => "server.provisioning_failed",
    ServerInstallationRequested => "server.installation_requested",
    ServerInstallationSucceeded => "server.installation_succeeded",
    ServerInstallationFailed => "server.installation_failed",
    ServerReinstallRequested => "server.reinstall_requested",
    ServerReinstallSucceeded => "server.reinstall_succeeded",
    ServerReinstallFailed => "server.reinstall_failed",
    ServerRestoreRequested => "server.restore_requested",
    ServerRestoreSucceeded => "server.restore_succeeded",
    ServerRestoreFailed => "server.restore_failed",
    ServerMigrationRequested => "server.migration_requested",
    ServerMigrationSucceeded => "server.migration_succeeded",
    ServerMigrationFailed => "server.migration_failed",
    ServerDeletionRequested => "server.deletion_requested",
    ServerDeletionSucceeded => "server.deletion_succeeded",
    ServerDeletionFailed => "server.deletion_failed",
    ServerBackupRequested => "server.backup_requested",
    ServerBackupSucceeded => "server.backup_succeeded",
    ServerBackupFailed => "server.backup_failed",
    ServerCloneRequested => "server.clone_requested",
    ServerCloneSucceeded => "server.clone_succeeded",
    ServerCloneFailed => "server.clone_failed",
    ServerResizeRequested => "server.resize_requested",
    ServerResizeSucceeded => "server.resize_succeeded",
    ServerResizeFailed => "server.resize_failed",
    ServerRebuildRequested => "server.rebuild_requested",
    ServerRebuildSucceeded => "server.rebuild_succeeded",
    ServerRebuildFailed => "server.rebuild_failed",
    ServerTransferRequested => "server.transfer_requested",
    ServerTransferSucceeded => "server.transfer_succeeded",
    ServerTransferFailed => "server.transfer_failed",
    ServerTransferTimedOut => "server.transfer_timed_out",

    // Operational server events shared with activity feeds and webhooks.
    ServerPowerStart => "server:power.start",
    ServerPowerStop => "server:power.stop",
    ServerPowerRestart => "server:power.restart",
    ServerPowerKill => "server:power.kill",
    ServerConsoleCommand => "server:console.command",
    ServerFileWrite => "server:file.write",
    ServerFileCreate => "server:file.create",
    ServerFileUploaded => "server:file.uploaded",
    ServerFileDelete => "server:file.delete",
    ServerFileRename => "server:file.rename",
    ServerSftpWrite => "server:sftp.write",
    ServerSftpCreate => "server:sftp.create",
    ServerSftpCreateDirectory => "server:sftp.create-directory",
    ServerSftpRename => "server:sftp.rename",
    ServerSftpDelete => "server:sftp.delete",
    ServerSftpDenied => "server:sftp.denied",
    ServerCrashed => "server:crashed",
    ServerSubuserCreate => "server:subuser.create",
    ServerSubuserUpdate => "server:subuser.update",
    ServerSubuserDelete => "server:subuser.delete",
    ServerBackupCreate => "server:backup.create",
    ServerBackupRestore => "server:backup.restore",
    ServerScheduleCreate => "server:schedule.create",
    ServerScheduleUpdate => "server:schedule.update",
    ServerScheduleDelete => "server:schedule.delete",
    ServerTaskCreate => "server:task.create",
    ServerTaskUpdate => "server:task.update",
    ServerTaskDelete => "server:task.delete",
    ServerStartupUpdate => "server:startup.update",
    ServerSettingsUpdate => "server:settings.update",
    ServerAllocationCreate => "server:allocation.create",
    ServerAllocationDelete => "server:allocation.delete",
    ServerDatabaseCreate => "server:database.create",
    ServerDatabaseDelete => "server:database.delete",
    ServerFileRead => "server:file.read",
    ServerFileList => "server:file.list",
    ServerFileSearch => "server:file.search",
    ServerFileCopy => "server:file.copy",
    ServerFileChmod => "server:file.chmod",
    ServerFileCompress => "server:file.compress",
    ServerFileDecompress => "server:file.decompress",
    ServerFilePull => "server:file.pull",
    ServerFileDownload => "server:file.download",
    ServerEggChange => "server:egg.change",
    ServerScheduleExecute => "server:schedule.execute",
    ServerAllocationUpdate => "server:allocation.update",
    ServerDatabaseRotate => "server:database.rotate",
    ServerDatabaseBackup => "server:database.backup",
    ServerBackupComplete => "server:backup.complete",
    ServerBackupFail => "server:backup.fail",
    ServerBackupDelete => "server:backup.delete",
    ServerBackupRename => "server:backup.rename",
    ServerBackupLock => "server:backup.lock",
    ServerBackupUnlock => "server:backup.unlock",
    ServerBackupSkip => "server:backup.skip",
    ServerBackupDownload => "server:backup.download",
    ServerBackupRestoreComplete => "server:backup.restore.complete",
    ServerBackupRestoreFail => "server:backup.restore.fail",
    ServerTransferStart => "server:transfer.start",
    ServerTransferComplete => "server:transfer.complete",
    ServerTransferFail => "server:transfer.fail",
    ServerTransferCancel => "server:transfer.cancel",
    ServerTransferBatch => "server:transfer.batch",
    ServerTransferBatchCancel => "server:transfer.batch.cancel",
    ServerMigrationStart => "server:migrate",
    ServerMigrationComplete => "server:migrate.complete",
    ServerMigrationFail => "server:migrate.fail",
    ServerDiskMigrate => "server:disk.migrate",
    ServerRebuild => "server:rebuild",
    ServerClone => "server:clone",
    ServerArchive => "server:archive",
    ServerRescueEnable => "server:rescue.enable",
    ServerRescueDisable => "server:rescue.disable",
    ServerLock => "server:lock",
    ServerUnlock => "server:unlock",
    ServerVncKeymap => "server:vnc.keymap",
    ServerVncPassword => "server:vnc.password",
    ServerReinstall => "server:reinstall",
    ServerReinstallComplete => "server:reinstall.complete",
    ServerInstallComplete => "server:install.complete",
    ServerInstallFail => "server:install.fail",
    ServerResize => "server:resize",
    ServerPlanUpdate => "server:plan.update",
    ServerSelfShutdownUpdate => "server:self_shutdown.update",
    ServerTemplateCreate => "server:template.create",
    ServerIsoAttach => "server:iso.attach",
    ServerIsoDetach => "server:iso.detach",
    ServerIconUpdate => "server:icon.update",
    ServerIconDelete => "server:icon.delete",
    ServerFresh => "server:fresh",
    ServerCreate => "server:create",
    ServerDelete => "server:delete",
    ServerRename => "server:rename",
    ServerImageUpdate => "server:image.update",
    ServerHostnameUpdate => "server:hostname.update",
    ServerRootPasswordUpdate => "server:root_password.update",
    ServerNotesUpdate => "server:notes.update",
    ServerDescriptionUpdate => "server:description.update",
    ServerAdvancedUpdate => "server:advanced.update",
    ServerSuspend => "server:suspend",
    ServerUnsuspend => "server:unsuspend",
    ServerTransfer => "server:transfer",
    ServerStart => "server:start",
    ServerStop => "server:stop",

    // Automatic system decisions.
    SystemNodeStatusChanged => "system.node_status_changed",
    SystemCpuAutoSuspend => "system.cpu_auto_suspend",
    SystemOperationInterrupted => "system.operation_interrupted",
    SystemJobFailed => "system.job_failed",
    SystemRetentionPruned => "system.retention_pruned",
    SystemActivityPruned => "system.activity_pruned",
    SystemTransferTimeout => "system.transfer_timeout",
    SystemActivityLogged => "system.activity_logged",

    // Asynchronous task queue lifecycle.
    TaskQueued => "task.queued",
    TaskStarted => "task.started",
    TaskSucceeded => "task.succeeded",
    TaskFailed => "task.failed",
    TaskCancelled => "task.cancelled",

    // Backfilled entries from the retired audit log table.
    AdminLegacy => "admin.legacy",
    ServerLegacy => "server.legacy",
    UserLegacy => "user.legacy",
    SecurityLegacy => "security.legacy",
    ApiLegacy => "api.legacy",
    IpLegacy => "ip.legacy",
    SystemLegacy => "system.legacy",
}

/// The scope a webhook subscription can watch events in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventScope {
    /// Global webhooks may watch every event.
    Global,
    /// Server webhooks watch operational `server:` events.
    Server,
}

impl EventScope {
    /// The wire form of the scope.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::Server => "server",
        }
    }

    /// Whether this scope may subscribe to `event`.
    #[must_use]
    pub fn allows(&self, event: AuditEvent) -> bool {
        match self {
            Self::Global => true,
            Self::Server => event.scope() == Self::Server,
        }
    }

    /// Every event this scope may subscribe to.
    #[must_use]
    pub fn catalog(&self) -> Vec<AuditEvent> {
        AuditEvent::ALL
            .iter()
            .copied()
            .filter(|event| self.allows(*event))
            .collect()
    }
}

impl std::str::FromStr for EventScope {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "global" => Ok(Self::Global),
            "server" => Ok(Self::Server),
            other => Err(DomainError::validation(
                "scope",
                format!("unknown scope `{other}`"),
            )),
        }
    }
}

impl AuditEvent {
    /// The narrowest webhook scope that may subscribe to this event.
    #[must_use]
    pub fn scope(&self) -> EventScope {
        if self.as_str().starts_with("server:") {
            EventScope::Server
        } else {
            EventScope::Global
        }
    }

    /// A human-readable label derived from the wire name.
    #[must_use]
    pub fn label(&self) -> String {
        self.as_str().replace(['.', ':', '_'], " ")
    }
}

/// Parse and validate a webhook event subscription for a scope.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] for an empty list, an unknown event
/// name, or an event outside the scope.
pub fn parse_webhook_events(
    scope: EventScope,
    names: &[String],
) -> Result<Vec<AuditEvent>, DomainError> {
    if names.is_empty() {
        return Err(DomainError::validation("events", "empty"));
    }
    let mut events = Vec::with_capacity(names.len());
    for name in names {
        let event: AuditEvent = name.parse()?;
        if !scope.allows(event) {
            return Err(DomainError::validation("events", "event outside scope"));
        }
        events.push(event);
    }
    Ok(events)
}
