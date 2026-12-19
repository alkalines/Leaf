//! Registered schedule task actions and the permission each requires.

use std::collections::BTreeMap;
use std::sync::Arc;

use domain_access::ServerPermission;
use domain_extensions::{ExtensionPointRegistry, TaskTypeDefinition};
use leaf_kernel::error::DomainError;

/// How a registered task action is authorized.
#[derive(Debug, Clone, PartialEq, Eq)]
enum TaskKind {
    /// A power signal; the payload selects the control permission.
    PowerSignal,
    /// A fixed server permission, with whether the action needs a payload.
    Fixed {
        permission: ServerPermission,
        payload_required: bool,
    },
}

/// One registered task action as callers discover it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskType {
    /// The task action name.
    pub action: String,
    /// The server permissions that authorize the action.
    pub permissions: Vec<ServerPermission>,
    /// The extension that contributed the action, when any.
    pub extension: Option<String>,
}

/// The task actions a schedule accepts.
///
/// The built-in actions are `power`, `command`, `delete_files`, and `backup`.
/// An extension registers another action together with the server permission
/// it requires.
#[derive(Debug, Clone)]
pub struct TaskTypeRegistry {
    kinds: BTreeMap<String, TaskKind>,
    extensions: Option<Arc<ExtensionPointRegistry>>,
}

impl Default for TaskTypeRegistry {
    fn default() -> Self {
        Self::builtin()
    }
}

impl TaskTypeRegistry {
    /// The built-in actions every panel accepts.
    #[must_use]
    pub fn builtin() -> Self {
        let mut kinds = BTreeMap::new();
        kinds.insert("power".to_owned(), TaskKind::PowerSignal);
        kinds.insert(
            "command".to_owned(),
            TaskKind::Fixed {
                permission: ServerPermission::ControlConsole,
                payload_required: true,
            },
        );
        kinds.insert(
            "delete_files".to_owned(),
            TaskKind::Fixed {
                permission: ServerPermission::FileDelete,
                payload_required: true,
            },
        );
        kinds.insert(
            "backup".to_owned(),
            TaskKind::Fixed {
                permission: ServerPermission::BackupCreate,
                payload_required: false,
            },
        );
        Self {
            kinds,
            extensions: None,
        }
    }

    /// Resolve task actions contributed by enabled extensions through
    /// `registry`, so enabling or disabling an extension takes effect without
    /// rebuilding the service.
    #[must_use]
    pub fn with_extension_points(mut self, registry: Arc<ExtensionPointRegistry>) -> Self {
        self.extensions = Some(registry);
        self
    }

    /// Register another task action that requires `permission`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the action name is blank.
    pub fn register(
        &mut self,
        action: impl Into<String>,
        permission: ServerPermission,
    ) -> Result<(), DomainError> {
        let action = action.into().trim().to_owned();
        if action.is_empty() {
            return Err(DomainError::validation("action", "blank"));
        }
        self.kinds.insert(
            action,
            TaskKind::Fixed {
                permission,
                payload_required: false,
            },
        );
        Ok(())
    }

    /// Resolve the server permission an action requires after validating the
    /// action name and payload.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an unregistered action, a blank
    /// required payload, or an unknown power signal.
    pub fn required_permission(
        &self,
        action: &str,
        payload: &str,
    ) -> Result<ServerPermission, DomainError> {
        let action = action.trim();
        if let Some(kind) = self.kinds.get(action) {
            return match kind {
                TaskKind::PowerSignal => match payload.trim() {
                    "start" => Ok(ServerPermission::ControlStart),
                    "stop" | "kill" => Ok(ServerPermission::ControlStop),
                    "restart" => Ok(ServerPermission::ControlRestart),
                    other => Err(DomainError::validation(
                        "payload",
                        format!("unknown power action `{other}`"),
                    )),
                },
                TaskKind::Fixed {
                    permission,
                    payload_required,
                } => {
                    if *payload_required && payload.trim().is_empty() {
                        return Err(DomainError::validation("payload", "blank"));
                    }
                    Ok(*permission)
                }
            };
        }
        if let Some((_, task)) = self.extension_task(action) {
            return Ok(task.permission);
        }
        Err(DomainError::validation(
            "action",
            format!("unknown task action `{action}`"),
        ))
    }

    /// Whether an action is registered.
    #[must_use]
    pub fn contains(&self, action: &str) -> bool {
        let action = action.trim();
        self.kinds.contains_key(action) || self.extension_task(action).is_some()
    }

    /// The extension that contributed `action`, when an extension did.
    #[must_use]
    pub fn extension_of(&self, action: &str) -> Option<String> {
        let action = action.trim();
        self.extension_task(action).map(|(extension, _)| extension)
    }

