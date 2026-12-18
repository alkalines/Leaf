//! Operational and operations settings an administrator changes at runtime.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// The default file edit limit, in bytes.
pub const DEFAULT_FILE_EDIT_LIMIT_BYTES: u64 = 1024 * 1024;
/// The default transfer batch timeout, in minutes.
pub const DEFAULT_TRANSFER_BATCH_TIMEOUT_MINUTES: u32 = 60;
/// The default backup throttle period, in minutes.
pub const DEFAULT_BACKUP_THROTTLE_PERIOD_MINUTES: u32 = 60;
/// The default activity retention, in days.
pub const DEFAULT_ACTIVITY_RETENTION_DAYS: u32 = 30;
/// The default webhook delivery retention, in days.
pub const DEFAULT_WEBHOOK_RETENTION_DAYS: u32 = 30;
/// The default webhook delivery timeout, in seconds.
pub const DEFAULT_WEBHOOK_TIMEOUT_SECONDS: u32 = 5;
/// The default extension import size limit, in bytes.
pub const DEFAULT_EXTENSION_IMPORT_SIZE_LIMIT_BYTES: u64 = 100 * 1024 * 1024;
/// The default lower bound of the client allocation port range.
pub const DEFAULT_ALLOCATION_PORT_START: u16 = 1024;
/// The default upper bound of the client allocation port range.
pub const DEFAULT_ALLOCATION_PORT_END: u16 = 65535;

/// How memory and disk sizes are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayUnits {
    /// Binary prefixes: 1024 MB is 1 GiB.
    Binary,
    /// Decimal prefixes: 1000 MB is 1 GB.
    Decimal,
}

impl DisplayUnits {
    /// The wire form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Binary => "binary",
            Self::Decimal => "decimal",
        }
    }

    /// Format a memory size in megabytes.
    #[must_use]
    pub fn format_memory_mb(self, memory_mb: u64) -> String {
        match self {
            Self::Binary => {
                if memory_mb >= 1024 {
                    let whole = memory_mb / 1024;
                    let remainder = memory_mb % 1024;
                    if remainder == 0 {
                        format!("{whole} GiB")
                    } else {
                        let tenths = remainder * 10 / 1024;
                        format!("{whole}.{tenths} GiB")
                    }
                } else {
                    format!("{memory_mb} MiB")
                }
            }
            Self::Decimal => {
                if memory_mb >= 1000 {
                    let whole = memory_mb / 1000;
                    let remainder = memory_mb % 1000;
                    if remainder == 0 {
                        format!("{whole} GB")
                    } else {
                        let tenths = remainder * 10 / 1000;
                        format!("{whole}.{tenths} GB")
                    }
                } else {
                    format!("{memory_mb} MB")
                }
            }
        }
    }
}

impl fmt::Display for DisplayUnits {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for DisplayUnits {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text.trim() {
            "binary" => Ok(Self::Binary),
            "decimal" => Ok(Self::Decimal),
            other => Err(DomainError::validation(
                "display_units",
                format!("unknown display units `{other}`"),
            )),
        }
    }
}

/// How wide the panel layout is rendered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayWidth {
    /// The standard content width.
    Normal,
    /// A wider content area.
    Wide,
}

impl DisplayWidth {
    /// The wire form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Wide => "wide",
        }
    }
}

impl fmt::Display for DisplayWidth {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for DisplayWidth {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text.trim() {
            "normal" => Ok(Self::Normal),
            "wide" => Ok(Self::Wide),
            other => Err(DomainError::validation(
                "display_width",
                format!("unknown display width `{other}`"),
            )),
        }
    }
}

/// Where the primary navigation is placed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NavigationLayout {
    /// A sidebar.
    Side,
    /// A top bar.
    Top,
}

impl NavigationLayout {
    /// The wire form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Side => "side",
            Self::Top => "top",
        }
    }
}

impl fmt::Display for NavigationLayout {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for NavigationLayout {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text.trim() {
            "side" => Ok(Self::Side),
            "top" => Ok(Self::Top),
            other => Err(DomainError::validation(
                "navigation_layout",
                format!("unknown navigation layout `{other}`"),
            )),
        }
    }
}

/// An inclusive port range clients may allocate from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortRange {
    start: u16,
    end: u16,
}

impl PortRange {
    /// Build a validated port range.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a zero port or an inverted
    /// range.
    pub fn new(start: u16, end: u16) -> Result<Self, DomainError> {
        if start == 0 || end == 0 {
            return Err(DomainError::validation(
                "allocation_port_range",
                "port 0 is invalid",
            ));
        }
        if end < start {
            return Err(DomainError::validation(
                "allocation_port_range",
                "inverted range",
            ));
        }
        Ok(Self { start, end })
    }

    /// The first port.
    #[must_use]
    pub fn start(self) -> u16 {
        self.start
    }

    /// The last port.
    #[must_use]
    pub fn end(self) -> u16 {
        self.end
    }

    /// Whether `port` is inside the range.
    #[must_use]
    pub fn contains(self, port: u16) -> bool {
        port >= self.start && port <= self.end
    }

    /// Parse `start-end`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for malformed bounds.
    pub fn parse(text: &str) -> Result<Self, DomainError> {
        let (start, end) = text.split_once('-').ok_or_else(|| {
            DomainError::validation("allocation_port_range", "expected start-end")
        })?;
        let start = start
            .trim()
            .parse::<u16>()
            .map_err(|_| DomainError::validation("allocation_port_range", "malformed start"))?;
        let end = end
            .trim()
            .parse::<u16>()
            .map_err(|_| DomainError::validation("allocation_port_range", "malformed end"))?;
        Self::new(start, end)
    }
}

/// A resource-consuming action whose rate limit an administrator configures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RateLimitActionSetting {
    /// Opening a server websocket.
    Websocket,
    /// Creating a server allocation.
    AllocationCreate,
    /// Restoring a backup.
    BackupRestore,
    /// Creating a server database.
    DatabaseCreate,
    /// Creating a server schedule.
    ScheduleCreate,
    /// Adding a server subuser.
    SubuserCreate,
    /// Pulling a remote URL into a server file.
    FilePull,
}

