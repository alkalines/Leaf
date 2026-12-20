//! Notices, email settings and templates, recipes, hooks, and panel
//! settings.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};
use serde::{Deserialize, Serialize};

use crate::ids::{EmailTemplateId, NoticeId, RecipeId};

/// A notice shown in the panel to addressed users.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notice {
    id: NoticeId,
    title: String,
    body: String,
    active: bool,
    audience: NoticeAudience,
    dismissed_by: std::collections::BTreeSet<UserId>,
}

/// Who a notice is addressed to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum NoticeAudience {
    /// Every user.
    All,
    /// Only administrators.
    Admins,
    /// A specific set of users.
    Users(Vec<UserId>),
}

impl Notice {
    /// Create an active notice.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the title or body is blank.
    pub fn new(
        id: NoticeId,
        title: String,
        body: String,
        audience: NoticeAudience,
    ) -> Result<Self, DomainError> {
        if title.trim().is_empty() {
            return Err(DomainError::validation("title", "blank"));
        }
        if body.trim().is_empty() {
            return Err(DomainError::validation("body", "blank"));
        }

        Ok(Self {
            id,
            title,
            body,
            active: true,
            audience,
            dismissed_by: std::collections::BTreeSet::new(),
        })
    }

    /// The notice identifier.
    #[must_use]
    pub fn id(&self) -> NoticeId {
        self.id
    }

    /// The title.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    /// The body.
    #[must_use]
    pub fn body(&self) -> &str {
        &self.body
    }

    /// Whether the notice is shown.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// The audience.
    #[must_use]
    pub fn audience(&self) -> &NoticeAudience {
        &self.audience
    }

    /// Activate or deactivate the notice.
    pub fn set_active(&mut self, active: bool) {
        self.active = active;
    }

    /// Edit the title, body, and audience.
    ///
    /// Dismissals stay recorded so a user who already dismissed the notice
    /// does not see it again after an edit.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a field is blank.
    pub fn edit(
        &mut self,
        title: String,
        body: String,
        audience: NoticeAudience,
    ) -> Result<(), DomainError> {
        if title.trim().is_empty() {
            return Err(DomainError::validation("title", "blank"));
        }
        if body.trim().is_empty() {
            return Err(DomainError::validation("body", "blank"));
        }
        self.title = title;
        self.body = body;
        self.audience = audience;
        Ok(())
    }

    /// Whether a notice should be shown to a user.
    #[must_use]
    pub fn shows_to(&self, user: UserId, is_admin: bool) -> bool {
        if !self.active || self.dismissed_by.contains(&user) {
            return false;
        }
        match &self.audience {
            NoticeAudience::All => true,
            NoticeAudience::Admins => is_admin,
            NoticeAudience::Users(users) => users.contains(&user),
        }
    }

    /// Record that a user dismissed the notice.
    pub fn dismiss(&mut self, user: UserId) {
        self.dismissed_by.insert(user);
    }
}

/// The outgoing mail transport.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MailTransport {
    /// SMTP.
    Smtp,
    /// The local sendmail binary.
    Local,
}

/// Outgoing email configuration; credentials are stored encrypted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmailSettings {
    transport: MailTransport,
    host: String,
    port: u16,
    username: String,
    password_ciphertext: Option<String>,
    from_address: String,
}

impl EmailSettings {
    /// Build email settings.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the from address is blank, or
    /// when SMTP settings lack a host or port.
    pub fn new(
        transport: MailTransport,
        host: String,
        port: u16,
        username: String,
        from_address: String,
    ) -> Result<Self, DomainError> {
        if from_address.trim().is_empty() {
            return Err(DomainError::validation("from_address", "blank"));
        }
        if transport == MailTransport::Smtp && (host.trim().is_empty() || port == 0) {
            return Err(DomainError::validation(
                "host",
                "smtp requires a host and port",
            ));
        }

        Ok(Self {
            transport,
            host,
            port,
            username,
            password_ciphertext: None,
            from_address,
        })
    }

    /// The transport.
    #[must_use]
    pub fn transport(&self) -> MailTransport {
        self.transport
    }

    /// The SMTP host.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The SMTP port.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The SMTP username.
    #[must_use]
    pub fn username(&self) -> &str {
        &self.username
    }

    /// Whether a password is stored, without exposing it.
    #[must_use]
    pub fn has_password(&self) -> bool {
        self.password_ciphertext.is_some()
    }

    /// The ciphertext, for the adapter that decrypts it.
    #[must_use]
    pub fn password_ciphertext(&self) -> Option<&str> {
        self.password_ciphertext.as_deref()
    }

    /// The sender address.
    #[must_use]
    pub fn from_address(&self) -> &str {
        &self.from_address
    }

    /// Store the encrypted password.
    pub fn set_password(&mut self, ciphertext: Option<String>) {
        self.password_ciphertext = ciphertext;
    }

