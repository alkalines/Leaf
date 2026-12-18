//! The runtime registry of extension points contributed by enabled extensions.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use leaf_kernel::error::DomainError;

use crate::points::{
    AdminScreen, AvatarProviderDefinition, BackgroundTaskDefinition, BackupAdapterDefinition,
    CaptchaProviderDefinition, EggFeatureDefinition, ExtensionPermission, LanguagePack,
    OAuthProviderDefinition, PermissionScope, RenderHookContribution, RenderHookPosition,
    ResolvedExtensionPoints, TaskTypeDefinition, WebhookTypeDefinition,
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

    /// Registered schedule task types with the extension that contributed
    /// each one, in deterministic load order.
    #[must_use]
    pub fn task_types_with_owner(&self) -> Vec<(String, TaskTypeDefinition)> {
        self.flat_map_with_owner(|points| points.task_types.clone())
    }

    /// Registered schedule task types.
    #[must_use]
    pub fn task_types(&self) -> Vec<TaskTypeDefinition> {
        self.task_types_with_owner()
            .into_iter()
            .map(|(_, task)| task)
            .collect()
    }

    /// The extension and definition of a registered task action.
    #[must_use]
    pub fn task_type(&self, action: &str) -> Option<(String, TaskTypeDefinition)> {
        self.task_types_with_owner()
            .into_iter()
            .find(|(_, task)| task.action == action.trim())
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

    /// Registered background tasks with the extension that contributed each
    /// one, in deterministic load order.
    #[must_use]
    pub fn background_tasks_with_owner(&self) -> Vec<(String, BackgroundTaskDefinition)> {
        self.flat_map_with_owner(|points| points.background_tasks.clone())
    }

    /// Registered background tasks.
    #[must_use]
    pub fn background_tasks(&self) -> Vec<BackgroundTaskDefinition> {
        self.background_tasks_with_owner()
            .into_iter()
            .map(|(_, task)| task)
            .collect()
    }

    /// Registered captcha providers.
    #[must_use]
    pub fn captcha_providers(&self) -> Vec<CaptchaProviderDefinition> {
        self.flat_map(|points| points.captcha_providers.clone())
    }

    /// Registered OAuth providers.
    #[must_use]
    pub fn oauth_providers(&self) -> Vec<OAuthProviderDefinition> {
        self.flat_map(|points| points.oauth_providers.clone())
    }

    /// Registered avatar providers.
    #[must_use]
    pub fn avatar_providers(&self) -> Vec<AvatarProviderDefinition> {
        self.flat_map(|points| points.avatar_providers.clone())
    }

    /// Registered backup storage adapters.
    #[must_use]
    pub fn backup_adapters(&self) -> Vec<BackupAdapterDefinition> {
        self.flat_map(|points| points.backup_adapters.clone())
    }

    /// Registered egg feature rules.
    #[must_use]
    pub fn egg_features(&self) -> Vec<EggFeatureDefinition> {
        self.flat_map(|points| points.egg_features.clone())
    }

    fn flat_map<T>(&self, collect: impl Fn(&ResolvedExtensionPoints) -> Vec<T>) -> Vec<T> {
        let guard = self.read();
        let mut items = Vec::new();
        for points in guard.values() {
            items.extend(collect(points));
        }
        items
    }

    fn flat_map_with_owner<T>(
        &self,
        collect: impl Fn(&ResolvedExtensionPoints) -> Vec<T>,
    ) -> Vec<(String, T)> {
        let guard = self.read();
        let mut items = Vec::new();
        for (extension, points) in guard.iter() {
            items.extend(
                collect(points)
                    .into_iter()
                    .map(|item| (extension.clone(), item)),
            );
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

#[derive(Default)]
struct RegisteredNames {
    permissions: BTreeSet<String>,
    webhook_types: BTreeSet<String>,
    task_types: BTreeSet<String>,
    screens: BTreeSet<String>,
    background_tasks: BTreeSet<String>,
    captcha_providers: BTreeSet<String>,
    oauth_providers: BTreeSet<String>,
    avatar_providers: BTreeSet<String>,
    backup_adapters: BTreeSet<String>,
    egg_features: BTreeSet<String>,
}

fn registered_names(
    existing: &BTreeMap<String, ResolvedExtensionPoints>,
    extension: &str,
) -> RegisteredNames {
    let mut names = RegisteredNames::default();
    for (owner, registered) in existing {
        if owner == extension {
            continue;
        }
        names
            .permissions
            .extend(registered.permissions.iter().map(|item| item.name.clone()));
        names.webhook_types.extend(
            registered
                .webhook_types
                .iter()
                .map(|item| item.name.clone()),
        );
        names
            .task_types
            .extend(registered.task_types.iter().map(|item| item.action.clone()));
        names
            .screens
            .extend(registered.admin_screens.iter().map(|item| item.id.clone()));
        names.background_tasks.extend(
            registered
                .background_tasks
                .iter()
                .map(|item| item.name.clone()),
        );
        names.captcha_providers.extend(
            registered
                .captcha_providers
                .iter()
                .map(|item| item.name.clone()),
        );
        names.oauth_providers.extend(
            registered
                .oauth_providers
                .iter()
                .map(|item| item.name.clone()),
        );
        names.avatar_providers.extend(
            registered
                .avatar_providers
                .iter()
                .map(|item| item.name.clone()),
        );
        names.backup_adapters.extend(
            registered
                .backup_adapters
                .iter()
                .map(|item| item.name.clone()),
        );
        names
            .egg_features
            .extend(registered.egg_features.iter().map(|item| item.name.clone()));
    }
    names
}

fn ensure_no_collision(
    existing: &BTreeMap<String, ResolvedExtensionPoints>,
    extension: &str,
    points: &ResolvedExtensionPoints,
) -> Result<(), DomainError> {
    let names = registered_names(existing, extension);
    check_collision(
        "permission",
        &names.permissions,
        points
            .permissions
            .iter()
            .map(|permission| permission.name.as_str()),
    )?;
    check_collision(
        "webhook_type",
        &names.webhook_types,
        points.webhook_types.iter().map(|kind| kind.name.as_str()),
    )?;
    check_collision(
        "action",
        &names.task_types,
        points.task_types.iter().map(|kind| kind.action.as_str()),
    )?;
    check_collision(
        "screen",
        &names.screens,
        points.admin_screens.iter().map(|screen| screen.id.as_str()),
    )?;
    check_collision(
        "background_task",
        &names.background_tasks,
        points
            .background_tasks
            .iter()
            .map(|task| task.name.as_str()),
    )?;
    check_collision(
        "captcha_provider",
        &names.captcha_providers,
        points
            .captcha_providers
            .iter()
            .map(|provider| provider.name.as_str()),
    )?;
    check_collision(
        "oauth_provider",
        &names.oauth_providers,
        points
            .oauth_providers
            .iter()
            .map(|provider| provider.name.as_str()),
    )?;
    check_collision(
        "avatar_provider",
        &names.avatar_providers,
        points
            .avatar_providers
            .iter()
            .map(|provider| provider.name.as_str()),
    )?;
    check_collision(
        "backup_adapter",
        &names.backup_adapters,
        points
            .backup_adapters
            .iter()
            .map(|adapter| adapter.name.as_str()),
    )?;
    check_collision(
        "egg_feature",
        &names.egg_features,
        points
            .egg_features
            .iter()
            .map(|feature| feature.name.as_str()),
    )?;
    Ok(())
}

fn check_collision<'a>(
    field: &'static str,
    existing: &BTreeSet<String>,
    names: impl IntoIterator<Item = &'a str>,
) -> Result<(), DomainError> {
    for name in names {
        if existing.contains(name) {
            return Err(DomainError::validation(
                field,
                format!("`{name}` is already registered by another extension"),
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
            ..ExtensionPoints::default()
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

    #[test]
    fn provider_and_adapter_points_are_exposed_and_collide_across_extensions() {
        let registry = ExtensionPointRegistry::new();
        let registered = ResolvedExtensionPoints {
            captcha_providers: vec![crate::points::CaptchaProviderDefinition {
                name: "turnstile".into(),
                label: "Turnstile".into(),
            }],
            oauth_providers: vec![crate::points::OAuthProviderDefinition {
                name: "github".into(),
                label: "GitHub".into(),
            }],
            avatar_providers: vec![crate::points::AvatarProviderDefinition {
                name: "boring-avatars".into(),
                label: "Boring Avatars".into(),
            }],
            backup_adapters: vec![crate::points::BackupAdapterDefinition {
                name: "backblaze-b2".into(),
                label: "Backblaze B2".into(),
            }],
            egg_features: vec![crate::points::EggFeatureDefinition {
                name: "custom_env".into(),
                label: "Custom environment".into(),
                environment: BTreeMap::from([("CUSTOM_FEATURE".into(), "on".into())]),
            }],
            ..ResolvedExtensionPoints::default()
        };
        registry
            .register("first", registered.clone())
            .expect("registers");

        assert_eq!(registry.captcha_providers()[0].name, "turnstile");
        assert_eq!(registry.oauth_providers()[0].name, "github");
        assert_eq!(registry.avatar_providers()[0].name, "boring-avatars");
        assert_eq!(registry.backup_adapters()[0].name, "backblaze-b2");
        assert_eq!(registry.egg_features()[0].name, "custom_env");

        let error = registry
            .register("second", registered)
            .expect_err("collision rejected");
        assert!(matches!(
            error,
            DomainError::Validation {
                field: "captcha_provider",
                ..
            }
        ));
    }
}