impl RateLimitActionSetting {
    /// Every configurable action.
    pub const ALL: &'static [Self] = &[
        Self::Websocket,
        Self::AllocationCreate,
        Self::BackupRestore,
        Self::DatabaseCreate,
        Self::ScheduleCreate,
        Self::SubuserCreate,
        Self::FilePull,
    ];

    /// The wire and storage name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Websocket => "websocket",
            Self::AllocationCreate => "allocation-create",
            Self::BackupRestore => "backup-restore",
            Self::DatabaseCreate => "database-create",
            Self::ScheduleCreate => "schedule-create",
            Self::SubuserCreate => "subuser-create",
            Self::FilePull => "file-pull",
        }
    }

    /// The default policy for this action.
    #[must_use]
    pub const fn default_limit(self) -> RateLimitSetting {
        match self {
            Self::Websocket => RateLimitSetting {
                limit: 60,
                period_seconds: 60,
            },
            Self::AllocationCreate
            | Self::BackupRestore
            | Self::DatabaseCreate
            | Self::ScheduleCreate
            | Self::SubuserCreate
            | Self::FilePull => RateLimitSetting {
                limit: 10,
                period_seconds: 60,
            },
        }
    }
}

impl fmt::Display for RateLimitActionSetting {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for RateLimitActionSetting {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .iter()
            .copied()
            .find(|action| action.as_str() == text.trim())
            .ok_or_else(|| {
                DomainError::validation("rate_limits", format!("unknown action `{text}`"))
            })
    }
}

/// One action's rolling-window allowance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateLimitSetting {
    limit: u32,
    period_seconds: u64,
}

impl RateLimitSetting {
    /// Build a validated allowance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the limit or period is zero.
    pub fn new(limit: u32, period_seconds: u64) -> Result<Self, DomainError> {
        if limit == 0 {
            return Err(DomainError::validation("rate_limit", "must be positive"));
        }
        if period_seconds == 0 {
            return Err(DomainError::validation(
                "rate_limit_period",
                "must be positive",
            ));
        }
        Ok(Self {
            limit,
            period_seconds,
        })
    }

    /// How many requests are allowed in the period.
    #[must_use]
    pub fn limit(self) -> u32 {
        self.limit
    }

    /// The length of the rolling window, in seconds.
    #[must_use]
    pub fn period_seconds(self) -> u64 {
        self.period_seconds
    }
}

/// A notification event governed by the mail toggles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MailNotification {
    /// An account was created.
    AccountCreated,
    /// A subuser was added to a server.
    SubuserAdded,
    /// A subuser was removed from a server.
    SubuserRemoved,
    /// A server installation completed.
    InstallCompleted,
    /// A server reinstall completed.
    ReinstallCompleted,
    /// A backup completed.
    BackupCompleted,
    /// A backup restore completed.
    RestoreCompleted,
    /// A backup restore failed.
    RestoreFailed,
}

/// Installation mail notification toggles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the toggles are independent mail notification flags"
)]
pub struct MailNotifications {
    enabled: bool,
    account_created: bool,
    subuser_added: bool,
    subuser_removed: bool,
    install_completed: bool,
    reinstall_completed: bool,
    #[serde(default = "default_mail_toggle")]
    backup_completed: bool,
    #[serde(default = "default_mail_toggle")]
    restore_completed: bool,
    #[serde(default = "default_mail_toggle")]
    restore_failed: bool,
}

impl Default for MailNotifications {
    fn default() -> Self {
        Self {
            enabled: true,
            account_created: true,
            subuser_added: true,
            subuser_removed: true,
            install_completed: true,
            reinstall_completed: true,
            backup_completed: true,
            restore_completed: true,
            restore_failed: true,
        }
    }
}

impl MailNotifications {
    /// Whether installation mail notifications are enabled at all.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Whether account-created mail is sent.
    #[must_use]
    pub fn account_created(&self) -> bool {
        self.account_created
    }

    /// Whether subuser-added mail is sent.
    #[must_use]
    pub fn subuser_added(&self) -> bool {
        self.subuser_added
    }

    /// Whether subuser-removed mail is sent.
    #[must_use]
    pub fn subuser_removed(&self) -> bool {
        self.subuser_removed
    }

    /// Whether install-completed mail is sent.
    #[must_use]
    pub fn install_completed(&self) -> bool {
        self.install_completed
    }

    /// Whether reinstall-completed mail is sent.
    #[must_use]
    pub fn reinstall_completed(&self) -> bool {
        self.reinstall_completed
    }

    /// Whether backup-completed mail is sent.
    #[must_use]
    pub fn backup_completed(&self) -> bool {
        self.backup_completed
    }

    /// Whether restore-completed mail is sent.
    #[must_use]
    pub fn restore_completed(&self) -> bool {
        self.restore_completed
    }

    /// Whether restore-failed mail is sent.
    #[must_use]
    pub fn restore_failed(&self) -> bool {
        self.restore_failed
    }
    /// Whether `event` should produce a notification mail.
    #[must_use]
    pub fn allows(&self, event: MailNotification) -> bool {
        if !self.enabled {
            return false;
        }
        match event {
            MailNotification::AccountCreated => self.account_created,
            MailNotification::SubuserAdded => self.subuser_added,
            MailNotification::SubuserRemoved => self.subuser_removed,
            MailNotification::InstallCompleted => self.install_completed,
            MailNotification::ReinstallCompleted => self.reinstall_completed,
            MailNotification::BackupCompleted => self.backup_completed,
            MailNotification::RestoreCompleted => self.restore_completed,
            MailNotification::RestoreFailed => self.restore_failed,
        }
    }
}