    /// Apply process-environment overrides keyed by `mail.*` setting key.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when an override is malformed or
    /// leaves the settings invalid.
    pub fn apply_overrides(
        &self,
        overrides: &BTreeMap<String, String>,
    ) -> Result<Self, DomainError> {
        let mut transport = self.transport;
        let mut host = self.host.clone();
        let mut port = self.port;
        let mut username = self.username.clone();
        let mut from_address = self.from_address.clone();
        if let Some(value) = overrides.get("mail.transport") {
            transport = match value.trim() {
                "smtp" => MailTransport::Smtp,
                "local" => MailTransport::Local,
                other => {
                    return Err(DomainError::validation(
                        "mail.transport",
                        format!("unknown transport `{other}`"),
                    ));
                }
            };
        }
        if let Some(value) = overrides.get("mail.host") {
            value.trim().clone_into(&mut host);
        }
        if let Some(value) = overrides.get("mail.port") {
            port = value
                .trim()
                .parse::<u16>()
                .map_err(|_| DomainError::validation("mail.port", "malformed port"))?;
        }
        if let Some(value) = overrides.get("mail.username") {
            value.trim().clone_into(&mut username);
        }
        if let Some(value) = overrides.get("mail.from_address") {
            value.trim().clone_into(&mut from_address);
        }
        let mut effective = Self::new(transport, host, port, username, from_address)?;
        effective.set_password(self.password_ciphertext.clone());
        Ok(effective)
    }
}

/// The system messages the panel sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmailTemplateKind {
    /// A server was created.
    ServerCreated,
    /// A server was suspended.
    ServerSuspended,
    /// A server was unsuspended.
    ServerUnsuspended,
    /// Bandwidth overuse.
    BandwidthOveruse,
    /// CPU auto-suspend warning.
    AutoSuspendWarning,
    /// CPU auto-suspended.
    AutoSuspended,
    /// Backup result.
    BackupResult,
    /// Task failure.
    TaskFailure,
    /// Password reset instructions.
    PasswordReset,
    /// A login two-factor code.
    TwoFactorCode,
    /// An account was created.
    AccountCreated,
    /// An account password was changed.
    PasswordChanged,
    /// A user was added as a subuser of a server.
    SubuserAdded,
    /// A subuser was removed from a server.
    SubuserRemoved,
    /// A server installation completed.
    InstallCompleted,
    /// A server reinstall completed.
    ReinstallCompleted,
    /// A backup restore completed.
    RestoreCompleted,
    /// A backup restore failed.
    RestoreFailed,
    /// An email address verification link.
    EmailVerification,
}

impl EmailTemplateKind {
    /// Every template kind, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 19] {
        [
            Self::ServerCreated,
            Self::ServerSuspended,
            Self::ServerUnsuspended,
            Self::BandwidthOveruse,
            Self::AutoSuspendWarning,
            Self::AutoSuspended,
            Self::BackupResult,
            Self::TaskFailure,
            Self::PasswordReset,
            Self::TwoFactorCode,
            Self::AccountCreated,
            Self::PasswordChanged,
            Self::SubuserAdded,
            Self::SubuserRemoved,
            Self::InstallCompleted,
            Self::ReinstallCompleted,
            Self::RestoreCompleted,
            Self::RestoreFailed,
            Self::EmailVerification,
        ]
    }

    /// The wire form of the kind.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ServerCreated => "server_created",
            Self::ServerSuspended => "server_suspended",
            Self::ServerUnsuspended => "server_unsuspended",
            Self::BandwidthOveruse => "bandwidth_overuse",
            Self::AutoSuspendWarning => "auto_suspend_warning",
            Self::AutoSuspended => "auto_suspended",
            Self::BackupResult => "backup_result",
            Self::TaskFailure => "task_failure",
            Self::PasswordReset => "password_reset",
            Self::TwoFactorCode => "two_factor_code",
            Self::AccountCreated => "account_created",
            Self::PasswordChanged => "password_changed",
            Self::SubuserAdded => "subuser_added",
            Self::SubuserRemoved => "subuser_removed",
            Self::InstallCompleted => "install_completed",
            Self::ReinstallCompleted => "reinstall_completed",
            Self::RestoreCompleted => "restore_completed",
            Self::RestoreFailed => "restore_failed",
            Self::EmailVerification => "email_verification",
        }
    }

    /// The variables the template may use.
    #[must_use]
    pub fn variables(&self) -> &'static [&'static str] {
        match self {
            Self::BandwidthOveruse => &["hostname", "ip", "usage"],
            Self::ServerCreated | Self::ServerSuspended | Self::ServerUnsuspended => {
                &["hostname", "ip", "name"]
            }
            Self::AutoSuspendWarning | Self::AutoSuspended => &["hostname", "usage"],
            Self::BackupResult | Self::TaskFailure => &["name", "status", "error"],
            Self::PasswordReset | Self::EmailVerification => &["code", "link"],
            Self::TwoFactorCode => &["code"],
            Self::AccountCreated | Self::PasswordChanged => &[],
            Self::SubuserAdded
            | Self::SubuserRemoved
            | Self::InstallCompleted
            | Self::ReinstallCompleted
            | Self::RestoreCompleted => &["server_name"],
            Self::RestoreFailed => &["server_name", "reason"],
        }
    }

    /// The default subject line.
    #[must_use]
    pub fn default_subject(&self) -> &'static str {
        match self {
            Self::ServerCreated => "Your server is ready",
            Self::ServerSuspended => "Your server was suspended",
            Self::ServerUnsuspended => "Your server was unsuspended",
            Self::BandwidthOveruse => "Bandwidth overuse",
            Self::AutoSuspendWarning => "Auto-suspend warning",
            Self::AutoSuspended => "Your server was auto-suspended",
            Self::BackupResult => "Backup result",
            Self::TaskFailure => "Task failed",
            Self::PasswordReset => "Reset your password",
            Self::TwoFactorCode => "Your login code",
            Self::AccountCreated => "Your account was created",
            Self::PasswordChanged => "Your password was changed",
            Self::SubuserAdded => "You were added to server {{server_name}}",
            Self::SubuserRemoved => "You were removed from server {{server_name}}",
            Self::InstallCompleted => "Server {{server_name}} finished installing",
            Self::ReinstallCompleted => "Server {{server_name}} was reinstalled",
            Self::RestoreCompleted => "Server {{server_name}} restore completed",
            Self::RestoreFailed => "Server {{server_name}} restore failed",
            Self::EmailVerification => "Verify your email",
        }
    }

    /// The default body text.
    #[must_use]
    pub fn default_body(&self) -> &'static str {
        match self {
            Self::ServerCreated => "Server {{name}} at {{ip}} is ready.",
            Self::ServerSuspended => "Server {{name}} at {{ip}} was suspended.",
            Self::ServerUnsuspended => "Server {{name}} at {{ip}} was unsuspended.",
            Self::BandwidthOveruse => {
                "Server {{hostname}} ({{ip}}) used {{usage}} of its bandwidth."
            }
            Self::AutoSuspendWarning => {
                "Server {{hostname}} reached {{usage}} of its CPU allowance."
            }
            Self::AutoSuspended => "Server {{hostname}} was auto-suspended at {{usage}}.",
            Self::BackupResult => "Backup for {{name}} finished with status {{status}}.",
            Self::TaskFailure => "Task {{name}} failed with {{error}}.",
            Self::PasswordReset => "Use code {{code}} to reset your password.",
            Self::TwoFactorCode => "Use code {{code}} to complete your login.",
            Self::AccountCreated => "An account was created for this address.",
            Self::PasswordChanged => "The password for this account was changed.",
            Self::SubuserAdded => "You were added as a subuser of server {{server_name}}.",
            Self::SubuserRemoved => "You were removed as a subuser of server {{server_name}}.",
            Self::InstallCompleted => "Server {{server_name}} finished installing.",
            Self::ReinstallCompleted => "Server {{server_name}} was reinstalled.",
            Self::RestoreCompleted => "The backup restore for server {{server_name}} completed.",
            Self::RestoreFailed => {
                "The backup restore for server {{server_name}} failed: {{reason}}."
            }
            Self::EmailVerification => "Use this link to verify your email: {{link}}",
        }
    }

    /// The default template for the kind.
    ///
    /// # Errors
    ///
    /// Never fails: the default subject and body are never blank.
    pub fn default_template(&self) -> Result<EmailTemplate, DomainError> {
        EmailTemplate::new(
            EmailTemplateId::new(),
            *self,
            self.default_subject().to_owned(),
            self.default_body().to_owned(),
        )
    }
}

