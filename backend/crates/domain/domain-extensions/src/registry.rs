//! The runtime registry of extension points contributed by enabled extensions.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use leaf_kernel::error::DomainError;

use crate::points::{
    AdminScreen, BackgroundTaskDefinition, ExtensionPermission, LanguagePack, PermissionScope,
    RenderHookContribution, RenderHookPosition, ResolvedExtensionPoints, TaskTypeDefinition,
    WebhookTypeDefinition,
};

/// Contributions registered by enabled extensions, keyed by extension
/// identifier and returned in deterministic load order.
#[derive(Debug, Default)]
pub struct ExtensionPointRegistry {
    extensions: RwLock<BTreeMap<String, ResolvedExtensionPoints>>,
}

impl ExtensionPointRegistry {
    /// Build an empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Register or replace one extension's contributions.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the extension identifier is
    /// blank, a contribution is invalid, or a name collides with another
    /// extension's contribution.
    pub fn register(
        &self,
        extension: &str,
        points: ResolvedExtensionPoints,
    ) -> Result<(), DomainError> {
        if extension.trim().is_empty() {
            return Err(DomainError::validation(
                "extension",
                "extension identifier must not be empty",
            ));
        }
        points.validate()?;
        let mut guard = self.write();
        ensure_no_collision(&guard, extension, &points)?;
        guard.insert(extension.to_owned(), points);
        Ok(())
    }

    /// Drop everything `extension` registered.
    pub fn unregister(&self, extension: &str) {
        self.write().remove(extension);
    }

    /// Whether `extension` currently has registered contributions.
    #[must_use]
    pub fn contains(&self, extension: &str) -> bool {
        self.read().contains_key(extension)
    }

    /// Registered extension identifiers in deterministic order.
    #[must_use]
    pub fn extensions(&self) -> Vec<String> {
        self.read().keys().cloned().collect()
    }

    /// Every registered permission, role and subuser alike.
    #[must_use]
    pub fn permissions(&self) -> Vec<ExtensionPermission> {
        self.flat_map(|points| points.permissions.clone())
    }

    /// Registered administrative role permissions.
    #[must_use]
    pub fn role_permissions(&self) -> Vec<ExtensionPermission> {
        self.permissions()
            .into_iter()
            .filter(|permission| permission.scope == PermissionScope::Role)
            .collect()
    }

    /// Registered server subuser permissions.
    #[must_use]
    pub fn subuser_permissions(&self) -> Vec<ExtensionPermission> {
        self.permissions()
            .into_iter()
            .filter(|permission| permission.scope == PermissionScope::Subuser)
            .collect()
    }

    /// Registered webhook types.
    #[must_use]
    pub fn webhook_types(&self) -> Vec<WebhookTypeDefinition> {
        self.flat_map(|points| points.webhook_types.clone())
    }

    /// Registered schedule task types.
    #[must_use]
    pub fn task_types(&self) -> Vec<TaskTypeDefinition> {
        self.flat_map(|points| points.task_types.clone())
    }

    /// Registered language packs.
    #[must_use]
    pub fn language_packs(&self) -> Vec<LanguagePack> {
        self.flat_map(|points| points.language_packs.clone())
    }

    /// Every render-hook contribution.
    #[must_use]
    pub fn render_hooks(&self) -> Vec<RenderHookContribution> {
        self.flat_map(|points| points.render_hooks.clone())
    }

    /// Content contributed to one render-hook position.
    #[must_use]
    pub fn render_hook_content(&self, position: RenderHookPosition) -> Vec<String> {
        self.render_hooks()
            .into_iter()
            .filter(|hook| hook.position == position)
            .map(|hook| hook.content)
            .collect()
    }

    /// Registered administrative screens.
    #[must_use]
    pub fn admin_screens(&self) -> Vec<AdminScreen> {
        self.flat_map(|points| points.admin_screens.clone())
    }

    /// Registered background tasks.
    #[must_use]
    pub fn background_tasks(&self) -> Vec<BackgroundTaskDefinition> {
        self.flat_map(|points| points.background_tasks.clone())
    }

    fn flat_map<T>(&self, collect: impl Fn(&ResolvedExtensionPoints) -> Vec<T>) -> Vec<T> {
        let guard = self.read();
        let mut items = Vec::new();
        for points in guard.values() {
            items.extend(collect(points));
        }
        items
    }

