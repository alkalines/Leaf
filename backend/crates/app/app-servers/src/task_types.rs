//! Registered schedule task actions and the permission each requires.

use std::collections::BTreeMap;

use domain_access::ServerPermission;
use domain_extensions::ExtensionPointRegistry;
use leaf_kernel::error::DomainError;

/// How a registered task action is authorized.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TaskKind {
    /// A power signal; the payload selects the control permission.
    PowerSignal,
    /// A fixed server permission, with whether the action needs a payload.
    Fixed {
        permission: ServerPermission,
        payload_required: bool,
    },
}

/// The task actions a schedule accepts.
///
/// The built-in actions are `power`, `command`, `delete_files`, and `backup`.
/// An extension registers another action together with the server permission
/// it requires.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskTypeRegistry {
    kinds: BTreeMap<String, TaskKind>,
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
        Self { kinds }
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
        let kind = self.kinds.get(action).ok_or_else(|| {
            DomainError::validation("action", format!("unknown task action `{action}`"))
        })?;
        match kind {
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
        }
    }

    /// Whether an action is registered.
    #[must_use]
    pub fn contains(&self, action: &str) -> bool {
        self.kinds.contains_key(action.trim())
    }

    /// Register every task action contributed by enabled extensions.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a contributed action collides
    /// with an already registered action.
    pub fn apply_extension_points(
        &mut self,
        registry: &ExtensionPointRegistry,
    ) -> Result<(), DomainError> {
        for task in registry.task_types() {
            if self.contains(&task.action) {
                return Err(DomainError::validation(
                    "action",
                    format!("task action `{}` is already registered", task.action),
                ));
            }
            self.register(task.action, task.permission)?;
        }
        Ok(())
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
        let registry = ExtensionPointRegistry::new();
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
        let mut actions = TaskTypeRegistry::builtin();
        actions
            .apply_extension_points(&registry)
            .expect("extension action registers");

        assert!(actions.contains("audit_flush"));
        assert_eq!(
            actions.required_permission("audit_flush", ""),
            Ok(ServerPermission::StartupUpdate)
        );
    }
}