/// Runtime operational and operations settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the settings aggregate carries independent feature and retention flags"
)]
pub struct PanelSettings {
    display_units: DisplayUnits,
    display_width: DisplayWidth,
    navigation_layout: NavigationLayout,
    #[serde(default = "default_language")]
    default_language: String,
    client_allocations_enabled: bool,
    client_databases_enabled: bool,
    #[serde(default = "default_true")]
    client_databases_allow_random: bool,
    allocation_creation_enabled: bool,
    allocation_port_range: PortRange,
    editable_server_descriptions: bool,
    file_edit_limit_bytes: u64,
    transfer_batch_timeout_minutes: u32,
    backup_throttle_limit: u32,
    backup_throttle_period_minutes: u32,
    captcha_enabled: bool,
    captcha_provider: String,
    mail_notifications: MailNotifications,
    activity_retention_days: u32,
    activity_hide_admin: bool,
    webhook_retention_days: u32,
    webhook_timeout_seconds: u32,
    rate_limits: BTreeMap<RateLimitActionSetting, RateLimitSetting>,
    dashboard_update_entry: bool,
    extension_safe_mode: bool,
    extension_development_mode: bool,
    extension_import_size_limit_bytes: u64,
    extension_hub_url: String,
    extension_hub_username: String,
    extension_hub_token: Option<String>,
}

impl Default for PanelSettings {
    fn default() -> Self {
        let rate_limits = RateLimitActionSetting::ALL
            .iter()
            .copied()
            .map(|action| (action, action.default_limit()))
            .collect();
        Self {
            display_units: DisplayUnits::Binary,
            display_width: DisplayWidth::Normal,
            navigation_layout: NavigationLayout::Side,
            client_allocations_enabled: false,
            client_databases_enabled: true,
            client_databases_allow_random: true,
            allocation_creation_enabled: false,
            allocation_port_range: PortRange {
                start: DEFAULT_ALLOCATION_PORT_START,
                end: DEFAULT_ALLOCATION_PORT_END,
            },
            editable_server_descriptions: true,
            file_edit_limit_bytes: DEFAULT_FILE_EDIT_LIMIT_BYTES,
            transfer_batch_timeout_minutes: DEFAULT_TRANSFER_BATCH_TIMEOUT_MINUTES,
            backup_throttle_limit: 0,
            backup_throttle_period_minutes: DEFAULT_BACKUP_THROTTLE_PERIOD_MINUTES,
            captcha_enabled: false,
            captcha_provider: "none".to_owned(),
            mail_notifications: MailNotifications::default(),
            activity_retention_days: DEFAULT_ACTIVITY_RETENTION_DAYS,
            default_language: leaf_kernel::language::DEFAULT_LANGUAGE.to_owned(),
            activity_hide_admin: false,
            webhook_retention_days: DEFAULT_WEBHOOK_RETENTION_DAYS,
            webhook_timeout_seconds: DEFAULT_WEBHOOK_TIMEOUT_SECONDS,
            rate_limits,
            dashboard_update_entry: true,
            extension_safe_mode: false,
            extension_development_mode: false,
            extension_import_size_limit_bytes: DEFAULT_EXTENSION_IMPORT_SIZE_LIMIT_BYTES,
            extension_hub_url: String::new(),
            extension_hub_username: String::new(),
            extension_hub_token: None,
        }
    }
}

/// Every leaf setting key, in the order the environment locks enumerate them.
pub const PANEL_SETTING_KEYS: &[&str] = &[
    "display_units",
    "display_width",
    "navigation_layout",
    "default_language",
    "client_allocations_enabled",
    "client_databases_enabled",
    "client_databases_allow_random",
    "allocation_creation_enabled",
    "allocation_port_range",
    "editable_server_descriptions",
    "file_edit_limit_bytes",
    "transfer_batch_timeout_minutes",
    "backup_throttle_limit",
    "backup_throttle_period_minutes",
    "captcha_enabled",
    "captcha_provider",
    "mail_notifications.enabled",
    "mail_notifications.account_created",
    "mail_notifications.subuser_added",
    "mail_notifications.subuser_removed",
    "mail_notifications.install_completed",
    "mail_notifications.reinstall_completed",
    "mail_notifications.backup_completed",
    "mail_notifications.restore_completed",
    "mail_notifications.restore_failed",
    "activity_retention_days",
    "activity_hide_admin",
    "webhook_retention_days",
    "webhook_timeout_seconds",
    "rate_limits.websocket.limit",
    "rate_limits.websocket.period_seconds",
    "rate_limits.allocation-create.limit",
    "rate_limits.allocation-create.period_seconds",
    "rate_limits.backup-restore.limit",
    "rate_limits.backup-restore.period_seconds",
    "rate_limits.database-create.limit",
    "rate_limits.database-create.period_seconds",
    "rate_limits.schedule-create.limit",
    "rate_limits.schedule-create.period_seconds",
    "rate_limits.subuser-create.limit",
    "rate_limits.subuser-create.period_seconds",
    "rate_limits.file-pull.limit",
    "rate_limits.file-pull.period_seconds",
    "dashboard_update_entry",
    "extension_safe_mode",
    "extension_development_mode",
    "extension_import_size_limit_bytes",
    "extension_hub_url",
    "extension_hub_username",
    "extension_hub_token",
];

impl PanelSettings {
    /// The default runtime settings with the installation default language
    /// applied.
    #[must_use]
    pub fn with_default_language(mut self, language: impl Into<String>) -> Self {
        self.default_language = language.into();
        self
    }

    /// The display units.
    #[must_use]
    pub fn display_units(&self) -> DisplayUnits {
        self.display_units
    }

    /// The display width.
    #[must_use]
    pub fn display_width(&self) -> DisplayWidth {
        self.display_width
    }

    /// The navigation layout.
    #[must_use]
    pub fn navigation_layout(&self) -> NavigationLayout {
        self.navigation_layout
    }

    /// Whether clients may add allocations.
    #[must_use]
    pub fn client_allocations_enabled(&self) -> bool {
        self.client_allocations_enabled
    }

    /// Whether clients may manage databases.
    #[must_use]
    pub fn client_databases_enabled(&self) -> bool {
        self.client_databases_enabled
    }

    /// Whether clients may pick a random database host and generate a missing
    /// name.
    #[must_use]
    pub fn client_databases_allow_random(&self) -> bool {
        self.client_databases_allow_random
    }

    /// Whether clients may create new allocations.
    #[must_use]
    pub fn allocation_creation_enabled(&self) -> bool {
        self.allocation_creation_enabled
    }

    /// The port range clients may allocate from.
    #[must_use]
    pub fn allocation_port_range(&self) -> PortRange {
        self.allocation_port_range
    }

