//! Server startup selection, variable editing, and resolved command rendering.

use std::collections::BTreeMap;
use std::sync::Arc;

use app_operations::{ActivityDraft, ActivitySink, ActivitySubject};
use domain_access::ServerPermission;
use domain_eggs::{Egg, EggRepository, EggVariable, EggVariableRepository};
use domain_servers::{Allocation, Server};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{EggId, ServerId, UserId};
use thiserror::Error;

use crate::service::{Actor, ServerService};

/// The marker substituted for a variable the caller may not view.
pub const HIDDEN_VALUE: &str = "<hidden>";

/// A startup rule refused the request.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum StartupError {
    /// A domain rule rejected the operation.
    #[error(transparent)]
    Domain(#[from] DomainError),
    /// The caller tried to change a variable marked not user-editable.
    #[error("the variable `{0}` is not editable")]
    NotEditable(String),
}

/// One user-viewable variable of a server's egg, with its server value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupVariable {
    /// Environment variable name.
    pub env_variable: String,
    /// Display name.
    pub name: String,
    /// Description.
    pub description: String,
    /// The server's current value, falling back to the egg default.
    pub value: String,
    /// The egg's default value.
    pub default_value: String,
    /// Validation rules.
    pub rules: Vec<String>,
    /// Whether a required rule marks the variable required.
    pub required: bool,
    /// Whether users may view the value.
    pub user_viewable: bool,
    /// Whether users may edit the value.
    pub user_editable: bool,
    /// Sort order.
    pub sort_order: i32,
}

/// A server's startup settings as the owner may see them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupSettings {
    /// The egg the server uses, when any.
    pub egg_id: Option<EggId>,
    /// The currently selected Docker image.
    pub image: String,
    /// The images the egg allows.
    pub images: Vec<String>,
    /// The selected startup command.
    pub startup: Option<String>,
    /// The startup commands the egg allows.
    pub startup_commands: Vec<String>,
    /// The startup command with placeholders resolved for display.
    pub resolved_startup: String,
    /// Only the variables the caller may view.
    pub variables: Vec<StartupVariable>,
}

/// Server startup use cases.
pub struct StartupService {
    servers: Arc<ServerService>,
    eggs: Arc<dyn EggRepository>,
    variables: Arc<dyn EggVariableRepository>,
    activity: Arc<dyn ActivitySink>,
}

