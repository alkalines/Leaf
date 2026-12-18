//! Extension point declarations, resolved contributions, and validation.

use std::collections::{BTreeMap, BTreeSet};

use domain_access::{Permission, ServerPermission};
use leaf_kernel::error::DomainError;
use serde::{Deserialize, Serialize};

/// The kind of extension a manifest describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExtensionCategory {
    /// An extension adding screens, hooks, or runtime behavior.
    Extension,
    /// A language pack adding translations.
    Language,
}

impl ExtensionCategory {
    /// The wire and manifest form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Extension => "extension",
            Self::Language => "language",
        }
    }
}

/// One kind of contribution an extension can declare in its manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExtensionPointKind {
    /// Administrative screens.
    AdminScreens,
    /// Role and subuser permissions.
    Permissions,
    /// Webhook types.
    WebhookTypes,
    /// Schedule task types.
    TaskTypes,
    /// Language packs.
    LanguagePacks,
    /// Render-hook content.
    RenderHooks,
    /// Background tasks.
    BackgroundTasks,
}

impl ExtensionPointKind {
    /// The manifest capability flag name that authorizes the point.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AdminScreens => "admin_screens",
            Self::Permissions => "permissions",
            Self::WebhookTypes => "webhook_types",
            Self::TaskTypes => "task_types",
            Self::LanguagePacks => "language_packs",
            Self::RenderHooks => "render_hooks",
            Self::BackgroundTasks => "background_tasks",
        }
    }
}

/// Whether a permission is granted to administrative roles or server subusers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionScope {
    /// An administrative role permission named `<action> <resource>`.
    Role,
    /// A server subuser permission named `<area>.<action>`.
    Subuser,
}

/// A permission an extension contributes to role or subuser catalogs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtensionPermission {
    /// The permission string.
    pub name: String,
    /// A short human description.
    pub description: String,
    /// Whether roles or subusers may hold it.
    pub scope: PermissionScope,
}

impl ExtensionPermission {
    /// Check the permission format and reject collisions with core names.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is malformed, collides
    /// with a core permission, or the description is blank.
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.description.trim().is_empty() {
            return Err(DomainError::validation(
                "description",
                "permission description must not be empty",
            ));
        }
        match self.scope {
            PermissionScope::Role => {
                validate_pair(&self.name, ' ', "permission")?;
                if Permission::ALL
                    .iter()
                    .any(|permission| permission.as_str() == self.name)
                {
                    return Err(DomainError::validation(
                        "permission",
                        format!("`{}` collides with a core role permission", self.name),
                    ));
                }
            }
            PermissionScope::Subuser => {
                validate_pair(&self.name, '.', "permission")?;
                if self.name.parse::<ServerPermission>().is_ok() {
                    return Err(DomainError::validation(
                        "permission",
                        format!("`{}` collides with a core server permission", self.name),
                    ));
                }
            }
        }
        Ok(())
    }
}

/// An administrative screen contributed by an extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdminScreen {
    /// Stable identifier within the extension.
    pub id: String,
    /// Display title.
    pub title: String,
    /// Route under the panel, starting with `/`.
    pub route: String,
    /// Optional static asset bundle relative to the extension directory.
    #[serde(default)]
    pub asset_bundle: Option<String>,
    /// Optional permission required to view the screen.
    #[serde(default)]
    pub required_permission: Option<String>,
}

impl AdminScreen {
    /// Check the screen identifier, route, and asset path.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a malformed field.
    pub fn validate(&self) -> Result<(), DomainError> {
        validate_slug("screen", &self.id)?;
        if self.title.trim().is_empty() {
            return Err(DomainError::validation(
                "title",
                "screen title must not be empty",
            ));
        }
        validate_route(&self.route)?;
        if let Some(bundle) = &self.asset_bundle {
            validate_relative_path(bundle)?;
        }
        if let Some(permission) = &self.required_permission
            && (permission.trim().is_empty() || permission.len() > 128)
        {
            return Err(DomainError::validation(
                "required_permission",
                "must be a non-empty permission name",
            ));
        }
        Ok(())
    }
}

