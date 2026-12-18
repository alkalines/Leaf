//! Lifecycle operations on an existing server: rebuild, clone, rescue, lock,
//! hostname, root password, notes, tags, advanced configuration, resize, plan
//! upgrade, and migration.
//!
//! The domain entity enforces the transition table and value rules; this
//! service resolves the actor, records the intent, enqueues durable work, and
//! calls the node gateway for operations that must happen synchronously.

use domain_access::ServerPermission;
use domain_nodes::gateway::{CloneSpec, MigrateDiskSpec};
use domain_servers::job::Job;
use domain_servers::{
    AdvancedConfig, CdRomSlot, PowerAction, Server, ServerKind, ServerSpec, ServerStatus,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId};

use crate::service::{Actor, ServerService};

impl ServerService {
    /// Rebuild a server from an OS template.
    ///
    /// The server enters `rebuilding`; the worker reinstalls it and returns it
    /// to running or error. Each accepted rebuild counts as one reinstall.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for a server the actor may not see,
    /// [`DomainError::Conflict`] when the rebuild is refused (locked, busy, in
    /// rescue, or past the reinstall limit), and [`DomainError::Validation`]
    /// when the template, hostname, or password is invalid.
    pub async fn rebuild(
        &self,
        actor: Actor,
        id: ServerId,
        template: String,
        root_password: String,
        hostname: Option<String>,
    ) -> Result<Server, DomainError> {
        if template.trim().is_empty() {
            return Err(DomainError::validation("template", "blank"));
        }
        domain_servers::validate_rebuild_password(&root_password)?;
        let is_admin = actor.is_admin;
        let mut server = self.get(actor.clone(), id).await?;
        actor.require_server_permission(ServerPermission::SettingsReinstall)?;
        self.ensure_operable(&server).await?;
        self.plan_feature(&server, |features| features.rebuild)
            .await?;
        if let Some(hostname) = hostname.clone() {
            server.set_hostname(hostname)?;
        }
        server.begin_reinstall(is_admin)?;
        self.servers.update(&server).await?;
        let subject = domain_operations::TaskSubject::Server(id);
        crate::tasks::queue(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            domain_operations::TaskType::Rebuild,
            subject,
            Some(actor.user_id),
        )
        .await?;
        if let Err(error) = self
            .jobs
            .enqueue(Job::Rebuild {
                server_id: id,
                template: template.clone(),
                root_password,
                hostname: hostname.clone(),
            })
            .await
        {
            let _ = crate::tasks::finish(
                self.tasks.as_ref(),
                self.clock.as_ref(),
                domain_operations::TaskType::Rebuild,
                subject,
                Err(error.to_string()),
            )
            .await;
            return Err(error);
        }
        self.record_activity(
            &actor,
            "server:rebuild",
            id,
            serde_json::json!({ "template": &template, "hostname": &hostname }),
        )
        .await?;
        self.audit(
            "reinstall server",
            &id.to_string(),
            serde_json::json!({ "template": template, "hostname": hostname }),
            true,
        )
        .await?;
        Ok(server)
    }

    /// Reinstall a game server by rerunning its egg's install script.
    ///
    /// The server enters `installing`; the worker reruns the install script
    /// and returns the server to its prior state or `reinstall_failed`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for a server the actor may not see,
    /// [`DomainError::Validation`] when the server is not a game server, and
    /// [`DomainError::Conflict`] when the reinstall is refused (locked, busy,
    /// in rescue, or past the reinstall limit).
    pub async fn reinstall(&self, actor: Actor, id: ServerId) -> Result<Server, DomainError> {
        let is_admin = actor.is_admin;
        let mut server = self.get(actor.clone(), id).await?;
        actor.require_server_permission(ServerPermission::SettingsReinstall)?;
        if server.kind() != ServerKind::Game {
            return Err(DomainError::validation(
                "kind",
                "reinstall applies to game servers",
            ));
        }
        server.begin_reinstall(is_admin)?;
        self.servers.update(&server).await?;
        let subject = domain_operations::TaskSubject::Server(id);
        crate::tasks::queue(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            domain_operations::TaskType::Rebuild,
            subject,
            Some(actor.user_id),
        )
        .await?;
        if let Err(error) = self
            .jobs
            .enqueue(Job::Rebuild {
                server_id: id,
                template: String::new(),
                root_password: String::new(),
                hostname: None,
            })
            .await
        {
            let _ = crate::tasks::finish(
                self.tasks.as_ref(),
                self.clock.as_ref(),
                domain_operations::TaskType::Rebuild,
                subject,
                Err(error.to_string()),
            )
            .await;
            return Err(error);
        }
        self.record_activity(&actor, "server:reinstall", id, serde_json::json!({}))
            .await?;
        self.audit(
            "reinstall server",
            &id.to_string(),
            serde_json::json!({}),
            true,
        )
        .await?;
        Ok(server)
    }