    /// Every registered task action, ordered by action name.
    #[must_use]
    pub fn list(&self) -> Vec<TaskType> {
        let mut tasks: BTreeMap<String, TaskType> = BTreeMap::new();
        for (action, kind) in &self.kinds {
            let (permissions, extension) = match kind {
                TaskKind::PowerSignal => (
                    vec![
                        ServerPermission::ControlStart,
                        ServerPermission::ControlStop,
                        ServerPermission::ControlRestart,
                    ],
                    None,
                ),
                TaskKind::Fixed { permission, .. } => (vec![*permission], None),
            };
            tasks.insert(
                action.clone(),
                TaskType {
                    action: action.clone(),
                    permissions,
                    extension,
                },
            );
        }
        if let Some(registry) = &self.extensions {
            for (extension, task) in registry.task_types_with_owner() {
                tasks.entry(task.action.clone()).or_insert(TaskType {
                    action: task.action,
                    permissions: vec![task.permission],
                    extension: Some(extension),
                });
            }
        }
        tasks.into_values().collect()
    }

    fn extension_task(&self, action: &str) -> Option<(String, TaskTypeDefinition)> {
        self.extensions
            .as_ref()
            .and_then(|registry| registry.task_type(action))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_actions_map_to_their_permissions() {
        let registry = TaskTypeRegistry::builtin();

        assert_eq!(
            registry.required_permission("command", "say hi"),
            Ok(ServerPermission::ControlConsole)
        );
        assert_eq!(
            registry.required_permission("delete_files", "/tmp/a"),
            Ok(ServerPermission::FileDelete)
        );
        assert_eq!(
            registry.required_permission("backup", ""),
            Ok(ServerPermission::BackupCreate)
        );
        assert_eq!(
            registry.required_permission("power", "start"),
            Ok(ServerPermission::ControlStart)
        );
        assert_eq!(
            registry.required_permission("power", "stop"),
            Ok(ServerPermission::ControlStop)
        );
        assert_eq!(
            registry.required_permission("power", "kill"),
            Ok(ServerPermission::ControlStop)
        );
        assert_eq!(
            registry.required_permission("power", "restart"),
            Ok(ServerPermission::ControlRestart)
        );
    }

    #[test]
    fn unknown_action_payload_and_registration_are_validated() {
        let mut registry = TaskTypeRegistry::builtin();

        assert!(matches!(
            registry.required_permission("explode", ""),
            Err(DomainError::Validation {
                field: "action",
                ..
            })
        ));
        assert!(matches!(
            registry.required_permission("power", "hodor"),
            Err(DomainError::Validation {
                field: "payload",
                ..
            })
        ));
        assert!(matches!(
            registry.required_permission("command", "  "),
            Err(DomainError::Validation {
                field: "payload",
                ..
            })
        ));
        assert!(matches!(
            registry.register("  ", ServerPermission::ScheduleUpdate),
            Err(DomainError::Validation {
                field: "action",
                ..
            })
        ));

        registry
            .register("custom", ServerPermission::StartupUpdate)
            .expect("a named action registers");
        assert!(registry.contains("custom"));
        assert_eq!(
            registry.required_permission("custom", "anything"),
            Ok(ServerPermission::StartupUpdate)
        );
    }

    #[test]
    fn extension_points_add_task_actions() {
        let registry = Arc::new(ExtensionPointRegistry::new());
        registry
            .register(
                "audit",
                domain_extensions::ResolvedExtensionPoints {
                    task_types: vec![domain_extensions::TaskTypeDefinition {
                        action: "audit_flush".into(),
                        permission: ServerPermission::StartupUpdate,
                    }],
                    ..domain_extensions::ResolvedExtensionPoints::default()
                },
            )
            .expect("extension points register");
        let actions = TaskTypeRegistry::builtin().with_extension_points(Arc::clone(&registry));

        assert!(actions.contains("audit_flush"));
        assert_eq!(
            actions.extension_of("audit_flush").as_deref(),
            Some("audit")
        );
        assert_eq!(
            actions.required_permission("audit_flush", ""),
            Ok(ServerPermission::StartupUpdate)
        );
        let listed = actions.list();
        let custom = listed
            .iter()
            .find(|task| task.action == "audit_flush")
            .expect("extension action listed");
        assert_eq!(custom.extension.as_deref(), Some("audit"));
        assert_eq!(custom.permissions, vec![ServerPermission::StartupUpdate]);
        assert!(
            listed.iter().any(|task| task.action == "power"),
            "built-ins stay listed"
        );

        registry.unregister("audit");
        assert!(!actions.contains("audit_flush"));
        assert!(actions.required_permission("audit_flush", "").is_err());
    }
}