/// A webhook type an extension contributes to the webhook catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WebhookTypeDefinition {
    /// The type name.
    pub name: String,
    /// The optional payload template.
    #[serde(default)]
    pub payload_template: Option<String>,
    /// How many delivery attempts the type allows.
    #[serde(default = "default_max_retries")]
    pub max_retries: u32,
}

fn default_max_retries() -> u32 {
    3
}

impl WebhookTypeDefinition {
    /// Check the type name and template size.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a malformed name, a reserved
    /// built-in name, an oversized template, or too many retries.
    pub fn validate(&self) -> Result<(), DomainError> {
        validate_slug("webhook_type", &self.name)?;
        if matches!(self.name.as_str(), "generic" | "discord") {
            return Err(DomainError::validation(
                "webhook_type",
                format!("`{}` collides with a built-in webhook type", self.name),
            ));
        }
        if self.max_retries > 10 {
            return Err(DomainError::validation("max_retries", "must be at most 10"));
        }
        if let Some(template) = &self.payload_template
            && template.len() > 64 * 1024
        {
            return Err(DomainError::validation(
                "payload_template",
                "must be at most 64 KiB",
            ));
        }
        Ok(())
    }
}

/// A schedule task type an extension contributes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskTypeDefinition {
    /// The task action name.
    pub action: String,
    /// The server permission required to create the task.
    pub permission: ServerPermission,
}

impl TaskTypeDefinition {
    /// Check the action name and reject built-in collisions.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a malformed or reserved action.
    pub fn validate(&self) -> Result<(), DomainError> {
        validate_slug("action", &self.action)?;
        if matches!(
            self.action.as_str(),
            "power" | "command" | "delete_files" | "backup"
        ) {
            return Err(DomainError::validation(
                "action",
                format!("`{}` collides with a built-in task action", self.action),
            ));
        }
        Ok(())
    }
}

/// A language pack declaration in a manifest, pointing at a catalog file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LanguagePackDecl {
    /// BCP 47 locale code.
    pub locale: String,
    /// JSON catalog file relative to the extension directory.
    pub path: String,
}

impl LanguagePackDecl {
    /// Check the locale and relative catalog path.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a malformed locale or path.
    pub fn validate(&self) -> Result<(), DomainError> {
        validate_locale(&self.locale)?;
        validate_relative_path(&self.path)
    }
}

/// A resolved language pack with its translation keys.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanguagePack {
    /// BCP 47 locale code.
    pub locale: String,
    /// Translation keys mapped to their text.
    pub keys: BTreeMap<String, String>,
}

impl LanguagePack {
    /// Check the locale and catalog entries.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a malformed locale, an empty
    /// catalog, or a blank key.
    pub fn validate(&self) -> Result<(), DomainError> {
        validate_locale(&self.locale)?;
        if self.keys.is_empty() {
            return Err(DomainError::validation(
                "language_pack",
                format!("language pack `{}` has no keys", self.locale),
            ));
        }
        for (key, value) in &self.keys {
            if key.trim().is_empty() {
                return Err(DomainError::validation(
                    "language_pack",
                    format!("language pack `{}` has a blank key", self.locale),
                ));
            }
            if key.len() > 256 || value.len() > 16 * 1024 {
                return Err(DomainError::validation(
                    "language_pack",
                    format!("language pack `{}` entry `{key}` is too large", self.locale),
                ));
            }
        }
        Ok(())
    }
}

/// Named positions where extensions can contribute rendered content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenderHookPosition {
    /// Start of the layout footer.
    FooterStart,
    /// End of the layout footer.
    FooterEnd,
    /// Server detail tabs.
    ServerTabs,
    /// Header action buttons.
    HeaderActions,
    /// Header widgets.
    HeaderWidgets,
    /// Page component slots.
    PageComponents,
    /// Server console widgets.
    ConsoleWidgets,
    /// Multi-step form steps.
    FormSteps,
}