    /// Clone a server into a new one.
    ///
    /// The source enters `cloning` while the node copies it. On success the
    /// clone is stored in `provisioning` and returned; on failure the source
    /// returns to its prior state and the node's error is returned.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for a server the actor may not see,
    /// [`DomainError::Conflict`] when the server is locked, in rescue, or
    /// cannot be cloned in its current state, and [`DomainError::Validation`]
    /// when the name is blank.
    pub async fn clone(
        &self,
        actor: Actor,
        id: ServerId,
        name: String,
        include_disks: bool,
        target_node: Option<NodeId>,
    ) -> Result<Server, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        let target_node_name = match target_node {
            Some(node) => Some(self.node_name(node).await?),
            None => None,
        };
        let mut server = self.get(actor.clone(), id).await?;
        actor.require_full_access()?;
        self.ensure_operable(&server).await?;
        self.ensure_clone_name_free(target_node.unwrap_or(server.node_id()), &name)
            .await?;
        let live = server.status() == ServerStatus::Running;
        server.begin_clone()?;
        let provider_id = server
            .provider_id()
            .ok_or_else(|| DomainError::conflict("the server has no provider id"))?
            .to_owned();
        let source_node = server.node_id();
        self.servers.update(&server).await?;

        let subject = domain_operations::TaskSubject::Server(id);
        let clone_task = domain_operations::TaskType::Clone;
        self.queue_task(clone_task, subject, Some(actor.user_id))
            .await?;
        self.start_task(clone_task, subject, Some(actor.user_id))
            .await?;
        self.report_task(clone_task, subject, 10).await?;

        let spec = CloneSpec {
            name: name.clone(),
            snapshot: live,
            include_disks,
            target_node: target_node_name,
        };
        let gateway = self.gateway();
        let parity: &dyn domain_nodes::NodeGatewayParity = gateway.as_ref();
        let cloned_provider = match parity.clone(source_node, &provider_id, &spec).await {
            Ok(provider_id) => provider_id,
            Err(error) => {
                let _ = server.complete_operation();
                self.servers.update(&server).await?;
                let _ = self
                    .finish_task(clone_task, subject, Err(error.to_string()))
                    .await;
                return Err(error);
            }
        };

        server.complete_operation()?;
        self.servers.update(&server).await?;