/// An editable email template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmailTemplate {
    id: EmailTemplateId,
    kind: EmailTemplateKind,
    subject: String,
    body: String,
}

impl EmailTemplate {
    /// Create a template.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the subject or body is blank.
    pub fn new(
        id: EmailTemplateId,
        kind: EmailTemplateKind,
        subject: String,
        body: String,
    ) -> Result<Self, DomainError> {
        if subject.trim().is_empty() {
            return Err(DomainError::validation("subject", "blank"));
        }
        if body.trim().is_empty() {
            return Err(DomainError::validation("body", "blank"));
        }

        Ok(Self {
            id,
            kind,
            subject,
            body,
        })
    }

    /// The template identifier.
    #[must_use]
    pub fn id(&self) -> EmailTemplateId {
        self.id
    }

    /// The template kind.
    #[must_use]
    pub fn kind(&self) -> EmailTemplateKind {
        self.kind
    }

    /// The subject template.
    #[must_use]
    pub fn subject(&self) -> &str {
        &self.subject
    }

    /// The body template.
    #[must_use]
    pub fn body(&self) -> &str {
        &self.body
    }

    /// Edit the template.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a field is blank.
    pub fn edit(&mut self, subject: String, body: String) -> Result<(), DomainError> {
        if subject.trim().is_empty() {
            return Err(DomainError::validation("subject", "blank"));
        }
        if body.trim().is_empty() {
            return Err(DomainError::validation("body", "blank"));
        }
        self.subject = subject;
        self.body = body;
        Ok(())
    }

    /// Restore the default subject and body for the template's kind.
    pub fn reset_to_default(&mut self) {
        self.subject = self.kind.default_subject().to_owned();
        self.body = self.kind.default_body().to_owned();
    }

    /// Render the template, substituting `{{variable}}` placeholders.
    ///
    /// Unknown placeholders are left untouched so a typo is visible.
    #[must_use]
    pub fn render(&self, variables: &BTreeMap<String, String>) -> RenderedEmail {
        RenderedEmail {
            subject: substitute(&self.subject, variables),
            body: substitute(&self.body, variables),
        }
    }
}

/// A rendered email.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderedEmail {
    /// The rendered subject.
    pub subject: String,
    /// The rendered body.
    pub body: String,
}

fn substitute(template: &str, variables: &BTreeMap<String, String>) -> String {
    let mut rendered = template.to_owned();
    for (name, value) in variables {
        rendered = rendered.replace(&format!("{{{{{name}}}}}"), value);
    }
    rendered
}

/// Renders a system message from its editable template and delivers it.
#[async_trait::async_trait]
pub trait TemplateMailer: Send + Sync {
    /// Render `kind` with `variables` and deliver it to `recipient`.
    ///
    /// Delivery failures are logged, never returned: a system message must not
    /// fail the action that triggered it.
    async fn send_template(
        &self,
        recipient: UserId,
        kind: EmailTemplateKind,
        variables: BTreeMap<String, String>,
    );
}

/// A post-installation script.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recipe {
    id: RecipeId,
    name: String,
    description: String,
    supported_os: Vec<String>,
    script: String,
}