impl RenderHookPosition {
    /// Every render hook position, in declaration order.
    pub const ALL: &'static [Self] = &[
        Self::FooterStart,
        Self::FooterEnd,
        Self::ServerTabs,
        Self::HeaderActions,
        Self::HeaderWidgets,
        Self::PageComponents,
        Self::ConsoleWidgets,
        Self::FormSteps,
    ];

    /// The wire and manifest name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FooterStart => "footer_start",
            Self::FooterEnd => "footer_end",
            Self::ServerTabs => "server_tabs",
            Self::HeaderActions => "header_actions",
            Self::HeaderWidgets => "header_widgets",
            Self::PageComponents => "page_components",
            Self::ConsoleWidgets => "console_widgets",
            Self::FormSteps => "form_steps",
        }
    }
}

/// Content an extension contributes to one render hook position.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenderHookContribution {
    /// The target position.
    pub position: RenderHookPosition,
    /// The content rendered at that position.
    pub content: String,
}

impl RenderHookContribution {
    /// Check the content size.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the content is blank or larger
    /// than 64 KiB.
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.content.trim().is_empty() {
            return Err(DomainError::validation(
                "render_hook",
                "render hook content must not be empty",
            ));
        }
        if self.content.len() > 64 * 1024 {
            return Err(DomainError::validation(
                "render_hook",
                "render hook content must be at most 64 KiB",
            ));
        }
        Ok(())
    }
}

/// A background task an extension contributes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackgroundTaskDefinition {
    /// Stable task name.
    pub name: String,
    /// Seconds between runs.
    pub interval_seconds: u64,
}

impl BackgroundTaskDefinition {
    /// Check the task name and interval.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a malformed name or zero
    /// interval.
    pub fn validate(&self) -> Result<(), DomainError> {
        validate_slug("background_task", &self.name)?;
        if self.interval_seconds == 0 {
            return Err(DomainError::validation(
                "interval_seconds",
                "must be at least 1",
            ));
        }
        Ok(())
    }
}

/// Extension points declared in a manifest.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub struct ExtensionPoints {
    /// Administrative screens.
    #[serde(default)]
    pub admin_screens: Vec<AdminScreen>,
    /// Role and subuser permissions.
    #[serde(default)]
    pub permissions: Vec<ExtensionPermission>,
    /// Webhook types.
    #[serde(default)]
    pub webhook_types: Vec<WebhookTypeDefinition>,
    /// Schedule task types.
    #[serde(default)]
    pub task_types: Vec<TaskTypeDefinition>,
    /// Language pack catalog files.
    #[serde(default)]
    pub language_packs: Vec<LanguagePackDecl>,
    /// Render-hook content.
    #[serde(default)]
    pub render_hooks: Vec<RenderHookContribution>,
    /// Background tasks.
    #[serde(default)]
    pub background_tasks: Vec<BackgroundTaskDefinition>,
}

impl ExtensionPoints {
    /// The point kinds that have at least one declaration.
    #[must_use]
    pub fn declared_kinds(&self) -> Vec<ExtensionPointKind> {
        let mut kinds = Vec::new();
        if !self.admin_screens.is_empty() {
            kinds.push(ExtensionPointKind::AdminScreens);
        }
        if !self.permissions.is_empty() {
            kinds.push(ExtensionPointKind::Permissions);
        }
        if !self.webhook_types.is_empty() {
            kinds.push(ExtensionPointKind::WebhookTypes);
        }
        if !self.task_types.is_empty() {
            kinds.push(ExtensionPointKind::TaskTypes);
        }
        if !self.language_packs.is_empty() {
            kinds.push(ExtensionPointKind::LanguagePacks);
        }
        if !self.render_hooks.is_empty() {
            kinds.push(ExtensionPointKind::RenderHooks);
        }
        if !self.background_tasks.is_empty() {
            kinds.push(ExtensionPointKind::BackgroundTasks);
        }
        kinds
    }

    /// Validate every declaration and reject duplicates within each point.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for the first invalid declaration.
    pub fn validate(&self) -> Result<(), DomainError> {
        validate_screens(&self.admin_screens)?;
        validate_permissions(&self.permissions)?;
        validate_webhook_types(&self.webhook_types)?;
        validate_task_types(&self.task_types)?;
        let mut locales = BTreeSet::new();
        for pack in &self.language_packs {
            pack.validate()?;
            if !locales.insert(pack.locale.as_str()) {
                return Err(DomainError::validation(
                    "language_packs",
                    format!("duplicate locale `{}`", pack.locale),
                ));
            }
        }
        validate_render_hooks(&self.render_hooks)?;
        validate_background_tasks(&self.background_tasks)?;
        Ok(())
    }