    fn read(&self) -> RwLockReadGuard<'_, BTreeMap<String, ResolvedExtensionPoints>> {
        self.extensions
            .read()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> RwLockWriteGuard<'_, BTreeMap<String, ResolvedExtensionPoints>> {
        self.extensions
            .write()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

fn ensure_no_collision(
    existing: &BTreeMap<String, ResolvedExtensionPoints>,
    extension: &str,
    points: &ResolvedExtensionPoints,
) -> Result<(), DomainError> {
    let mut permissions = BTreeSet::new();
    let mut webhook_types = BTreeSet::new();
    let mut task_types = BTreeSet::new();
    let mut screens = BTreeSet::new();
    let mut tasks = BTreeSet::new();
    for (owner, registered) in existing {
        if owner == extension {
            continue;
        }
        for permission in &registered.permissions {
            permissions.insert(permission.name.as_str());
        }
        for kind in &registered.webhook_types {
            webhook_types.insert(kind.name.as_str());
        }
        for kind in &registered.task_types {
            task_types.insert(kind.action.as_str());
        }
        for screen in &registered.admin_screens {
            screens.insert(screen.id.as_str());
        }
        for task in &registered.background_tasks {
            tasks.insert(task.name.as_str());
        }
    }
    for permission in &points.permissions {
        if permissions.contains(permission.name.as_str()) {
            return Err(DomainError::validation(
                "permission",
                format!(
                    "`{}` is already registered by another extension",
                    permission.name
                ),
            ));
        }
    }
    for kind in &points.webhook_types {
        if webhook_types.contains(kind.name.as_str()) {
            return Err(DomainError::validation(
                "webhook_type",
                format!("`{}` is already registered by another extension", kind.name),
            ));
        }
    }
    for kind in &points.task_types {
        if task_types.contains(kind.action.as_str()) {
            return Err(DomainError::validation(
                "action",
                format!(
                    "`{}` is already registered by another extension",
                    kind.action
                ),
            ));
        }
    }
    for screen in &points.admin_screens {
        if screens.contains(screen.id.as_str()) {
            return Err(DomainError::validation(
                "screen",
                format!("`{}` is already registered by another extension", screen.id),
            ));
        }
    }
    for task in &points.background_tasks {
        if tasks.contains(task.name.as_str()) {
            return Err(DomainError::validation(
                "background_task",
                format!("`{}` is already registered by another extension", task.name),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::points::{ExtensionPoints, LanguagePackDecl};
    use domain_access::ServerPermission;
    use std::collections::BTreeMap;

    fn points() -> ResolvedExtensionPoints {
        ExtensionPoints {
            admin_screens: vec![AdminScreen {
                id: "audit".into(),
                title: "Audit".into(),
                route: "/extensions/audit".into(),
                asset_bundle: None,
                required_permission: None,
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
                payload_template: None,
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
                position: RenderHookPosition::HeaderActions,
                content: "<button>audit</button>".into(),
            }],
            background_tasks: vec![BackgroundTaskDefinition {
                name: "audit_prune".into(),
                interval_seconds: 60,
            }],
        }
        .resolve(vec![LanguagePack {
            locale: "es-ES".into(),
            keys: BTreeMap::from([("hello".to_owned(), "Hola".to_owned())]),
        }])
    }

    #[test]
    fn registration_exposes_each_point_and_unregister_removes_it() {
        let registry = ExtensionPointRegistry::new();
        registry.register("audit", points()).expect("registers");

        assert_eq!(registry.role_permissions().len(), 1);
        assert_eq!(registry.role_permissions()[0].name, "audit view");
        assert_eq!(registry.subuser_permissions().len(), 1);
        assert_eq!(registry.subuser_permissions()[0].name, "audit.read");
        assert_eq!(registry.webhook_types()[0].name, "slack");
        assert_eq!(registry.task_types()[0].action, "audit_flush");
        assert_eq!(registry.language_packs()[0].locale, "es-ES");
        assert_eq!(
            registry.render_hook_content(RenderHookPosition::HeaderActions),
            vec!["<button>audit</button>".to_owned()]
        );
        assert_eq!(registry.admin_screens()[0].id, "audit");
        assert_eq!(registry.background_tasks()[0].name, "audit_prune");
        points().validate().expect("resolved points validate");

        registry.unregister("audit");
        assert!(!registry.contains("audit"));
        assert_eq!(registry.permissions().len(), 0);
        assert_eq!(registry.webhook_types().len(), 0);
        assert_eq!(registry.task_types().len(), 0);
        assert_eq!(registry.admin_screens().len(), 0);
        assert_eq!(registry.background_tasks().len(), 0);
    }

    #[test]
    fn collisions_across_extensions_are_rejected() {
        let registry = ExtensionPointRegistry::new();
        registry.register("first", points()).expect("registers");
        let error = registry
            .register("second", points())
            .expect_err("collision rejected");
        assert!(matches!(
            error,
            DomainError::Validation {
                field: "permission",
                ..
            }
        ));
        assert!(!registry.contains("second"));
    }
}