impl StartupService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        servers: Arc<ServerService>,
        eggs: Arc<dyn EggRepository>,
        variables: Arc<dyn EggVariableRepository>,
        activity: Arc<dyn ActivitySink>,
    ) -> Self {
        Self {
            servers,
            eggs,
            variables,
            activity,
        }
    }

    /// Read a server's startup settings, hiding non-viewable variables.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server, a missing egg
    /// variable, or a missing egg, and [`DomainError::Forbidden`] without
    /// `startup read`.
    pub async fn settings(
        &self,
        actor: Actor,
        id: ServerId,
    ) -> Result<StartupSettings, DomainError> {
        let server = self.servers.get(actor.clone(), id).await?;
        actor.require_server_permission(ServerPermission::StartupRead)?;
        self.build_settings(&server).await
    }

    /// Change a user-editable variable after validating its rules.
    ///
    /// # Errors
    ///
    /// Returns [`StartupError::NotEditable`] when the variable is not
    /// user-editable, [`DomainError::Validation`] when a rule rejects the
    /// value, [`DomainError::Conflict`] while the server is in a conflict
    /// state, and [`DomainError::NotFound`] for an unknown variable.
    pub async fn update_variable(
        &self,
        actor: Actor,
        id: ServerId,
        key: &str,
        value: &str,
    ) -> Result<StartupSettings, StartupError> {
        let mut server = self.servers.get(actor.clone(), id).await?;
        actor.require_server_permission(ServerPermission::StartupUpdate)?;
        Self::ensure_editable(&server)?;
        let egg_id = server
            .egg_id()
            .ok_or_else(|| DomainError::conflict("the server does not use an egg"))?;
        let variable = self
            .variables
            .find_by_env(egg_id, key)
            .await?
            .ok_or_else(|| DomainError::not_found("variable"))?;
        if !variable.user_editable() {
            return Err(StartupError::NotEditable(
                variable.env_variable().to_owned(),
            ));
        }
        variable.validate_value(value)?;
        let stored = if value.trim().is_empty() {
            String::new()
        } else {
            value.to_owned()
        };
        server.set_variable(variable.env_variable(), stored);
        self.servers.servers().update(&server).await?;
        self.record(
            actor.user_id,
            id,
            serde_json::json!({ "variable": variable.env_variable() }),
        )
        .await?;
        self.build_settings(&server)
            .await
            .map_err(StartupError::from)
    }

    /// Select a Docker image from the egg's images.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the image is blank or outside
    /// the egg's images, [`DomainError::Conflict`] while the server is in a
    /// conflict state, and [`DomainError::Forbidden`] without
    /// `startup docker-image`.
    pub async fn update_image(
        &self,
        actor: Actor,
        id: ServerId,
        image: &str,
    ) -> Result<StartupSettings, StartupError> {
        let mut server = self.servers.get(actor.clone(), id).await?;
        actor.require_server_permission(ServerPermission::StartupDockerImage)?;
        Self::ensure_editable(&server)?;
        self.validate_image(&server, image).await?;
        server.set_image(image)?;
        self.servers.servers().update(&server).await?;
        self.record(actor.user_id, id, serde_json::json!({ "image": image }))
            .await?;
        self.build_settings(&server)
            .await
            .map_err(StartupError::from)
    }

    /// Select a startup command from the egg's startup commands.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the command is blank or not
    /// one of the egg's commands, [`DomainError::Conflict`] while the server is
    /// in a conflict state, and [`DomainError::Forbidden`] without
    /// `startup update`.
    pub async fn update_startup(
        &self,
        actor: Actor,
        id: ServerId,
        startup: &str,
    ) -> Result<StartupSettings, StartupError> {
        let mut server = self.servers.get(actor.clone(), id).await?;
        actor.require_server_permission(ServerPermission::StartupUpdate)?;
        Self::ensure_editable(&server)?;
        if startup.trim().is_empty() {
            return Err(DomainError::validation("startup", "blank").into());
        }
        if let Some(egg_id) = server.egg_id() {
            let egg = self.require_egg(egg_id).await?;
            if !egg
                .startup_commands()
                .iter()
                .any(|command| command == startup)
            {
                return Err(DomainError::validation(
                    "startup",
                    "not one of the egg's startup commands",
                )
                .into());
            }
        }
        server.set_startup(Some(startup.to_owned()));
        self.servers.servers().update(&server).await?;
        self.record(actor.user_id, id, serde_json::json!({ "startup": startup }))
            .await?;
        self.build_settings(&server)
            .await
            .map_err(StartupError::from)
    }

    /// Change the server's egg, resetting image and startup to the new egg's
    /// defaults and optionally preserving variable values by environment name.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a non-administrator,
    /// [`DomainError::NotFound`] when the egg is missing,
    /// [`DomainError::Conflict`] while the server is in a conflict state, and
    /// [`DomainError::Validation`] when a preserved value fails the new
    /// egg's rules.
    pub async fn change_egg(
        &self,
        actor: Actor,
        id: ServerId,
        egg_id: EggId,
        preserve_variables: bool,
    ) -> Result<StartupSettings, StartupError> {
        let mut server = self.servers.get(actor.clone(), id).await?;
        if !actor.is_admin {
            return Err(DomainError::Forbidden.into());
        }
        Self::ensure_editable(&server)?;
        let egg = self.require_egg(egg_id).await?;
        let image = egg.docker_images().first().cloned().ok_or_else(|| {
            DomainError::validation("docker_images", "at least one image is required")
        })?;
        let startup = egg.startup_commands().first().cloned().ok_or_else(|| {
            DomainError::validation(
                "startup_commands",
                "at least one startup command is required",
            )
        })?;
        let egg_variables = self.variables.list_by_egg(egg.id()).await?;
        let mut values = BTreeMap::new();
        for variable in &egg_variables {
            let value = if preserve_variables
                && let Some(existing) = server.variable_value(variable.env_variable())
            {
                variable.validate_value(existing)?;
                existing.to_owned()
            } else {
                variable.default_value().to_owned()
            };
            values.insert(variable.env_variable().to_owned(), value);
        }
        let previous_egg = server.egg_id();
        server.set_egg_id(Some(egg.id()));
        server.set_image(image)?;
        server.set_startup(Some(startup));
        server.set_egg_variables(values);
        self.servers.servers().update(&server).await?;
        self.activity
            .record(
                ActivityDraft::new("server:egg.change", vec![ActivitySubject::server(id)])
                    .with_actor(actor.user_id)
                    .with_properties(serde_json::json!({
                        "old_egg": previous_egg.map(|egg| egg.to_string()),
                        "new_egg": egg.id().to_string(),
                        "preserve_variables": preserve_variables,
                    })),
            )
            .await?;
        self.build_settings(&server)
            .await
            .map_err(StartupError::from)
    }

    /// Reject an image the server's egg does not allow.
    ///
    /// Servers without an egg accept any non-blank image.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank image or one outside the
    /// egg's images, and [`DomainError::NotFound`] when the egg is missing.
    pub async fn validate_image(&self, server: &Server, image: &str) -> Result<(), DomainError> {
        if image.trim().is_empty() {
            return Err(DomainError::validation("image", "blank"));
        }
        if let Some(egg_id) = server.egg_id() {
            let egg = self.require_egg(egg_id).await?;
            if !egg.docker_images().iter().any(|allowed| allowed == image) {
                return Err(DomainError::validation(
                    "image",
                    "not one of the egg's images",
                ));
            }
        }
        Ok(())
    }

    fn ensure_editable(server: &Server) -> Result<(), DomainError> {
        if server.is_conflict() {
            return Err(DomainError::conflict("the server is in a conflict state"));
        }
        Ok(())
    }

    async fn require_egg(&self, egg_id: EggId) -> Result<Egg, DomainError> {
        self.eggs
            .find_by_id(egg_id)
            .await?
            .ok_or_else(|| DomainError::not_found("egg"))
    }

    async fn record(
        &self,
        actor: UserId,
        server: ServerId,
        properties: serde_json::Value,
    ) -> Result<(), DomainError> {
        self.activity
            .record(
                ActivityDraft::new(
                    "server:startup.update",
                    vec![ActivitySubject::server(server)],
                )
                .with_actor(actor)
                .with_properties(properties),
            )
            .await
    }

    async fn build_settings(&self, server: &Server) -> Result<StartupSettings, DomainError> {
        let Some(egg_id) = server.egg_id() else {
            return Ok(StartupSettings {
                egg_id: None,
                image: server.spec().image().to_owned(),
                images: Vec::new(),
                startup: server.startup().map(str::to_owned),
                startup_commands: Vec::new(),
                resolved_startup: server.startup().unwrap_or_default().to_owned(),
                variables: Vec::new(),
            });
        };
        let egg = self.require_egg(egg_id).await?;
        let mut egg_variables = self.variables.list_by_egg(egg_id).await?;
        egg_variables.sort_by(|left, right| {
            left.sort_order()
                .cmp(&right.sort_order())
                .then_with(|| left.env_variable().cmp(right.env_variable()))
        });
        let startup = server
            .startup()
            .map(str::to_owned)
            .or_else(|| egg.startup_commands().first().cloned());
        let allocations = self
            .servers
            .servers()
            .list_allocations(server.node_id())
            .await?;
        let resolved_startup = startup.as_deref().map_or_else(String::new, |template| {
            resolve_startup(template, server, &allocations, &egg_variables)
        });
        let variables = egg_variables
            .iter()
            .filter(|variable| variable.user_viewable())
            .map(|variable| StartupVariable {
                env_variable: variable.env_variable().to_owned(),
                name: variable.name().to_owned(),
                description: variable.description().to_owned(),
                value: server
                    .variable_value(variable.env_variable())
                    .unwrap_or_else(|| variable.default_value())
                    .to_owned(),
                default_value: variable.default_value().to_owned(),
                rules: variable.rules().to_vec(),
                required: variable.is_required(),
                user_viewable: variable.user_viewable(),
                user_editable: variable.user_editable(),
                sort_order: variable.sort_order(),
            })
            .collect();
        Ok(StartupSettings {
            egg_id: Some(egg.id()),
            image: server.spec().image().to_owned(),
            images: egg.docker_images().to_vec(),
            startup,
            startup_commands: egg.startup_commands().to_vec(),
            resolved_startup,
            variables,
        })
    }
}