    /// Replace declared language packs with their resolved catalogs.
    #[must_use]
    pub fn resolve(self, packs: Vec<LanguagePack>) -> ResolvedExtensionPoints {
        ResolvedExtensionPoints {
            admin_screens: self.admin_screens,
            permissions: self.permissions,
            webhook_types: self.webhook_types,
            task_types: self.task_types,
            language_packs: packs,
            render_hooks: self.render_hooks,
            background_tasks: self.background_tasks,
        }
    }
}

/// Extension points registered at runtime with language pack files resolved.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResolvedExtensionPoints {
    /// Administrative screens.
    pub admin_screens: Vec<AdminScreen>,
    /// Role and subuser permissions.
    pub permissions: Vec<ExtensionPermission>,
    /// Webhook types.
    pub webhook_types: Vec<WebhookTypeDefinition>,
    /// Schedule task types.
    pub task_types: Vec<TaskTypeDefinition>,
    /// Resolved language packs.
    pub language_packs: Vec<LanguagePack>,
    /// Render-hook content.
    pub render_hooks: Vec<RenderHookContribution>,
    /// Background tasks.
    pub background_tasks: Vec<BackgroundTaskDefinition>,
}

impl ResolvedExtensionPoints {
    /// Whether the extension contributes no points.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.admin_screens.is_empty()
            && self.permissions.is_empty()
            && self.webhook_types.is_empty()
            && self.task_types.is_empty()
            && self.language_packs.is_empty()
            && self.render_hooks.is_empty()
            && self.background_tasks.is_empty()
    }

    /// Validate every resolved contribution.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for the first invalid contribution.
    pub fn validate(&self) -> Result<(), DomainError> {
        validate_screens(&self.admin_screens)?;
        validate_permissions(&self.permissions)?;
        validate_webhook_types(&self.webhook_types)?;
        validate_task_types(&self.task_types)?;
        for pack in &self.language_packs {
            pack.validate()?;
        }
        validate_render_hooks(&self.render_hooks)?;
        validate_background_tasks(&self.background_tasks)?;
        Ok(())
    }
}

/// Merge language packs for `locale` with the core catalog, core keys winning.
#[must_use]
pub fn merge_language_catalog(
    core: &BTreeMap<String, String>,
    packs: &[LanguagePack],
    locale: &str,
) -> BTreeMap<String, String> {
    let mut merged = BTreeMap::new();
    for pack in packs.iter().filter(|pack| pack.locale == locale) {
        for (key, value) in &pack.keys {
            merged.entry(key.clone()).or_insert_with(|| value.clone());
        }
    }
    for (key, value) in core {
        merged.insert(key.clone(), value.clone());
    }
    merged
}

fn validate_screens(screens: &[AdminScreen]) -> Result<(), DomainError> {
    let mut seen = BTreeSet::new();
    for screen in screens {
        screen.validate()?;
        if !seen.insert(screen.id.as_str()) {
            return Err(DomainError::validation(
                "admin_screens",
                format!("duplicate screen `{}`", screen.id),
            ));
        }
    }
    Ok(())
}

fn validate_permissions(permissions: &[ExtensionPermission]) -> Result<(), DomainError> {
    let mut seen = BTreeSet::new();
    for permission in permissions {
        permission.validate()?;
        if !seen.insert(permission.name.as_str()) {
            return Err(DomainError::validation(
                "permissions",
                format!("duplicate permission `{}`", permission.name),
            ));
        }
    }
    Ok(())
}

fn validate_webhook_types(types: &[WebhookTypeDefinition]) -> Result<(), DomainError> {
    let mut seen = BTreeSet::new();
    for kind in types {
        kind.validate()?;
        if !seen.insert(kind.name.as_str()) {
            return Err(DomainError::validation(
                "webhook_types",
                format!("duplicate webhook type `{}`", kind.name),
            ));
        }
    }
    Ok(())
}