    /// Whether owners may edit server descriptions.
    #[must_use]
    pub fn editable_server_descriptions(&self) -> bool {
        self.editable_server_descriptions
    }

    /// The largest file the editor reads or writes, in bytes.
    #[must_use]
    pub fn file_edit_limit_bytes(&self) -> u64 {
        self.file_edit_limit_bytes
    }

    /// How long a batch transfer item may wait, in minutes.
    #[must_use]
    pub fn transfer_batch_timeout_minutes(&self) -> u32 {
        self.transfer_batch_timeout_minutes
    }

    /// How many backups are allowed per throttle period; zero disables the
    /// throttle.
    #[must_use]
    pub fn backup_throttle_limit(&self) -> u32 {
        self.backup_throttle_limit
    }

    /// The backup throttle period, in minutes.
    #[must_use]
    pub fn backup_throttle_period_minutes(&self) -> u32 {
        self.backup_throttle_period_minutes
    }

    /// Whether captcha is enabled.
    #[must_use]
    pub fn captcha_enabled(&self) -> bool {
        self.captcha_enabled
    }

    /// The captcha provider name.
    #[must_use]
    pub fn captcha_provider(&self) -> &str {
        &self.captcha_provider
    }

    /// The mail notification toggles.
    #[must_use]
    pub fn mail_notifications(&self) -> &MailNotifications {
        &self.mail_notifications
    }

    /// How many days activity records are kept.
    #[must_use]
    pub fn activity_retention_days(&self) -> u32 {
        self.activity_retention_days
    }

    /// The installation default language.
    #[must_use]
    pub fn default_language(&self) -> &str {
        &self.default_language
    }

    /// Whether server feeds hide administrator actions.
    #[must_use]
    pub fn activity_hide_admin(&self) -> bool {
        self.activity_hide_admin
    }

    /// How many days webhook deliveries are kept.
    #[must_use]
    pub fn webhook_retention_days(&self) -> u32 {
        self.webhook_retention_days
    }

    /// How long a webhook delivery may take, in seconds.
    #[must_use]
    pub fn webhook_timeout_seconds(&self) -> u32 {
        self.webhook_timeout_seconds
    }

    /// The per-action rate limits.
    #[must_use]
    pub fn rate_limits(&self) -> &BTreeMap<RateLimitActionSetting, RateLimitSetting> {
        &self.rate_limits
    }

    /// The policy for one action.
    #[must_use]
    pub fn rate_limit(&self, action: RateLimitActionSetting) -> RateLimitSetting {
        self.rate_limits
            .get(&action)
            .copied()
            .unwrap_or_else(|| action.default_limit())
    }

    /// Whether the dashboard shows update controls.
    #[must_use]
    pub fn dashboard_update_entry(&self) -> bool {
        self.dashboard_update_entry
    }

    /// Whether extensions load in safe mode.
    #[must_use]
    pub fn extension_safe_mode(&self) -> bool {
        self.extension_safe_mode
    }

    /// Whether extension errors are surfaced in development mode.
    #[must_use]
    pub fn extension_development_mode(&self) -> bool {
        self.extension_development_mode
    }

    /// The largest extension package that may be imported, in bytes.
    #[must_use]
    pub fn extension_import_size_limit_bytes(&self) -> u64 {
        self.extension_import_size_limit_bytes
    }

    /// The extension hub endpoint.
    #[must_use]
    pub fn extension_hub_url(&self) -> &str {
        &self.extension_hub_url
    }

    /// The extension hub username.
    #[must_use]
    pub fn extension_hub_username(&self) -> &str {
        &self.extension_hub_username
    }

    /// The stored extension hub token ciphertext, when set.
    #[must_use]
    pub fn extension_hub_token(&self) -> Option<&str> {
        self.extension_hub_token.as_deref()
    }

    /// Whether an extension hub token is stored.
    #[must_use]
    pub fn has_extension_hub_token(&self) -> bool {
        self.extension_hub_token.is_some()
    }