/// Substitute server values and egg variables into a startup command.
fn resolve_startup(
    template: &str,
    server: &Server,
    allocations: &[Allocation],
    variables: &[EggVariable],
) -> String {
    let primary = allocations
        .iter()
        .filter(|allocation| allocation.server_id() == Some(server.id()))
        .min_by_key(|allocation| (u8::from(!allocation.is_primary()), allocation.port()));
    let mut resolved = template.to_owned();
    resolved = resolved.replace("{{SERVER_MEMORY}}", &server.spec().memory_mb().to_string());
    resolved = resolved.replace(
        "{{SERVER_PORT}}",
        &primary.map_or_else(String::new, |allocation| allocation.port().to_string()),
    );
    resolved = resolved.replace(
        "{{SERVER_IP}}",
        &primary.map_or_else(String::new, |allocation| allocation.ip().to_string()),
    );
    resolved = resolved.replace("{{SERVER_UUID}}", &server.id().to_string());
    for variable in variables {
        let value = server
            .variable_value(variable.env_variable())
            .unwrap_or_else(|| variable.default_value());
        let shown = if variable.user_viewable() {
            value
        } else {
            HIDDEN_VALUE
        };
        resolved = resolved.replace(&format!("{{{{{}}}}}", variable.env_variable()), shown);
    }
    resolved
}