fn validate_task_types(types: &[TaskTypeDefinition]) -> Result<(), DomainError> {
    let mut seen = BTreeSet::new();
    for kind in types {
        kind.validate()?;
        if !seen.insert(kind.action.as_str()) {
            return Err(DomainError::validation(
                "task_types",
                format!("duplicate task action `{}`", kind.action),
            ));
        }
    }
    Ok(())
}

fn validate_render_hooks(hooks: &[RenderHookContribution]) -> Result<(), DomainError> {
    for hook in hooks {
        hook.validate()?;
    }
    Ok(())
}

fn validate_background_tasks(tasks: &[BackgroundTaskDefinition]) -> Result<(), DomainError> {
    let mut seen = BTreeSet::new();
    for task in tasks {
        task.validate()?;
        if !seen.insert(task.name.as_str()) {
            return Err(DomainError::validation(
                "background_tasks",
                format!("duplicate background task `{}`", task.name),
            ));
        }
    }
    Ok(())
}

fn validate_slug(field: &'static str, value: &str) -> Result<(), DomainError> {
    if value.is_empty() || value.len() > 64 {
        return Err(DomainError::validation(
            field,
            "must be between 1 and 64 characters",
        ));
    }
    let first = value.chars().next().unwrap_or('-');
    let last = value.chars().last().unwrap_or('-');
    let valid = first.is_ascii_alphanumeric()
        && last.is_ascii_alphanumeric()
        && value
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' || ch == '_');
    if valid {
        Ok(())
    } else {
        Err(DomainError::validation(
            field,
            format!("`{value}` must be a lowercase slug"),
        ))
    }
}

fn validate_pair(value: &str, separator: char, field: &'static str) -> Result<(), DomainError> {
    let mut parts = value.split(separator);
    let first = parts.next().unwrap_or("");
    let second = parts.next().unwrap_or("");
    let extra = parts.next().is_some();
    let valid_part = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
    };
    if extra || !valid_part(first) || !valid_part(second) {
        return Err(DomainError::validation(
            field,
            format!("`{value}` must have two lowercase tokens separated by `{separator}`"),
        ));
    }
    Ok(())
}

fn validate_route(route: &str) -> Result<(), DomainError> {
    if !route.starts_with('/') || route.len() > 256 {
        return Err(DomainError::validation(
            "route",
            "must start with `/` and be at most 256 characters",
        ));
    }
    if route.chars().any(|ch| ch.is_whitespace() || ch == '\\') || route.contains("..") {
        return Err(DomainError::validation(
            "route",
            "must not contain whitespace, backslashes, or `..`",
        ));
    }
    Ok(())
}

fn validate_relative_path(path: &str) -> Result<(), DomainError> {
    if path.is_empty()
        || path.starts_with('/')
        || path.contains('\\')
        || path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(DomainError::validation(
            "path",
            format!("`{path}` must stay inside the extension directory"),
        ));
    }
    Ok(())
}