impl Recipe {
    /// Create a recipe.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name or script is blank.
    pub fn new(
        id: RecipeId,
        name: String,
        description: String,
        supported_os: Vec<String>,
        script: String,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        if script.trim().is_empty() {
            return Err(DomainError::validation("script", "empty"));
        }

        Ok(Self {
            id,
            name,
            description,
            supported_os,
            script,
        })
    }

    /// The recipe identifier.
    #[must_use]
    pub fn id(&self) -> RecipeId {
        self.id
    }

    /// The recipe name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The description.
    #[must_use]
    pub fn description(&self) -> &str {
        &self.description
    }

    /// The OS list the recipe supports.
    #[must_use]
    pub fn supported_os(&self) -> &[String] {
        &self.supported_os
    }

    /// The bash script.
    #[must_use]
    pub fn script(&self) -> &str {
        &self.script
    }

    /// Whether the recipe may run on a server with `os`.
    #[must_use]
    pub fn supports_os(&self, os: &str) -> bool {
        self.supported_os
            .iter()
            .any(|supported| supported.eq_ignore_ascii_case(os))
    }

    /// Check that the recipe can run on a server with `os`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the OS is not supported.
    pub fn ensure_os_supported(&self, os: &str) -> Result<(), DomainError> {
        if self.supports_os(os) {
            return Ok(());
        }

        Err(DomainError::validation(
            "os",
            format!("the recipe does not support `{os}`"),
        ))
    }

    /// Edit the recipe.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the script is blank.
    pub fn edit(
        &mut self,
        name: String,
        description: String,
        supported_os: Vec<String>,
        script: String,
    ) -> Result<(), DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        if script.trim().is_empty() {
            return Err(DomainError::validation("script", "empty"));
        }
        self.name = name;
        self.description = description;
        self.supported_os = supported_os;
        self.script = script;
        Ok(())
    }
}

/// The complete supported set of extension hook points.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookPoint {
    /// After a server is created.
    ServerCreate,
    /// After a server is edited.
    ServerEdit,
    /// After a server is deleted.
    ServerDelete,
    /// Before a server starts.
    ServerStart,
    /// Before a server stops.
    ServerStop,
    /// Before a server is suspended.
    ServerSuspend,
    /// Before a server is unsuspended.
    ServerUnsuspend,
    /// After a template is created.
    TemplateCreate,
    /// After a user is created.
    UserCreate,
    /// Before an email is sent.
    EmailSend,
    /// When a server is selected.
    ServerSelect,
    /// When an IP is randomized.
    IpRandomize,
    /// When bandwidth is checked.
    BandwidthCheck,
    /// When a console opens.
    ConsoleOpen,
    /// When a firewall is applied.
    FirewallApply,
    /// When a backup starts.
    BackupStart,
    /// When a backup finishes.
    BackupFinish,
    /// When a VNC session starts.
    VncSessionStart,
    /// After a node registers.
    NodeRegister,
    /// Before a backup is restored.
    BackupRestore,
    /// Before an upgrade.
    Upgrade,
    /// When a theme renders.
    ThemeRender,
    /// When stats cron runs.
    StatsCron,
    /// When hypervisors are listed.
    HypervisorList,
}

impl HookPoint {
    /// Every hook point, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 24] {
        [
            Self::ServerCreate,
            Self::ServerEdit,
            Self::ServerDelete,
            Self::ServerStart,
            Self::ServerStop,
            Self::ServerSuspend,
            Self::ServerUnsuspend,
            Self::TemplateCreate,
            Self::UserCreate,
            Self::EmailSend,
            Self::ServerSelect,
            Self::IpRandomize,
            Self::BandwidthCheck,
            Self::ConsoleOpen,
            Self::FirewallApply,
            Self::BackupStart,
            Self::BackupFinish,
            Self::VncSessionStart,
            Self::NodeRegister,
            Self::BackupRestore,
            Self::Upgrade,
            Self::ThemeRender,
            Self::StatsCron,
            Self::HypervisorList,
        ]
    }

    /// The wire form of the hook point.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ServerCreate => "server_create",
            Self::ServerEdit => "server_edit",
            Self::ServerDelete => "server_delete",
            Self::ServerStart => "server_start",
            Self::ServerStop => "server_stop",
            Self::ServerSuspend => "server_suspend",
            Self::ServerUnsuspend => "server_unsuspend",
            Self::TemplateCreate => "template_create",
            Self::UserCreate => "user_create",
            Self::EmailSend => "email_send",
            Self::ServerSelect => "server_select",
            Self::IpRandomize => "ip_randomize",
            Self::BandwidthCheck => "bandwidth_check",
            Self::ConsoleOpen => "console_open",
            Self::FirewallApply => "firewall_apply",
            Self::BackupStart => "backup_start",
            Self::BackupFinish => "backup_finish",
            Self::VncSessionStart => "vnc_session_start",
            Self::NodeRegister => "node_register",
            Self::BackupRestore => "backup_restore",
            Self::Upgrade => "upgrade",
            Self::ThemeRender => "theme_render",
            Self::StatsCron => "stats_cron",
            Self::HypervisorList => "hypervisor_list",
        }
    }

    /// Whether the hook is an action (runs at the point) or a filter (modifies
    /// values flowing through it).
    #[must_use]
    pub fn is_filter(&self) -> bool {
        matches!(
            self,
            Self::ServerSelect
                | Self::IpRandomize
                | Self::BandwidthCheck
                | Self::EmailSend
                | Self::ThemeRender
                | Self::HypervisorList
        )
    }
}