    /// Validate the invariants a runtime setting must satisfy.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] naming the offending field.
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.file_edit_limit_bytes == 0 {
            return Err(DomainError::validation(
                "file_edit_limit_bytes",
                "must be positive",
            ));
        }
        if self.transfer_batch_timeout_minutes == 0 {
            return Err(DomainError::validation(
                "transfer_batch_timeout_minutes",
                "must be positive",
            ));
        }
        if self.backup_throttle_limit > 0 && self.backup_throttle_period_minutes == 0 {
            return Err(DomainError::validation(
                "backup_throttle_period_minutes",
                "must be positive when a throttle limit is set",
            ));
        }
        PortRange::new(
            self.allocation_port_range.start,
            self.allocation_port_range.end,
        )?;
        if self.activity_retention_days == 0 {
            return Err(DomainError::validation(
                "activity_retention_days",
                "must be positive",
            ));
        }
        if self.webhook_retention_days == 0 {
            return Err(DomainError::validation(
                "webhook_retention_days",
                "must be positive",
            ));
        }
        if self.webhook_timeout_seconds == 0 {
            return Err(DomainError::validation(
                "webhook_timeout_seconds",
                "must be positive",
            ));
        }
        if !leaf_kernel::language::is_valid_language_tag(&self.default_language) {
            return Err(DomainError::validation(
                "default_language",
                "unknown locale",
            ));
        }
        if self.extension_import_size_limit_bytes == 0 {
            return Err(DomainError::validation(
                "extension_import_size_limit_bytes",
                "must be positive",
            ));
        }
        if !self.extension_hub_url.is_empty()
            && !self.extension_hub_url.starts_with("http://")
            && !self.extension_hub_url.starts_with("https://")
        {
            return Err(DomainError::validation(
                "extension_hub_url",
                "must start with http:// or https://",
            ));
        }
        for (action, policy) in &self.rate_limits {
            RateLimitSetting::new(policy.limit, policy.period_seconds).map_err(|error| {
                DomainError::validation("rate_limits", format!("{}: {error}", action.as_str()))
            })?;
        }
        Ok(())
    }

    /// Apply a partial update, validating the result before returning it.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a field is invalid.
    #[expect(
        clippy::too_many_lines,
        reason = "every optional setting is merged and validated in one place"
    )]
    pub fn apply(&self, update: &PanelSettingsUpdate) -> Result<Self, DomainError> {
        let mut next = self.clone();
        if let Some(value) = update.display_units {
            next.display_units = value;
        }
        if let Some(value) = update.display_width {
            next.display_width = value;
        }
        if let Some(value) = update.navigation_layout {
            next.navigation_layout = value;
        }
        if let Some(value) = &update.default_language {
            next.default_language.clone_from(value);
        }
        if let Some(value) = update.client_allocations_enabled {
            next.client_allocations_enabled = value;
        }
        if let Some(value) = update.client_databases_enabled {
            next.client_databases_enabled = value;
        }
        if let Some(value) = update.client_databases_allow_random {
            next.client_databases_allow_random = value;
        }
        if let Some(value) = update.allocation_creation_enabled {
            next.allocation_creation_enabled = value;
        }
        if let Some(value) = update.allocation_port_range {
            next.allocation_port_range = value;
        }
        if let Some(value) = update.editable_server_descriptions {
            next.editable_server_descriptions = value;
        }
        if let Some(value) = update.file_edit_limit_bytes {
            next.file_edit_limit_bytes = value;
        }
        if let Some(value) = update.transfer_batch_timeout_minutes {
            next.transfer_batch_timeout_minutes = value;
        }
        if let Some(value) = update.backup_throttle_limit {
            next.backup_throttle_limit = value;
        }
        if let Some(value) = update.backup_throttle_period_minutes {
            next.backup_throttle_period_minutes = value;
        }
        if let Some(value) = update.captcha_enabled {
            next.captcha_enabled = value;
        }
        if let Some(value) = &update.captcha_provider {
            next.captcha_provider.clone_from(value);
        }
        if let Some(mail) = &update.mail_notifications {
            if let Some(value) = mail.enabled {
                next.mail_notifications.enabled = value;
            }
            if let Some(value) = mail.account_created {
                next.mail_notifications.account_created = value;
            }
            if let Some(value) = mail.subuser_added {
                next.mail_notifications.subuser_added = value;
            }
            if let Some(value) = mail.subuser_removed {
                next.mail_notifications.subuser_removed = value;
            }
            if let Some(value) = mail.install_completed {
                next.mail_notifications.install_completed = value;
            }
            if let Some(value) = mail.reinstall_completed {
                next.mail_notifications.reinstall_completed = value;
            }
            if let Some(value) = mail.backup_completed {
                next.mail_notifications.backup_completed = value;
            }
            if let Some(value) = mail.restore_completed {
                next.mail_notifications.restore_completed = value;
            }
            if let Some(value) = mail.restore_failed {
                next.mail_notifications.restore_failed = value;
            }
        }
        if let Some(value) = update.activity_retention_days {
            next.activity_retention_days = value;
        }
        if let Some(value) = update.activity_hide_admin {
            next.activity_hide_admin = value;
        }
        if let Some(value) = update.webhook_retention_days {
            next.webhook_retention_days = value;
        }
        if let Some(value) = update.webhook_timeout_seconds {
            next.webhook_timeout_seconds = value;
        }
        if let Some(limits) = &update.rate_limits {
            for (action, policy) in limits {
                next.rate_limits.insert(*action, *policy);
            }
        }
        if let Some(value) = update.dashboard_update_entry {
            next.dashboard_update_entry = value;
        }
        if let Some(value) = update.extension_safe_mode {
            next.extension_safe_mode = value;
        }
        if let Some(value) = update.extension_development_mode {
            next.extension_development_mode = value;
        }
        if let Some(value) = update.extension_import_size_limit_bytes {
            next.extension_import_size_limit_bytes = value;
        }
        if let Some(value) = &update.extension_hub_url {
            next.extension_hub_url.clone_from(value);
        }
        if let Some(value) = &update.extension_hub_username {
            next.extension_hub_username.clone_from(value);
        }
        if let Some(value) = &update.extension_hub_token {
            next.extension_hub_token.clone_from(value);
        }
        next.validate()?;
        Ok(next)
    }

    /// Set one leaf key from its text form, used by environment overrides.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unknown key or a malformed
    /// value.
    #[expect(
        clippy::too_many_lines,
        reason = "the environment parser maps every leaf key in one table"
    )]
    pub fn set_from_key(&mut self, key: &str, value: &str) -> Result<(), DomainError> {
        let trimmed = value.trim();
        match key {
            "display_units" => self.display_units = trimmed.parse()?,
            "display_width" => self.display_width = trimmed.parse()?,
            "navigation_layout" => self.navigation_layout = trimmed.parse()?,
            "default_language" => trimmed.clone_into(&mut self.default_language),
            "client_allocations_enabled" => {
                self.client_allocations_enabled =
                    parse_bool("client_allocations_enabled", trimmed)?;
            }
            "client_databases_enabled" => {
                self.client_databases_enabled = parse_bool("client_databases_enabled", trimmed)?;
            }
            "client_databases_allow_random" => {
                self.client_databases_allow_random =
                    parse_bool("client_databases_allow_random", trimmed)?;
            }
            "allocation_creation_enabled" => {
                self.allocation_creation_enabled =
                    parse_bool("allocation_creation_enabled", trimmed)?;
            }
            "allocation_port_range" => {
                self.allocation_port_range = PortRange::parse(trimmed)?;
            }
            "editable_server_descriptions" => {
                self.editable_server_descriptions =
                    parse_bool("editable_server_descriptions", trimmed)?;
            }
            "file_edit_limit_bytes" => {
                self.file_edit_limit_bytes = parse_u64("file_edit_limit_bytes", trimmed)?;
            }
            "transfer_batch_timeout_minutes" => {
                self.transfer_batch_timeout_minutes =
                    parse_u32("transfer_batch_timeout_minutes", trimmed)?;
            }
            "backup_throttle_limit" => {
                self.backup_throttle_limit = parse_u32("backup_throttle_limit", trimmed)?;
            }
            "backup_throttle_period_minutes" => {
                self.backup_throttle_period_minutes =
                    parse_u32("backup_throttle_period_minutes", trimmed)?;
            }
            "captcha_enabled" => self.captcha_enabled = parse_bool("captcha_enabled", trimmed)?,
            "captcha_provider" => trimmed.clone_into(&mut self.captcha_provider),
            "mail_notifications.enabled" => {
                self.mail_notifications.enabled =
                    parse_bool("mail_notifications.enabled", trimmed)?;
            }
            "mail_notifications.account_created" => {
                self.mail_notifications.account_created =
                    parse_bool("mail_notifications.account_created", trimmed)?;
            }
            "mail_notifications.subuser_added" => {
                self.mail_notifications.subuser_added =
                    parse_bool("mail_notifications.subuser_added", trimmed)?;
            }
            "mail_notifications.subuser_removed" => {
                self.mail_notifications.subuser_removed =
                    parse_bool("mail_notifications.subuser_removed", trimmed)?;
            }
            "mail_notifications.install_completed" => {
                self.mail_notifications.install_completed =
                    parse_bool("mail_notifications.install_completed", trimmed)?;
            }
            "mail_notifications.reinstall_completed" => {
                self.mail_notifications.reinstall_completed =
                    parse_bool("mail_notifications.reinstall_completed", trimmed)?;
            }
            "mail_notifications.backup_completed" => {
                self.mail_notifications.backup_completed =
                    parse_bool("mail_notifications.backup_completed", trimmed)?;
            }
            "mail_notifications.restore_completed" => {
                self.mail_notifications.restore_completed =
                    parse_bool("mail_notifications.restore_completed", trimmed)?;
            }
            "mail_notifications.restore_failed" => {
                self.mail_notifications.restore_failed =
                    parse_bool("mail_notifications.restore_failed", trimmed)?;
            }
            "activity_retention_days" => {
                self.activity_retention_days = parse_u32("activity_retention_days", trimmed)?;
            }
            "activity_hide_admin" => {
                self.activity_hide_admin = parse_bool("activity_hide_admin", trimmed)?;
            }
            "webhook_retention_days" => {
                self.webhook_retention_days = parse_u32("webhook_retention_days", trimmed)?;
            }
            "webhook_timeout_seconds" => {
                self.webhook_timeout_seconds = parse_u32("webhook_timeout_seconds", trimmed)?;
            }
            "dashboard_update_entry" => {
                self.dashboard_update_entry = parse_bool("dashboard_update_entry", trimmed)?;
            }
            "extension_safe_mode" => {
                self.extension_safe_mode = parse_bool("extension_safe_mode", trimmed)?;
            }
            "extension_development_mode" => {
                self.extension_development_mode =
                    parse_bool("extension_development_mode", trimmed)?;
            }
            "extension_import_size_limit_bytes" => {
                self.extension_import_size_limit_bytes =
                    parse_u64("extension_import_size_limit_bytes", trimmed)?;
            }
            "extension_hub_url" => trimmed.clone_into(&mut self.extension_hub_url),
            "extension_hub_username" => trimmed.clone_into(&mut self.extension_hub_username),
            "extension_hub_token" => {
                self.extension_hub_token = if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_owned())
                };
            }
            other => {
                if let Some((action, field)) = parse_rate_limit_key(other) {
                    let current = self
                        .rate_limits
                        .get(&action)
                        .copied()
                        .unwrap_or_else(|| action.default_limit());
                    let updated = match field {
                        "limit" => RateLimitSetting::new(
                            parse_u32("rate_limits", trimmed)?,
                            current.period_seconds,
                        )?,
                        "period_seconds" => RateLimitSetting::new(
                            current.limit,
                            parse_u64("rate_limits", trimmed)?,
                        )?,
                        _ => {
                            return Err(DomainError::validation(
                                "rate_limits",
                                format!("unknown key `{other}`"),
                            ));
                        }
                    };
                    self.rate_limits.insert(action, updated);
                } else {
                    return Err(DomainError::validation(
                        "setting",
                        format!("unknown setting key `{other}`"),
                    ));
                }
            }
        }
        Ok(())
    }
}