fn validate_locale(locale: &str) -> Result<(), DomainError> {
    let parts: Vec<&str> = locale.split('-').collect();
    let first_valid = parts.first().is_some_and(|part| {
        (2..=3).contains(&part.len()) && part.chars().all(|ch| ch.is_ascii_lowercase())
    });
    let rest_valid = parts.iter().skip(1).all(|part| {
        let chars: Vec<char> = part.chars().collect();
        let script = chars.len() == 4
            && chars[0].is_ascii_uppercase()
            && chars[1..].iter().all(char::is_ascii_lowercase);
        let region = chars.len() == 2 && chars.iter().all(char::is_ascii_uppercase);
        let numeric = chars.len() == 3 && chars.iter().all(char::is_ascii_digit);
        script || region || numeric
    });
    if first_valid && rest_valid && parts.len() <= 3 {
        Ok(())
    } else {
        Err(DomainError::validation(
            "locale",
            format!("`{locale}` is not a BCP 47 language tag"),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_points() -> ExtensionPoints {
        ExtensionPoints {
            admin_screens: vec![AdminScreen {
                id: "audit".into(),
                title: "Audit".into(),
                route: "/extensions/audit".into(),
                asset_bundle: Some("assets/audit.js".into()),
                required_permission: Some("log list".into()),
            }],
            permissions: vec![
                ExtensionPermission {
                    name: "audit view".into(),
                    description: "Read the audit screen".into(),
                    scope: PermissionScope::Role,
                },
                ExtensionPermission {
                    name: "audit.read".into(),
                    description: "Read server audit entries".into(),
                    scope: PermissionScope::Subuser,
                },
            ],
            webhook_types: vec![WebhookTypeDefinition {
                name: "slack".into(),
                payload_template: Some(r#"{"text":"{{event}}"}"#.into()),
                max_retries: 2,
            }],
            task_types: vec![TaskTypeDefinition {
                action: "audit_flush".into(),
                permission: ServerPermission::SettingsRename,
            }],
            language_packs: vec![LanguagePackDecl {
                locale: "es-ES".into(),
                path: "lang/es-ES.json".into(),
            }],
            render_hooks: vec![RenderHookContribution {
                position: RenderHookPosition::FooterStart,
                content: "<span>audit</span>".into(),
            }],
            background_tasks: vec![BackgroundTaskDefinition {
                name: "audit_prune".into(),
                interval_seconds: 60,
            }],
        }
    }

    #[test]
    fn valid_points_pass_and_report_their_kinds() {
        let points = sample_points();
        points.validate().expect("valid points");
        let kinds = points.declared_kinds();
        assert_eq!(kinds.len(), 7);
        assert!(kinds.contains(&ExtensionPointKind::AdminScreens));
        assert!(kinds.contains(&ExtensionPointKind::BackgroundTasks));
    }

    #[test]
    fn core_permission_collisions_are_rejected() {
        let mut role = sample_points();
        role.permissions[0].name = "node list".into();
        assert!(matches!(
            role.validate(),
            Err(DomainError::Validation {
                field: "permission",
                ..
            })
        ));

        let mut subuser = sample_points();
        subuser.permissions[1].name = "file.read".into();
        assert!(matches!(
            subuser.validate(),
            Err(DomainError::Validation {
                field: "permission",
                ..
            })
        ));
    }

    #[test]
    fn reserved_names_and_bad_routes_are_rejected() {
        let mut webhook = sample_points();
        webhook.webhook_types[0].name = "discord".into();
        assert!(webhook.validate().is_err());

        let mut task = sample_points();
        task.task_types[0].action = "backup".into();
        assert!(task.validate().is_err());

        let mut screen = sample_points();
        screen.admin_screens[0].route = "/../secret".into();
        assert!(screen.validate().is_err());

        let mut pack = sample_points();
        pack.language_packs[0].path = "../escape.json".into();
        assert!(pack.validate().is_err());
    }

    #[test]
    fn duplicates_within_a_point_are_rejected() {
        let mut points = sample_points();
        points.task_types.push(TaskTypeDefinition {
            action: "audit_flush".into(),
            permission: ServerPermission::SettingsRename,
        });
        assert!(matches!(
            points.validate(),
            Err(DomainError::Validation {
                field: "task_types",
                ..
            })
        ));
    }

    #[test]
    fn language_pack_core_keys_win() {
        let core = BTreeMap::from([
            ("hello".to_owned(), "Hello".to_owned()),
            ("bye".to_owned(), "Bye".to_owned()),
        ]);
        let packs = vec![LanguagePack {
            locale: "es-ES".into(),
            keys: BTreeMap::from([
                ("hello".to_owned(), "Hola".to_owned()),
                ("welcome".to_owned(), "Bienvenido".to_owned()),
            ]),
        }];
        let merged = merge_language_catalog(&core, &packs, "es-ES");
        assert_eq!(merged.get("hello").map(String::as_str), Some("Hello"));
        assert_eq!(merged.get("bye").map(String::as_str), Some("Bye"));
        assert_eq!(
            merged.get("welcome").map(String::as_str),
            Some("Bienvenido")
        );
    }
}