impl fmt::Display for HookPoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for HookPoint {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        for point in Self::all() {
            if point.as_str() == text {
                return Ok(point);
            }
        }

        Err(DomainError::validation(
            "hook",
            format!("unknown hook point `{text}`"),
        ))
    }
}

/// A registered extension at a hook point.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookRegistration {
    point: HookPoint,
    extension: String,
    priority: i32,
}

impl HookRegistration {
    /// Register an extension at a hook point.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the extension name is blank.
    pub fn new(point: HookPoint, extension: String, priority: i32) -> Result<Self, DomainError> {
        if extension.trim().is_empty() {
            return Err(DomainError::validation("extension", "blank"));
        }

        Ok(Self {
            point,
            extension,
            priority,
        })
    }

    /// The hook point.
    #[must_use]
    pub fn point(&self) -> HookPoint {
        self.point
    }

    /// The extension name.
    #[must_use]
    pub fn extension(&self) -> &str {
        &self.extension
    }

    /// The execution priority; lower runs first.
    #[must_use]
    pub fn priority(&self) -> i32 {
        self.priority
    }
}

/// Run the extensions registered at one hook point in priority order.
#[must_use]
pub fn ordered_hooks(
    registrations: &[HookRegistration],
    point: HookPoint,
) -> Vec<&HookRegistration> {
    let mut matching: Vec<&HookRegistration> = registrations
        .iter()
        .filter(|registration| registration.point() == point)
        .collect();
    matching.sort_by_key(|registration| registration.priority());
    matching
}

/// A server value map flowing through a filter hook.
pub type HookValues = BTreeMap<String, String>;

/// The installed panel TLS certificate, with its private key encrypted at rest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelCertificate {
    domain: String,
    certificate_pem: String,
    private_key_ciphertext: String,
    issuer: String,
    expires_at: jiff::Timestamp,
    self_signed: bool,
}

impl PanelCertificate {
    /// Build a certificate record.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a required field is blank.
    pub fn new(
        domain: String,
        certificate_pem: String,
        private_key_ciphertext: String,
        issuer: String,
        expires_at: jiff::Timestamp,
        self_signed: bool,
    ) -> Result<Self, DomainError> {
        if domain.trim().is_empty() {
            return Err(DomainError::validation("domain", "blank"));
        }
        if certificate_pem.trim().is_empty() {
            return Err(DomainError::validation("certificate_pem", "blank"));
        }
        if private_key_ciphertext.trim().is_empty() {
            return Err(DomainError::validation("private_key", "blank"));
        }
        Ok(Self {
            domain,
            certificate_pem,
            private_key_ciphertext,
            issuer,
            expires_at,
            self_signed,
        })
    }

    /// The domain the certificate covers.
    #[must_use]
    pub fn domain(&self) -> &str {
        &self.domain
    }

    /// The certificate PEM.
    #[must_use]
    pub fn certificate_pem(&self) -> &str {
        &self.certificate_pem
    }

    /// The encrypted private key; never returned by reads.
    #[must_use]
    pub fn private_key_ciphertext(&self) -> &str {
        &self.private_key_ciphertext
    }

    /// The issuer name.
    #[must_use]
    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    /// The expiry instant.
    #[must_use]
    pub fn expires_at(&self) -> jiff::Timestamp {
        self.expires_at
    }

    /// Whether the certificate was self-signed.
    #[must_use]
    pub fn is_self_signed(&self) -> bool {
        self.self_signed
    }
}

/// A panel setting stored in the database.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelSetting {
    key: String,
    value: String,
    read_only: bool,
}

impl PanelSetting {
    /// Build a setting.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the key is blank.
    pub fn new(key: String, value: String, read_only: bool) -> Result<Self, DomainError> {
        if key.trim().is_empty() {
            return Err(DomainError::validation("key", "blank"));
        }

        Ok(Self {
            key,
            value,
            read_only,
        })
    }

    /// The setting key.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The setting value.
    #[must_use]
    pub fn value(&self) -> &str {
        &self.value
    }

    /// Whether the value is locked by the environment.
    #[must_use]
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Change the value.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the setting is read-only.
    pub fn set_value(&mut self, value: String) -> Result<(), DomainError> {
        if self.read_only {
            return Err(DomainError::conflict("the setting is read-only"));
        }
        self.value = value;
        Ok(())
    }
}

/// Maintenance mode and panel operation flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PanelOperations {
    maintenance: bool,
    update_running: bool,
}

impl PanelOperations {
    /// Whether maintenance mode is on.
    #[must_use]
    pub fn maintenance(&self) -> bool {
        self.maintenance
    }

    /// Enable or disable maintenance mode.
    pub fn set_maintenance(&mut self, enabled: bool) {
        self.maintenance = enabled;
    }

    /// Whether an update is running.
    #[must_use]
    pub fn update_running(&self) -> bool {
        self.update_running
    }

    /// Mark an update as running or finished.
    pub fn set_update_running(&mut self, running: bool) {
        self.update_running = running;
    }

    /// Whether a write operation by `actor_is_admin` must be refused.
    ///
    /// Maintenance blocks non-administrators with 503; an update blocks
    /// configuration changes with 409 for everyone.
    #[must_use]
    pub fn refuse_write(&self, actor_is_admin: bool) -> Option<WriteRefusal> {
        if self.update_running {
            return Some(WriteRefusal::UpdateInProgress);
        }
        if self.maintenance && !actor_is_admin {
            return Some(WriteRefusal::Maintenance);
        }
        None
    }
}