/// A partial runtime settings update; absent fields stay unchanged.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PanelSettingsUpdate {
    /// Display units.
    pub display_units: Option<DisplayUnits>,
    /// Display width.
    pub display_width: Option<DisplayWidth>,
    /// Navigation layout.
    pub navigation_layout: Option<NavigationLayout>,
    /// The installation default language.
    pub default_language: Option<String>,
    /// Whether clients may add allocations.
    pub client_allocations_enabled: Option<bool>,
    /// Whether clients may manage databases.
    pub client_databases_enabled: Option<bool>,
    /// Whether clients may pick a random database host and generate a missing
    /// name.
    pub client_databases_allow_random: Option<bool>,
    /// Whether clients may create allocations.
    pub allocation_creation_enabled: Option<bool>,
    /// The client allocation port range.
    pub allocation_port_range: Option<PortRange>,
    /// Whether owners may edit server descriptions.
    pub editable_server_descriptions: Option<bool>,
    /// The file edit limit, in bytes.
    pub file_edit_limit_bytes: Option<u64>,
    /// The transfer batch timeout, in minutes.
    pub transfer_batch_timeout_minutes: Option<u32>,
    /// The backup throttle limit.
    pub backup_throttle_limit: Option<u32>,
    /// The backup throttle period, in minutes.
    pub backup_throttle_period_minutes: Option<u32>,
    /// Whether captcha is enabled.
    pub captcha_enabled: Option<bool>,
    /// The captcha provider.
    pub captcha_provider: Option<String>,
    /// Mail notification toggles.
    pub mail_notifications: Option<MailNotificationsUpdate>,
    /// Activity retention, in days.
    pub activity_retention_days: Option<u32>,
    /// Whether server feeds hide administrator actions.
    pub activity_hide_admin: Option<bool>,
    /// Webhook retention, in days.
    pub webhook_retention_days: Option<u32>,
    /// Webhook timeout, in seconds.
    pub webhook_timeout_seconds: Option<u32>,
    /// Per-action rate limits.
    pub rate_limits: Option<BTreeMap<RateLimitActionSetting, RateLimitSetting>>,
    /// Whether the dashboard shows update controls.
    pub dashboard_update_entry: Option<bool>,
    /// Extension safe mode.
    pub extension_safe_mode: Option<bool>,
    /// Extension development mode.
    pub extension_development_mode: Option<bool>,
    /// Extension import size limit, in bytes.
    pub extension_import_size_limit_bytes: Option<u64>,
    /// Extension hub URL.
    pub extension_hub_url: Option<String>,
    /// Extension hub username.
    pub extension_hub_username: Option<String>,
    /// Extension hub token ciphertext.
    pub extension_hub_token: Option<Option<String>>,
}