        let mut clone = Server::new(
            ServerId::new(),
            server.owner(),
            target_node.unwrap_or(source_node),
            name,
            server.kind(),
            server.spec().clone(),
        )?;
        clone.set_provider_id(Some(cloned_provider));
        if live {
            // The node cloned a running instance, so the copy is running too.
            clone.mark_running()?;
        }
        if let Err(error) = self.servers.create(&clone).await {
            let _ = self
                .finish_task(clone_task, subject, Err(error.to_string()))
                .await;
            return Err(error);
        }
        if !live {
            // The copy already exists on the node; starting it is the rest of
            // the provisioning flow. A second create would duplicate it.
            self.jobs
                .enqueue(Job::Power {
                    server_id: clone.id(),
                    action: PowerAction::Start,
                })
                .await?;
        }
        self.record_clone_completion(&actor, id, &clone, include_disks)
            .await?;
        Ok(clone)
    }

    /// Record the clone activity and close the clone task.
    async fn record_clone_completion(
        &self,
        actor: &Actor,
        source: ServerId,
        clone: &Server,
        include_disks: bool,
    ) -> Result<(), DomainError> {
        self.activity
            .record(
                app_operations::ActivityDraft::new(
                    "server:clone",
                    vec![
                        domain_operations::ActivitySubject::server(source),
                        domain_operations::ActivitySubject::server(clone.id()),
                    ],
                )
                .with_actor(actor.user_id)
                .with_optional_access_token(actor.access_token)
                .with_properties(serde_json::json!({
                    "clone": clone.id().to_string(),
                    "name": clone.name(),
                    "include_disks": include_disks,
                })),
            )
            .await?;
        self.finish_task(
            domain_operations::TaskType::Clone,
            domain_operations::TaskSubject::Server(source),
            Ok(serde_json::json!({ "clone": clone.id().to_string() })),
        )
        .await
    }

    /// The name of a node the caller targets, or a not-found error.
    async fn node_name(&self, node: NodeId) -> Result<String, DomainError> {
        Ok(self
            .nodes
            .find_by_id(node)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?
            .name()
            .to_owned())
    }

    /// Refuse a clone name that another live server already uses on a node.
    async fn ensure_clone_name_free(&self, node: NodeId, name: &str) -> Result<(), DomainError> {
        if self
            .servers
            .list_by_node(node)
            .await?
            .iter()
            .any(|existing| existing.name() == name && existing.status() != ServerStatus::Deleting)
        {
            return Err(DomainError::conflict(
                "a server with this name already exists on the node",
            ));
        }
        Ok(())
    }

    /// Enable rescue mode.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for a server the actor may not see,
    /// [`DomainError::Validation`] for a blank password, and
    /// [`DomainError::Conflict`] when the server is locked or already rescuing.
    pub async fn enable_rescue(
        &self,
        actor: Actor,
        id: ServerId,
        password: String,
    ) -> Result<Server, DomainError> {
        let mut server = self.get(actor.clone(), id).await?;
        self.ensure_operable(&server).await?;
        self.plan_feature(&server, |features| features.rescue)
            .await?;
        server.enable_rescue(password.clone())?;
        let node_id = server.node_id();
        let provider_id = server
            .provider_id()
            .ok_or_else(|| DomainError::conflict("the server has no provider id"))?
            .to_owned();
        self.servers.update(&server).await?;
        let subject = domain_operations::TaskSubject::Server(id);
        crate::tasks::queue(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            domain_operations::TaskType::Rescue,
            subject,
            Some(actor.user_id),
        )
        .await?;
        crate::tasks::start(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            domain_operations::TaskType::Rescue,
            subject,
            Some(actor.user_id),
        )
        .await?;
        crate::tasks::report_progress(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            domain_operations::TaskType::Rescue,
            subject,
            10,
        )
        .await?;
        if let Err(error) = self
            .gateway()
            .rescue(node_id, &provider_id, &password)
            .await
        {
            let _ = server.disable_rescue();
            self.servers.update(&server).await?;
            let _ = crate::tasks::finish(
                self.tasks.as_ref(),
                self.clock.as_ref(),
                domain_operations::TaskType::Rescue,
                subject,
                Err(error.to_string()),
            )
            .await;
            return Err(error);
        }
        crate::tasks::finish(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            domain_operations::TaskType::Rescue,
            subject,
            Ok(serde_json::json!({ "rescue": true })),
        )
        .await?;
        self.record_activity(&actor, "server:rescue.enable", id, serde_json::json!({}))
            .await?;
        Ok(server)
    }

    /// Disable rescue mode.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for a server the actor may not see and
    /// [`DomainError::Conflict`] when rescue is not enabled.
    pub async fn disable_rescue(&self, actor: Actor, id: ServerId) -> Result<Server, DomainError> {
        let mut server = self.get(actor.clone(), id).await?;
        actor.require_full_access()?;
        self.ensure_operable(&server).await?;
        server.disable_rescue()?;
        let node_id = server.node_id();
        let provider_id = server
            .provider_id()
            .ok_or_else(|| DomainError::conflict("the server has no provider id"))?
            .to_owned();
        self.servers.update(&server).await?;
        let subject = domain_operations::TaskSubject::Server(id);
        crate::tasks::queue(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            domain_operations::TaskType::Rescue,
            subject,
            Some(actor.user_id),
        )
        .await?;
        crate::tasks::start(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            domain_operations::TaskType::Rescue,
            subject,
            Some(actor.user_id),
        )
        .await?;
        if let Err(error) = self.gateway().disable_rescue(node_id, &provider_id).await {
            let _ = crate::tasks::finish(
                self.tasks.as_ref(),
                self.clock.as_ref(),
                domain_operations::TaskType::Rescue,
                subject,
                Err(error.to_string()),
            )
            .await;
            return Err(error);
        }
        crate::tasks::finish(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            domain_operations::TaskType::Rescue,
            subject,
            Ok(serde_json::json!({ "rescue": false })),
        )
        .await?;
        self.record_activity(&actor, "server:rescue.disable", id, serde_json::json!({}))
            .await?;
        Ok(server)
    }

    /// Lock or unlock a server. Only an administrator may lock.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a non-administrator and
    /// [`DomainError::NotFound`] for an invisible server.
    pub async fn set_lock(
        &self,
        actor: Actor,
        id: ServerId,
        locked: bool,
    ) -> Result<Server, DomainError> {
        if !actor.is_admin {
            return Err(DomainError::Forbidden);
        }
        let mut server = self.get(actor.clone(), id).await?;
        if locked {
            server.lock();
        } else {
            server.unlock();
        }
        self.servers.update(&server).await?;
        let event = if locked {
            "server:lock"
        } else {
            "server:unlock"
        };
        self.record_activity(&actor, event, id, serde_json::json!({ "locked": locked }))
            .await?;
        Ok(server)
    }

    /// Change the server's hostname.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server,
    /// [`DomainError::Conflict`] when the server is locked, and
    /// [`DomainError::Validation`] for an invalid hostname.
    pub async fn set_hostname(
        &self,
        actor: Actor,
        id: ServerId,
        hostname: String,
    ) -> Result<Server, DomainError> {
        let mut server = self.get(actor.clone(), id).await?;
        actor.require_full_access()?;
        self.ensure_operable(&server).await?;
        if server.is_locked() {
            return Err(DomainError::conflict("the server is locked"));
        }
        server.set_hostname(hostname.clone())?;
        let node_id = server.node_id();
        let provider_id = server.provider_id().map(str::to_owned);
        self.servers.update(&server).await?;
        if let Some(provider_id) = provider_id {
            self.gateway()
                .set_hostname(node_id, &provider_id, &hostname)
                .await?;
        }
        self.record_activity(
            &actor,
            "server:hostname.update",
            id,
            serde_json::json!({ "hostname": server.hostname() }),
        )
        .await?;
        Ok(server)
    }

    /// Change the server's root password.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server,
    /// [`DomainError::Conflict`] when the server is locked or not running, and
    /// [`DomainError::Validation`] for a blank password.
    pub async fn set_root_password(
        &self,
        actor: Actor,
        id: ServerId,
        password: String,
    ) -> Result<Server, DomainError> {
        let server = self.get(actor.clone(), id).await?;
        actor.require_full_access()?;
        self.ensure_operable(&server).await?;
        let mut probe = server.clone();
        probe.change_root_password(&password)?;
        let node_id = server.node_id();
        let provider_id = server.provider_id().map(str::to_owned);
        if let Some(provider_id) = provider_id {
            self.gateway()
                .set_root_password(node_id, &provider_id, &password)
                .await?;
        }
        self.record_activity(
            &actor,
            "server:root_password.update",
            id,
            serde_json::json!({}),
        )
        .await?;
        Ok(server)
    }

    /// Set notes and tags on a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server and
    /// [`DomainError::Validation`] for a blank tag.
    pub async fn set_notes_and_tags(
        &self,
        actor: Actor,
        id: ServerId,
        notes: Option<String>,
        tags: Option<Vec<String>>,
    ) -> Result<Server, DomainError> {
        let mut server = self.get(actor.clone(), id).await?;
        actor.require_full_access()?;
        if let Some(notes) = notes {
            server.set_notes(notes);
        }
        if let Some(tags) = tags {
            server.set_tags(tags)?;
        }
        self.servers.update(&server).await?;
        self.record_activity(
            &actor,
            "server:notes.update",
            id,
            serde_json::json!({
                "notes": server.notes(),
                "tags": server.tags(),
            }),
        )
        .await?;
        Ok(server)
    }

    /// Replace the server's advanced VM configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server and
    /// [`DomainError::Forbidden`] for a non-administrator.
    pub async fn set_advanced(
        &self,
        actor: Actor,
        id: ServerId,
        advanced: AdvancedConfig,
    ) -> Result<Server, DomainError> {
        if !actor.is_admin {
            return Err(DomainError::Forbidden);
        }
        let mut server = self.get(actor.clone(), id).await?;
        actor.require_full_access()?;
        server.set_advanced(advanced);
        self.servers.update(&server).await?;
        self.record_activity(
            &actor,
            "server:advanced.update",
            id,
            serde_json::json!({
                "advanced": serde_json::to_value(server.advanced())
                    .unwrap_or(serde_json::Value::Null),
            }),
        )
        .await?;
        Ok(server)
    }

    /// Configure or clear the server's self-shutdown time.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server and
    /// [`DomainError::Conflict`] when the server is locked.
    pub async fn set_self_shutdown(
        &self,
        actor: Actor,
        id: ServerId,
        at: Option<domain_servers::SelfShutdown>,
    ) -> Result<Server, DomainError> {
        let mut server = self.get(actor.clone(), id).await?;
        actor.require_full_access()?;
        if at.is_some() {
            self.plan_feature(&server, |features| features.self_shutdown)
                .await?;
        }
        server.set_self_shutdown(at)?;
        self.servers.update(&server).await?;
        self.record_activity(
            &actor,
            "server:self_shutdown.update",
            id,
            serde_json::json!({ "at": server.self_shutdown() }),
        )
        .await?;
        Ok(server)
    }

    /// Resize a server's CPU, memory, and disk.
    ///
    /// The server enters `resizing`; the worker applies the change and returns
    /// it to its prior state.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server,
    /// [`DomainError::Conflict`] when the server is locked, in rescue, busy, or
    /// would scale down while running, and [`DomainError::Validation`] for a
    /// non-positive or shrinking value.
    pub async fn resize(
        &self,
        actor: Actor,
        id: ServerId,
        spec: ServerSpec,
    ) -> Result<Server, DomainError> {
        let mut server = self.get(actor.clone(), id).await?;
        actor.require_full_access()?;
        self.ensure_operable(&server).await?;
        let mut probe = server.clone();
        probe.begin_resize()?;
        probe.complete_resize(spec.clone())?;

        server.begin_resize()?;
        self.servers.update(&server).await?;
        let subject = domain_operations::TaskSubject::Server(id);
        crate::tasks::queue(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            domain_operations::TaskType::Resize,
            subject,
            Some(actor.user_id),
        )
        .await?;
        self.record_activity(
            &actor,
            "server:resize",
            id,
            serde_json::json!({
                "cores": spec.cores(),
                "memory_mb": spec.memory_mb(),
                "disk_gb": spec.disk_gb(),
            }),
        )
        .await?;
        if let Err(error) = self
            .jobs
            .enqueue(Job::Resize {
                server_id: id,
                spec,
            })
            .await
        {
            let _ = crate::tasks::finish(
                self.tasks.as_ref(),
                self.clock.as_ref(),
                domain_operations::TaskType::Resize,
                subject,
                Err(error.to_string()),
            )
            .await;
            return Err(error);
        }
        Ok(server)
    }

    /// Move a server to another plan.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server and
    /// [`DomainError::Conflict`] when the plan downgrades a running server.
    pub async fn upgrade_plan(
        &self,
        actor: Actor,
        id: ServerId,
        plan_id: uuid::Uuid,
        spec: ServerSpec,
    ) -> Result<Server, DomainError> {
        let mut server = self.get(actor.clone(), id).await?;
        actor.require_full_access()?;
        let properties = serde_json::json!({
            "plan": plan_id.to_string(),
            "cores": spec.cores(),
            "memory_mb": spec.memory_mb(),
            "disk_gb": spec.disk_gb(),
        });
        server.upgrade_plan(plan_id, spec)?;
        self.servers.update(&server).await?;
        self.record_activity(&actor, "server:plan.update", id, properties)
            .await?;
        Ok(server)
    }

    /// Migrate a server to another node.
    ///
    /// The server enters `migrating`; the worker moves the instance and leaves
    /// the record naming the destination or on its original node with the
    /// failure recorded.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server,
    /// [`DomainError::Forbidden`] for a non-administrator,
    /// [`DomainError::Validation`] for a destination equal to the current node,
    /// and [`DomainError::Conflict`] when the server is locked or in rescue.
    pub async fn migrate(
        &self,
        actor: Actor,
        id: ServerId,
        target_node: NodeId,
        live: bool,
    ) -> Result<Server, DomainError> {
        if !actor.is_admin {
            return Err(DomainError::Forbidden);
        }
        let mut server = self.get(actor.clone(), id).await?;
        self.ensure_operable(&server).await?;
        server.begin_migrate(target_node)?;
        let destination = self
            .nodes
            .find_by_id(target_node)
            .await?
            .ok_or_else(|| DomainError::not_found("node"))?;
        if !destination.serves_kind(server.kind().as_str()) {
            return Err(DomainError::validation(
                "target_node",
                "the destination node does not serve this virtualization kind",
            ));
        }
        if live && server.kind() == domain_servers::ServerKind::Game {
            return Err(DomainError::validation(
                "live",
                "live migration is not supported for game servers",
            ));
        }
        if self
            .passthrough
            .list()
            .await?
            .iter()
            .any(|device| device.assigned_to() == Some(server.id()))
        {
            return Err(DomainError::conflict(
                "a server with passthrough devices attached cannot migrate",
            ));
        }
        self.admit_migration_capacity(&server, &destination).await?;
        let subject = domain_operations::TaskSubject::Server(id);
        crate::tasks::queue(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            domain_operations::TaskType::Migrate,
            subject,
            Some(actor.user_id),
        )
        .await?;
        if let Err(error) = self
            .jobs
            .enqueue(Job::Migrate {
                server_id: id,
                live,
            })
            .await
        {
            let reason = error.to_string();
            server.fail_migrate(reason.clone());
            self.servers.update(&server).await?;
            let _ = crate::tasks::finish(
                self.tasks.as_ref(),
                self.clock.as_ref(),
                domain_operations::TaskType::Migrate,
                subject,
                Err(reason.clone()),
            )
            .await;
            let _ = self
                .audit(
                    "migrate server failed",
                    &id.to_string(),
                    serde_json::json!({
                        "target": target_node.to_string(),
                        "live": live,
                        "error": reason,
                    }),
                    false,
                )
                .await;
            return Err(error);
        }
        self.audit(
            "migrate server started",
            &id.to_string(),
            serde_json::json!({ "target": target_node.to_string(), "live": live }),
            true,
        )
        .await?;
        self.record_activity(
            &actor,
            "server:migrate",
            id,
            serde_json::json!({ "target_node": target_node.to_string(), "live": live }),
        )
        .await?;
        Ok(server)
    }

    /// Check and reserve the destination's RAM and disk for a migration.
    ///
    /// Admission runs under the destination's gate so overlapping requests see
    /// each other's reservations, and from one snapshot so a migration
    /// completing mid-read cannot slip between the queries.
    async fn admit_migration_capacity(
        &self,
        server: &Server,
        destination: &domain_nodes::Node,
    ) -> Result<(), DomainError> {
        let target_node = destination.id();
        let gate = self.migration_gate(target_node);
        let admission = gate.lock().await;
        let residents: Vec<_> = self
            .servers
            .list()
            .await?
            .into_iter()
            .filter(|resident| {
                resident.node_id() == target_node || resident.pending_node() == Some(target_node)
            })
            .collect();
        let memory_used: u64 = residents
            .iter()
            .filter(|resident| resident.id() != server.id())
            .map(|resident| resident.spec().memory_mb())
            .sum();
        if destination.memory_total_mb() > 0
            && memory_used.saturating_add(server.spec().memory_mb()) > destination.memory_total_mb()
        {
            return Err(DomainError::conflict(
                "the destination node lacks enough free memory",
            ));
        }
        let disk_used: u64 = residents
            .iter()
            .filter(|resident| resident.id() != server.id())
            .map(|resident| resident.spec().disk_gb())
            .sum();
        if destination.disk_total_gb() > 0
            && disk_used.saturating_add(server.spec().disk_gb()) > destination.disk_total_gb()
        {
            return Err(DomainError::conflict(
                "the destination node lacks enough storage",
            ));
        }
        self.servers.update(server).await?;
        drop(admission);
        Ok(())
    }

    /// Migrate a server's disk to another storage pool.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server,
    /// [`DomainError::Forbidden`] for a non-administrator, and
    /// [`DomainError::Validation`] for an unchanged pool.
    pub async fn migrate_disk(
        &self,
        actor: Actor,
        id: ServerId,
        from_pool: String,
        to_pool: String,
        format: Option<String>,
    ) -> Result<Server, DomainError> {
        if !actor.is_admin {
            return Err(DomainError::Forbidden);
        }
        if from_pool == to_pool {
            return Err(DomainError::validation(
                "to_pool",
                "destination equals the source pool",
            ));
        }
        let server = self.get(actor.clone(), id).await?;
        self.ensure_operable(&server).await?;
        if server.is_locked() {
            return Err(DomainError::conflict("the server is locked"));
        }
        let node_id = server.node_id();
        let provider_id = server
            .provider_id()
            .ok_or_else(|| DomainError::conflict("the server has no provider id"))?
            .to_owned();
        let spec = MigrateDiskSpec {
            from_pool,
            to_pool,
            format,
        };
        let subject = domain_operations::TaskSubject::Server(id);
        crate::tasks::queue(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            domain_operations::TaskType::Migrate,
            subject,
            Some(actor.user_id),
        )
        .await?;
        crate::tasks::start(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            domain_operations::TaskType::Migrate,
            subject,
            Some(actor.user_id),
        )
        .await?;
        if let Err(error) = self
            .gateway()
            .migrate_disk(node_id, &provider_id, &spec)
            .await
        {
            let _ = crate::tasks::finish(
                self.tasks.as_ref(),
                self.clock.as_ref(),
                domain_operations::TaskType::Migrate,
                subject,
                Err(error.to_string()),
            )
            .await;
            return Err(error);
        }
        crate::tasks::finish(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            domain_operations::TaskType::Migrate,
            subject,
            Ok(serde_json::json!({
                "from_pool": &spec.from_pool,
                "to_pool": &spec.to_pool,
            })),
        )
        .await?;
        self.record_activity(
            &actor,
            "server:disk.migrate",
            id,
            serde_json::json!({
                "from_pool": &spec.from_pool,
                "to_pool": &spec.to_pool,
                "format": &spec.format,
            }),
        )
        .await?;
        Ok(server)
    }

    /// Suspend a server as an administrator: stop it and mark it suspended.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server and
    /// [`DomainError::Forbidden`] for a non-administrator.
    pub async fn suspend(&self, actor: Actor, id: ServerId) -> Result<Server, DomainError> {
        if !actor.is_admin {
            return Err(DomainError::Forbidden);
        }
        let mut server = self.get(actor.clone(), id).await?;
        actor.require_full_access()?;
        if server.is_suspended() {
            return Ok(server);
        }
        if server.status() == ServerStatus::Migrating || server.pending_node().is_some() {
            return Err(DomainError::conflict(
                "a server in transfer cannot be suspended",
            ));
        }
        server.suspend()?;
        self.servers.update(&server).await?;
        if let (Some(provider_id), node_id) =
            (server.provider_id().map(str::to_owned), server.node_id())
        {
            self.gateway()
                .power_instance(
                    node_id,
                    &provider_id,
                    domain_nodes::gateway::PowerAction::Stop,
                )
                .await?;
            self.gateway()
                .set_suspended(node_id, &provider_id, true)
                .await?;
        }
        self.record_activity(&actor, "server:suspend", id, serde_json::json!({}))
            .await?;
        self.send_server_template(&server, domain_platform::EmailTemplateKind::ServerSuspended)
            .await;
        Ok(server)
    }

    /// Clear a server's suspension.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server.
    pub async fn unsuspend(&self, actor: Actor, id: ServerId) -> Result<Server, DomainError> {
        let mut server = self.get(actor.clone(), id).await?;
        actor.require_full_access()?;
        if !server.is_suspended() {
            return Ok(server);
        }
        if server.status() == ServerStatus::Migrating || server.pending_node().is_some() {
            return Err(DomainError::conflict(
                "a server in transfer cannot be unsuspended",
            ));
        }
        server.unsuspend();
        self.servers.update(&server).await?;
        if let (Some(provider_id), node_id) =
            (server.provider_id().map(str::to_owned), server.node_id())
        {
            self.gateway()
                .set_suspended(node_id, &provider_id, false)
                .await?;
        }
        self.record_activity(&actor, "server:unsuspend", id, serde_json::json!({}))
            .await?;
        self.send_server_template(
            &server,
            domain_platform::EmailTemplateKind::ServerUnsuspended,
        )
        .await;
        Ok(server)
    }

    /// Create a template from a stopped server's disks.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server and
    /// [`DomainError::Conflict`] when the server is not stopped.
    pub async fn as_template_source(
        &self,
        actor: Actor,
        id: ServerId,
    ) -> Result<Server, DomainError> {
        let server = self.get(actor.clone(), id).await?;
        actor.require_full_access()?;
        if server.status() != ServerStatus::Stopped {
            return Err(DomainError::conflict(
                "a template can only be created from a stopped server",
            ));
        }
        Ok(server)
    }

    /// Create a template from a stopped server's disks, recording the node's
    /// work as a task.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a non-administrator,
    /// [`DomainError::NotFound`] for an invisible server,
    /// [`DomainError::Conflict`] when the server is not stopped or has no
    /// instance on its node, and propagates the node's failure.
    pub async fn create_template_from_server(
        &self,
        actor: Actor,
        id: ServerId,
        name: String,
        description: String,
    ) -> Result<(), DomainError> {
        if !actor.is_admin {
            return Err(DomainError::Forbidden);
        }
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }
        let server = self.as_template_source(actor.clone(), id).await?;
        let provider_id = server
            .provider_id()
            .ok_or_else(|| DomainError::conflict("the server has no provider id"))?
            .to_owned();
        let subject = domain_operations::TaskSubject::Server(id);
        crate::tasks::queue(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            domain_operations::TaskType::TemplateCreate,
            subject,
            Some(actor.user_id),
        )
        .await?;
        crate::tasks::start(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            domain_operations::TaskType::TemplateCreate,
            subject,
            Some(actor.user_id),
        )
        .await?;
        let gateway = self.gateway();
        let parity: &dyn domain_nodes::NodeGatewayParity = gateway.as_ref();
        if let Err(error) = parity
            .create_template(server.node_id(), &provider_id, &name, &description)
            .await
        {
            let _ = crate::tasks::finish(
                self.tasks.as_ref(),
                self.clock.as_ref(),
                domain_operations::TaskType::TemplateCreate,
                subject,
                Err(error.to_string()),
            )
            .await;
            return Err(error);
        }
        crate::tasks::finish(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            domain_operations::TaskType::TemplateCreate,
            subject,
            Ok(serde_json::json!({ "name": name })),
        )
        .await?;
        self.record_activity(
            &actor,
            "server:template.create",
            id,
            serde_json::json!({ "name": name }),
        )
        .await?;
        Ok(())
    }

    /// Attach an ISO to one of the server's CD-ROM slots.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server,
    /// [`DomainError::Conflict`] when the slot already holds another ISO or the
    /// server is busy, and propagates the node's failure.
    pub async fn attach_iso(
        &self,
        actor: Actor,
        id: ServerId,
        iso_id: uuid::Uuid,
        slot: CdRomSlot,
        boot: bool,
    ) -> Result<Server, DomainError> {
        let mut server = self.get(actor.clone(), id).await?;
        actor.require_full_access()?;
        self.ensure_operable(&server).await?;
        self.plan_feature(&server, |features| features.iso).await?;
        let provider_id = server.provider_id().map(str::to_owned);
        let mut advanced = server.advanced().clone();
        advanced.attach_cdrom(slot, iso_id)?;
        if boot {
            let mut order: Vec<domain_servers::BootDevice> = advanced
                .boot_order()
                .iter()
                .copied()
                .filter(|device| *device != domain_servers::BootDevice::CdRom)
                .collect();
            order.insert(0, domain_servers::BootDevice::CdRom);
            advanced.set_boot_order(order)?;
        }
        let subject = domain_operations::TaskSubject::Server(id);
        crate::tasks::queue(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            domain_operations::TaskType::IsoAttach,
            subject,
            Some(actor.user_id),
        )
        .await?;
        crate::tasks::start(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            domain_operations::TaskType::IsoAttach,
            subject,
            Some(actor.user_id),
        )
        .await?;
        if let Some(provider_id) = provider_id {
            let gateway = self.gateway();
            let parity: &dyn domain_nodes::NodeGatewayParity = gateway.as_ref();
            if let Err(error) = parity
                .attach_iso(
                    server.node_id(),
                    &provider_id,
                    &iso_id.to_string(),
                    slot.as_str(),
                    boot,
                )
                .await
            {
                let _ = crate::tasks::finish(
                    self.tasks.as_ref(),
                    self.clock.as_ref(),
                    domain_operations::TaskType::IsoAttach,
                    subject,
                    Err(error.to_string()),
                )
                .await;
                return Err(error);
            }
        }
        crate::tasks::finish(
            self.tasks.as_ref(),
            self.clock.as_ref(),
            domain_operations::TaskType::IsoAttach,
            subject,
            Ok(serde_json::json!({
                "iso": iso_id.to_string(),
                "slot": slot.as_str(),
            })),
        )
        .await?;
        server.set_advanced(advanced);
        self.servers.update(&server).await?;
        self.record_activity(
            &actor,
            "server:iso.attach",
            id,
            serde_json::json!({
                "iso": iso_id.to_string(),
                "slot": slot.as_str(),
                "boot": boot,
            }),
        )
        .await?;
        Ok(server)
    }

    /// Detach the ISO from one of the server's CD-ROM slots.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an invisible server and propagates
    /// the node's failure.
    pub async fn detach_iso(
        &self,
        actor: Actor,
        id: ServerId,
        slot: CdRomSlot,
    ) -> Result<Server, DomainError> {
        let mut server = self.get(actor.clone(), id).await?;
        actor.require_full_access()?;
        self.ensure_operable(&server).await?;
        let provider_id = server.provider_id().map(str::to_owned);
        if let Some(provider_id) = provider_id {
            let gateway = self.gateway();
            let parity: &dyn domain_nodes::NodeGatewayParity = gateway.as_ref();
            parity
                .detach_iso(server.node_id(), &provider_id, slot.as_str())
                .await?;
        }
        server.advanced_mut().detach_cdrom(slot);
        self.servers.update(&server).await?;
        self.record_activity(
            &actor,
            "server:iso.detach",
            id,
            serde_json::json!({ "slot": slot.as_str() }),
        )
        .await?;
        Ok(server)
    }

    /// The kind of an existing server, for callers that build derived records.
    #[must_use]
    pub fn kind_of(server: &Server) -> ServerKind {
        server.kind()
    }
}