/// Why a write operation was refused by panel operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WriteRefusal {
    /// Maintenance mode is on for a non-administrator.
    Maintenance,
    /// An update is running.
    UpdateInProgress,
}

/// The support access grant for the panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupportGrant {
    expires_at: jiff::Timestamp,
    revoked: bool,
    /// SHA-256 hex of the support token, when one was issued.
    #[serde(default)]
    token_hash: Option<String>,
}

impl SupportGrant {
    /// Grant support access until `expires_at`.
    #[must_use]
    pub fn new(expires_at: jiff::Timestamp) -> Self {
        Self {
            expires_at,
            revoked: false,
            token_hash: None,
        }
    }

    /// Attach the hash of the support token that authenticates the support
    /// identity while the grant is active.
    #[must_use]
    pub fn with_token_hash(mut self, token_hash: String) -> Self {
        self.token_hash = Some(token_hash);
        self
    }

    /// The support token hash, when one was issued.
    #[must_use]
    pub fn token_hash(&self) -> Option<&str> {
        self.token_hash.as_deref()
    }

    /// Revoke the grant.
    pub fn revoke(&mut self) {
        self.revoked = true;
    }

    /// When the grant expires.
    #[must_use]
    pub fn expires_at(&self) -> jiff::Timestamp {
        self.expires_at
    }

    /// Whether the grant was revoked.
    #[must_use]
    pub fn is_revoked(&self) -> bool {
        self.revoked
    }

    /// Whether the grant is active at `now`.
    #[must_use]
    pub fn is_active(&self, now: jiff::Timestamp) -> bool {
        !self.revoked && now < self.expires_at
    }
}

/// A single server member of a universal search result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHit {
    /// The record kind (`server`, `user`, `node`, `template`, `iso`, `ip`, `ip-pool`).
    pub kind: String,
    /// The record identifier.
    pub id: String,
    /// The display label.
    pub label: String,
}

/// A virtualization kind a node serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VirtualizationKind {
    /// VMs.
    Vm,
    /// Containers.
    Container,
    /// Game servers.
    Game,
    /// Firecracker microVMs.
    MicroVm,
    /// `VirtAI` workloads.
    VirtAi,
}

impl VirtualizationKind {
    /// Every kind, in declaration order.
    #[must_use]
    pub fn all() -> [Self; 5] {
        [
            Self::Vm,
            Self::Container,
            Self::Game,
            Self::MicroVm,
            Self::VirtAi,
        ]
    }

    /// The wire form of the kind.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Vm => "vm",
            Self::Container => "container",
            Self::Game => "game",
            Self::MicroVm => "microvm",
            Self::VirtAi => "virtai",
        }
    }
}

/// The virtualization kinds configured on a node.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct NodeVirtualization {
    kinds: std::collections::BTreeSet<VirtualizationKind>,
}

impl NodeVirtualization {
    /// Configure the kinds a node accepts.
    pub fn set_kinds(&mut self, kinds: impl IntoIterator<Item = VirtualizationKind>) {
        self.kinds = kinds.into_iter().collect();
    }

    /// The configured kinds.
    #[must_use]
    pub fn kinds(&self) -> &std::collections::BTreeSet<VirtualizationKind> {
        &self.kinds
    }

    /// Whether the node accepts a kind.
    #[must_use]
    pub fn accepts(&self, kind: VirtualizationKind) -> bool {
        self.kinds.contains(&kind)
    }

    /// Refuse creation for an unconfigured kind.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the kind is not configured.
    pub fn ensure_accepts(&self, kind: VirtualizationKind) -> Result<(), DomainError> {
        if self.accepts(kind) {
            return Ok(());
        }

        Err(DomainError::validation(
            "kind",
            format!("the node does not serve `{}`", kind.as_str()),
        ))
    }
}

/// The license state reported to the administrator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LicenseInfo {
    valid: bool,
    expires_at: Option<jiff::Timestamp>,
    limits: BTreeMap<String, String>,
}

impl LicenseInfo {
    /// Build a license report.
    #[must_use]
    pub fn new(
        valid: bool,
        expires_at: Option<jiff::Timestamp>,
        limits: BTreeMap<String, String>,
    ) -> Self {
        Self {
            valid,
            expires_at,
            limits,
        }
    }

    /// Whether the license is valid.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.valid
    }

    /// The expiry, when any.
    #[must_use]
    pub fn expires_at(&self) -> Option<jiff::Timestamp> {
        self.expires_at
    }

    /// The reported limits.
    #[must_use]
    pub fn limits(&self) -> &BTreeMap<String, String> {
        &self.limits
    }

    /// The warning shown when the license is invalid or expired at `now`.
    #[must_use]
    pub fn warning(&self, now: jiff::Timestamp) -> Option<String> {
        if !self.valid {
            return Some("the panel license is invalid".to_owned());
        }
        match self.expires_at {
            Some(expires) if now >= expires => {
                Some(format!("the panel license expired at {expires}"))
            }
            _ => None,
        }
    }
}

/// Cloud setup: a region backed by a node group with default templates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudSetup {
    region: String,
    node_group: crate::ids::NodeGroupId,
    default_template_ids: Vec<uuid::Uuid>,
}

impl CloudSetup {
    /// Configure a cloud region.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the region name is blank.
    pub fn new(
        region: String,
        node_group: crate::ids::NodeGroupId,
        default_template_ids: Vec<uuid::Uuid>,
    ) -> Result<Self, DomainError> {
        if region.trim().is_empty() {
            return Err(DomainError::validation("region", "blank"));
        }

        Ok(Self {
            region,
            node_group,
            default_template_ids,
        })
    }