/// A partial mail notification toggle update.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MailNotificationsUpdate {
    /// Master toggle.
    pub enabled: Option<bool>,
    /// Account-created toggle.
    pub account_created: Option<bool>,
    /// Subuser-added toggle.
    pub subuser_added: Option<bool>,
    /// Subuser-removed toggle.
    pub subuser_removed: Option<bool>,
    /// Install-completed toggle.
    pub install_completed: Option<bool>,
    /// Reinstall-completed toggle.
    pub reinstall_completed: Option<bool>,
    /// Backup-completed toggle.
    pub backup_completed: Option<bool>,
    /// Restore-completed toggle.
    pub restore_completed: Option<bool>,
    /// Restore-failed toggle.
    pub restore_failed: Option<bool>,
}

impl PanelSettingsUpdate {
    /// Every leaf key this update touches, for environment-lock checks.
    #[must_use]
    #[expect(
        clippy::too_many_lines,
        reason = "the touched-key list enumerates every leaf setting"
    )]
    pub fn touched_keys(&self) -> Vec<&'static str> {
        let mut keys = Vec::new();
        if self.display_units.is_some() {
            keys.push("display_units");
        }
        if self.display_width.is_some() {
            keys.push("display_width");
        }
        if self.navigation_layout.is_some() {
            keys.push("navigation_layout");
        }
        if self.default_language.is_some() {
            keys.push("default_language");
        }
        if self.client_allocations_enabled.is_some() {
            keys.push("client_allocations_enabled");
        }
        if self.client_databases_enabled.is_some() {
            keys.push("client_databases_enabled");
        }
        if self.client_databases_allow_random.is_some() {
            keys.push("client_databases_allow_random");
        }
        if self.allocation_creation_enabled.is_some() {
            keys.push("allocation_creation_enabled");
        }
        if self.allocation_port_range.is_some() {
            keys.push("allocation_port_range");
        }
        if self.editable_server_descriptions.is_some() {
            keys.push("editable_server_descriptions");
        }
        if self.file_edit_limit_bytes.is_some() {
            keys.push("file_edit_limit_bytes");
        }
        if self.transfer_batch_timeout_minutes.is_some() {
            keys.push("transfer_batch_timeout_minutes");
        }
        if self.backup_throttle_limit.is_some() {
            keys.push("backup_throttle_limit");
        }
        if self.backup_throttle_period_minutes.is_some() {
            keys.push("backup_throttle_period_minutes");
        }
        if self.captcha_enabled.is_some() {
            keys.push("captcha_enabled");
        }
        if self.captcha_provider.is_some() {
            keys.push("captcha_provider");
        }
        if let Some(mail) = &self.mail_notifications {
            if mail.enabled.is_some() {
                keys.push("mail_notifications.enabled");
            }
            if mail.account_created.is_some() {
                keys.push("mail_notifications.account_created");
            }
            if mail.subuser_added.is_some() {
                keys.push("mail_notifications.subuser_added");
            }
            if mail.subuser_removed.is_some() {
                keys.push("mail_notifications.subuser_removed");
            }
            if mail.install_completed.is_some() {
                keys.push("mail_notifications.install_completed");
            }
            if mail.reinstall_completed.is_some() {
                keys.push("mail_notifications.reinstall_completed");
            }
            if mail.backup_completed.is_some() {
                keys.push("mail_notifications.backup_completed");
            }
            if mail.restore_completed.is_some() {
                keys.push("mail_notifications.restore_completed");
            }
            if mail.restore_failed.is_some() {
                keys.push("mail_notifications.restore_failed");
            }
        }
        if self.activity_retention_days.is_some() {
            keys.push("activity_retention_days");
        }
        if self.activity_hide_admin.is_some() {
            keys.push("activity_hide_admin");
        }
        if self.webhook_retention_days.is_some() {
            keys.push("webhook_retention_days");
        }
        if self.webhook_timeout_seconds.is_some() {
            keys.push("webhook_timeout_seconds");
        }
        if let Some(limits) = &self.rate_limits {
            for action in limits.keys() {
                let prefix = format!("rate_limits.{}.", action.as_str());
                for suffix in ["limit", "period_seconds"] {
                    let full = format!("{prefix}{suffix}");
                    if let Some(known) = PANEL_SETTING_KEYS.iter().find(|key| **key == full) {
                        keys.push(known);
                    }
                }
            }
        }
        if self.dashboard_update_entry.is_some() {
            keys.push("dashboard_update_entry");
        }
        if self.extension_safe_mode.is_some() {
            keys.push("extension_safe_mode");
        }
        if self.extension_development_mode.is_some() {
            keys.push("extension_development_mode");
        }
        if self.extension_import_size_limit_bytes.is_some() {
            keys.push("extension_import_size_limit_bytes");
        }
        if self.extension_hub_url.is_some() {
            keys.push("extension_hub_url");
        }
        if self.extension_hub_username.is_some() {
            keys.push("extension_hub_username");
        }
        if self.extension_hub_token.is_some() {
            keys.push("extension_hub_token");
        }
        keys
    }
}

fn default_language() -> String {
    leaf_kernel::language::DEFAULT_LANGUAGE.to_owned()
}
fn default_mail_toggle() -> bool {
    true
}
fn default_true() -> bool {
    true
}
fn parse_bool(key: &'static str, text: &str) -> Result<bool, DomainError> {
    match text.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Ok(true),
        "false" | "0" | "no" | "off" => Ok(false),
        _ => Err(DomainError::validation(
            key,
            format!("malformed boolean `{text}`"),
        )),
    }
}

fn parse_u32(key: &'static str, text: &str) -> Result<u32, DomainError> {
    text.parse::<u32>()
        .map_err(|_| DomainError::validation(key, format!("malformed number `{text}`")))
}

fn parse_u64(key: &'static str, text: &str) -> Result<u64, DomainError> {
    text.parse::<u64>()
        .map_err(|_| DomainError::validation(key, format!("malformed number `{text}`")))
}

fn parse_rate_limit_key(key: &str) -> Option<(RateLimitActionSetting, &'static str)> {
    let rest = key.strip_prefix("rate_limits.")?;
    for action in RateLimitActionSetting::ALL {
        let prefix = format!("{}.", action.as_str());
        if let Some(field) = rest.strip_prefix(&prefix) {
            let field = match field {
                "limit" => "limit",
                "period_seconds" => "period_seconds",
                _ => continue,
            };
            return Some((*action, field));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_units_report_2048_mb_as_2_gib() {
        assert_eq!(DisplayUnits::Binary.format_memory_mb(2048), "2 GiB");
        assert_eq!(DisplayUnits::Binary.format_memory_mb(512), "512 MiB");
        assert_eq!(DisplayUnits::Decimal.format_memory_mb(2000), "2 GB");
    }

    #[test]
    fn defaults_are_valid_and_match_the_panel() {
        let settings = PanelSettings::default();
        settings.validate().expect("defaults validate");
        assert_eq!(settings.display_units(), DisplayUnits::Binary);
        assert!(!settings.client_allocations_enabled());
        assert!(settings.client_databases_enabled());
        assert!(settings.client_databases_allow_random());
        assert!(
            settings
                .mail_notifications()
                .allows(MailNotification::AccountCreated)
        );
        assert_eq!(
            settings
                .rate_limit(RateLimitActionSetting::FilePull)
                .limit(),
            10
        );
    }

    #[test]
    fn update_applies_and_validates() {
        let settings = PanelSettings::default();
        let next = settings
            .apply(&PanelSettingsUpdate {
                display_units: Some(DisplayUnits::Decimal),
                file_edit_limit_bytes: Some(1024),
                ..PanelSettingsUpdate::default()
            })
            .expect("valid update");
        assert_eq!(next.display_units(), DisplayUnits::Decimal);
        assert_eq!(next.file_edit_limit_bytes(), 1024);

        let invalid = settings.apply(&PanelSettingsUpdate {
            activity_retention_days: Some(0),
            ..PanelSettingsUpdate::default()
        });
        assert!(
            matches!(invalid, Err(DomainError::Validation { field, .. }) if field == "activity_retention_days")
        );
    }

    #[test]
    fn environment_keys_parse_every_supported_value() {
        let mut settings = PanelSettings::default();
        settings
            .set_from_key("display_units", "decimal")
            .expect("units");
        settings
            .set_from_key("allocation_port_range", "25565-25575")
            .expect("range");
        settings
            .set_from_key("mail_notifications.account_created", "false")
            .expect("mail toggle");
        settings
            .set_from_key("rate_limits.file-pull.limit", "3")
            .expect("rate limit");
        settings
            .set_from_key("rate_limits.file-pull.period_seconds", "30")
            .expect("rate period");
        settings
            .set_from_key("client_databases_allow_random", "false")
            .expect("random database host toggle");
        assert!(!settings.client_databases_allow_random());
        assert_eq!(settings.display_units(), DisplayUnits::Decimal);
        assert!(settings.allocation_port_range().contains(25565));
        assert!(!settings.mail_notifications().account_created());
        assert_eq!(
            settings
                .rate_limit(RateLimitActionSetting::FilePull)
                .limit(),
            3
        );
        assert_eq!(
            settings
                .rate_limit(RateLimitActionSetting::FilePull)
                .period_seconds(),
            30
        );
    }

    #[test]
    fn mail_notifications_respect_the_master_and_per_event_toggles() {
        let notifications = MailNotifications {
            enabled: true,
            account_created: false,
            subuser_added: true,
            subuser_removed: false,
            install_completed: true,
            reinstall_completed: false,
            backup_completed: false,
            restore_completed: true,
            restore_failed: false,
        };
        assert!(!notifications.allows(MailNotification::AccountCreated));
        assert!(notifications.allows(MailNotification::SubuserAdded));
        assert!(!notifications.allows(MailNotification::SubuserRemoved));
        assert!(!notifications.allows(MailNotification::BackupCompleted));
        assert!(notifications.allows(MailNotification::RestoreCompleted));
        assert!(!notifications.allows(MailNotification::RestoreFailed));
        let disabled = MailNotifications {
            enabled: false,
            ..notifications
        };
        assert!(!disabled.allows(MailNotification::SubuserAdded));
    }

    #[test]
    fn backup_and_restore_toggles_parse_and_round_trip() {
        let mut settings = PanelSettings::default();
        settings
            .set_from_key("mail_notifications.backup_completed", "false")
            .expect("backup toggle");
        settings
            .set_from_key("mail_notifications.restore_completed", "false")
            .expect("restore toggle");
        settings
            .set_from_key("mail_notifications.restore_failed", "false")
            .expect("restore failed toggle");
        assert!(!settings.mail_notifications().backup_completed());
        assert!(!settings.mail_notifications().restore_completed());
        assert!(!settings.mail_notifications().restore_failed());

        let updated = PanelSettings::default()
            .apply(&PanelSettingsUpdate {
                mail_notifications: Some(MailNotificationsUpdate {
                    backup_completed: Some(false),
                    restore_failed: Some(false),
                    ..MailNotificationsUpdate::default()
                }),
                ..PanelSettingsUpdate::default()
            })
            .expect("valid update");
        assert!(!updated.mail_notifications().backup_completed());
        assert!(updated.mail_notifications().restore_completed());
        assert!(!updated.mail_notifications().restore_failed());
    }

    #[test]
    fn port_range_rejects_zero_and_inverted_bounds() {
        assert!(PortRange::new(0, 10).is_err());
        assert!(PortRange::new(20, 10).is_err());
        assert!(PortRange::parse("10-20").is_ok());
    }
}