    /// The region name.
    #[must_use]
    pub fn region(&self) -> &str {
        &self.region
    }

    /// The node group serving the region.
    #[must_use]
    pub fn node_group(&self) -> crate::ids::NodeGroupId {
        self.node_group
    }

    /// The default templates for the region.
    #[must_use]
    pub fn default_template_ids(&self) -> &[uuid::Uuid] {
        &self.default_template_ids
    }
}

/// A universal search query restricted to what an actor may see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchQuery {
    /// The search text.
    pub text: String,
    /// The user performing the search.
    pub actor: UserId,
    /// Whether the actor is an administrator.
    pub actor_is_admin: bool,
}

impl SearchQuery {
    /// Whether a server owned by `owner` is visible to the searching actor.
    #[must_use]
    pub fn can_see_server(&self, owner: UserId) -> bool {
        self.actor_is_admin || owner == self.actor
    }
}

/// A server record summary used to demonstrate the universal search filter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchableServer {
    /// The server identifier.
    pub id: ServerId,
    /// The owner.
    pub owner: UserId,
    /// The name.
    pub name: String,
}

/// Filter servers a search query may see.
#[must_use]
pub fn visible_servers(query: &SearchQuery, servers: &[SearchableServer]) -> Vec<SearchHit> {
    let needle = query.text.to_lowercase();
    servers
        .iter()
        .filter(|server| query.can_see_server(server.owner))
        .filter(|server| server.name.to_lowercase().contains(&needle))
        .map(|server| SearchHit {
            kind: "server".to_owned(),
            id: server.id.to_string(),
            label: server.name.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(second: i64) -> jiff::Timestamp {
        jiff::Timestamp::from_second(second).expect("valid instant")
    }

    #[test]
    fn notice_shows_only_to_its_audience_until_dismissed() {
        let user = UserId::new();
        let mut notice = Notice::new(
            NoticeId::new(),
            "Maintenance".to_owned(),
            "Saturday 02:00 UTC".to_owned(),
            NoticeAudience::All,
        )
        .expect("valid notice");

        assert!(notice.shows_to(user, false));
        notice.dismiss(user);
        assert!(!notice.shows_to(user, false));

        let admin_notice = Notice::new(
            NoticeId::new(),
            "Admin".to_owned(),
            "Body".to_owned(),
            NoticeAudience::Admins,
        )
        .expect("valid notice");
        assert!(!admin_notice.shows_to(user, false));
        assert!(admin_notice.shows_to(user, true));
    }

    #[test]
    fn notice_requires_title_and_body() {
        assert!(
            Notice::new(
                NoticeId::new(),
                " ".to_owned(),
                "body".to_owned(),
                NoticeAudience::All,
            )
            .is_err()
        );
    }

    #[test]
    fn notice_edit_replaces_fields_and_keeps_dismissals() {
        let user = UserId::new();
        let mut notice = Notice::new(
            NoticeId::new(),
            "Old".to_owned(),
            "Old body".to_owned(),
            NoticeAudience::All,
        )
        .expect("valid notice");
        notice.dismiss(user);

        notice
            .edit(
                "New".to_owned(),
                "New body".to_owned(),
                NoticeAudience::Users(vec![user]),
            )
            .expect("valid edit");

        assert_eq!(notice.title(), "New");
        assert_eq!(notice.body(), "New body");
        assert_eq!(notice.audience(), &NoticeAudience::Users(vec![user]));
        assert!(!notice.shows_to(user, false));
        assert!(
            notice
                .edit(" ".to_owned(), "Body".to_owned(), NoticeAudience::All)
                .is_err()
        );
    }

    #[test]
    fn email_template_renders_variables() {
        let template = EmailTemplate::new(
            EmailTemplateId::new(),
            EmailTemplateKind::BandwidthOveruse,
            "{{hostname}} over bandwidth".to_owned(),
            "Server {{hostname}} ({{ip}}) used {{usage}}".to_owned(),
        )
        .expect("valid template");
        let mut variables = BTreeMap::new();
        variables.insert("hostname".to_owned(), "web-1".to_owned());
        variables.insert("ip".to_owned(), "10.0.0.10".to_owned());
        variables.insert("usage".to_owned(), "105%".to_owned());

        let rendered = template.render(&variables);

        assert_eq!(rendered.subject, "web-1 over bandwidth");
        assert_eq!(rendered.body, "Server web-1 (10.0.0.10) used 105%");
        assert!(
            EmailTemplateKind::BandwidthOveruse
                .variables()
                .contains(&"hostname")
        );
    }

    #[test]
    fn smtp_settings_require_host_and_port() {
        assert!(
            EmailSettings::new(
                MailTransport::Smtp,
                " ".to_owned(),
                587,
                String::new(),
                "panel@example.test".to_owned(),
            )
            .is_err()
        );
        let mut settings = EmailSettings::new(
            MailTransport::Smtp,
            "smtp.example.test".to_owned(),
            587,
            "mailer".to_owned(),
            "panel@example.test".to_owned(),
        )
        .expect("valid settings");
        assert!(!settings.has_password());
        settings.set_password(Some("enc:v1:pw".to_owned()));
        assert!(settings.has_password());
    }

    #[test]
    fn recipe_requires_a_script_and_checks_os() {
        let error = Recipe::new(
            RecipeId::new(),
            "hardening".to_owned(),
            String::new(),
            vec!["ubuntu".to_owned()],
            " ".to_owned(),
        )
        .expect_err("empty script");
        assert!(matches!(error, DomainError::Validation { field, .. } if field == "script"));

        let recipe = Recipe::new(
            RecipeId::new(),
            "hardening".to_owned(),
            "Disable root login".to_owned(),
            vec!["ubuntu".to_owned()],
            "#!/bin/bash\nset -e\n".to_owned(),
        )
        .expect("valid recipe");
        recipe
            .ensure_os_supported("Ubuntu")
            .expect("case-insensitive match");
        let mismatch = recipe
            .ensure_os_supported("debian")
            .expect_err("unsupported os");
        assert!(matches!(mismatch, DomainError::Validation { field, .. } if field == "os"));
    }

    #[test]
    fn hook_points_round_trip_and_order_by_priority() {
        for point in HookPoint::all() {
            assert_eq!(HookPoint::from_str(point.as_str()).expect("known"), point);
        }
        assert!(HookPoint::from_str("after_everything").is_err());

        let registrations = vec![
            HookRegistration::new(HookPoint::ServerCreate, "second".to_owned(), 20).expect("valid"),
            HookRegistration::new(HookPoint::ServerCreate, "first".to_owned(), 10).expect("valid"),
            HookRegistration::new(HookPoint::ConsoleOpen, "console".to_owned(), 1).expect("valid"),
        ];
        let ordered = ordered_hooks(&registrations, HookPoint::ServerCreate);
        assert_eq!(ordered.len(), 2);
        assert_eq!(ordered[0].extension(), "first");
        assert!(HookPoint::ServerSelect.is_filter());
        assert!(!HookPoint::ServerCreate.is_filter());
    }

    #[test]
    fn read_only_setting_refuses_changes() {
        let mut setting =
            PanelSetting::new("site.url".to_owned(), "https://panel.test".to_owned(), true)
                .expect("valid");
        let error = setting
            .set_value("https://other.test".to_owned())
            .expect_err("read-only");
        assert!(matches!(error, DomainError::Conflict(_)));

        let mut editable =
            PanelSetting::new("site.name".to_owned(), "Leaf".to_owned(), false).expect("valid");
        editable
            .set_value("Acme".to_owned())
            .expect("writable setting");
        assert_eq!(editable.value(), "Acme");
    }

    #[test]
    fn maintenance_blocks_users_but_not_admins_and_updates_block_everyone() {
        let mut operations = PanelOperations::default();
        operations.set_maintenance(true);
        assert_eq!(
            operations.refuse_write(false),
            Some(WriteRefusal::Maintenance)
        );
        assert_eq!(operations.refuse_write(true), None);

        operations.set_update_running(true);
        assert_eq!(
            operations.refuse_write(true),
            Some(WriteRefusal::UpdateInProgress)
        );
    }

    #[test]
    fn support_grant_expires_and_can_be_revoked() {
        let mut grant = SupportGrant::new(at(3600));
        assert!(grant.is_active(at(0)));
        assert!(!grant.is_active(at(3600)));
        grant.revoke();
        assert!(!grant.is_active(at(0)));
    }

    #[test]
    fn universal_search_respects_visibility() {
        let owner = UserId::new();
        let server = SearchableServer {
            id: ServerId::new(),
            owner,
            name: "web-1".to_owned(),
        };
        let servers = vec![server];

        let own = SearchQuery {
            text: "web".to_owned(),
            actor: owner,
            actor_is_admin: false,
        };
        assert_eq!(visible_servers(&own, &servers).len(), 1);

        let stranger = SearchQuery {
            text: "web".to_owned(),
            actor: UserId::new(),
            actor_is_admin: false,
        };
        assert_eq!(visible_servers(&stranger, &servers), Vec::new());

        let admin = SearchQuery {
            text: "web".to_owned(),
            actor: UserId::new(),
            actor_is_admin: true,
        };
        assert_eq!(visible_servers(&admin, &servers).len(), 1);
    }

    #[test]
    fn node_accepts_only_configured_kinds() {
        let mut node = NodeVirtualization::default();
        node.set_kinds([VirtualizationKind::Vm, VirtualizationKind::Container]);

        node.ensure_accepts(VirtualizationKind::Vm)
            .expect("configured");
        let error = node
            .ensure_accepts(VirtualizationKind::Game)
            .expect_err("not configured");
        assert!(matches!(error, DomainError::Validation { field, .. } if field == "kind"));
    }

    #[test]
    fn expired_license_warns_without_disabling() {
        let info = LicenseInfo::new(true, Some(at(100)), BTreeMap::new());
        assert!(info.warning(at(50)).is_none());
        let warning = info.warning(at(100)).expect("expired warning");
        assert!(warning.contains("expired"));
        assert!(info.is_valid());

        let invalid = LicenseInfo::new(false, None, BTreeMap::new());
        assert!(invalid.warning(at(0)).is_some());
    }

    #[test]
    fn cloud_setup_requires_a_region() {
        assert!(
            CloudSetup::new(" ".to_owned(), crate::ids::NodeGroupId::new(), Vec::new(),).is_err()
        );
        let setup = CloudSetup::new(
            "eu-west".to_owned(),
            crate::ids::NodeGroupId::new(),
            vec![uuid::Uuid::now_v7()],
        )
        .expect("valid setup");
        assert_eq!(setup.region(), "eu-west");
        assert_eq!(setup.default_template_ids().len(), 1);
    }
}
