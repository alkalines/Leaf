//! A server instance and its state machine.

use std::collections::{BTreeMap, BTreeSet};

use leaf_kernel::error::DomainError;
use leaf_kernel::id::{EggId, NodeId, ServerId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::advanced::AdvancedConfig;
use crate::bandwidth::{BandwidthLimitGb, BandwidthUsage, SpeedCaps};
use crate::kind::ServerKind;
use crate::limits::{FeatureLimits, ResourceLimits};
use crate::observed::{DriftRecord, ObservedInstanceState};
use crate::owner::ServerOwner;
use crate::shutdown::SelfShutdown;
use crate::spec::ServerSpec;
use crate::status::ServerStatus;

/// A VM, container, or game server owned by a user or an organization and
/// hosted on a node.
///
/// The state moves only through the methods below, which enforce the
/// transition table and return [`DomainError::Conflict`] when a caller asks
/// for a transition the domain does not permit. A rejected transition leaves
/// the record untouched.
///
/// Long-running operations (`rebuild`, `clone`, `rescue`, `resize`, `migrate`,
/// `restore`) move the server into a transient operation state while the node
/// works, remembering the state to return to on success. A failure moves the
/// server to `error` with the reason, except a restore failure, which returns
/// the server to its prior state and records the reason there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is an independent server attribute stored as its own column"
)]
pub struct Server {
    id: ServerId,
    owner: ServerOwner,
    node_id: NodeId,
    name: String,
    kind: ServerKind,
    spec: ServerSpec,
    status: ServerStatus,
    error_reason: Option<String>,
    provider_id: Option<String>,
    extras: BTreeMap<String, String>,
    #[serde(default)]
    hostname: Option<String>,
    #[serde(default)]
    template_id: Option<Uuid>,
    #[serde(default)]
    iso_id: Option<Uuid>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    short_id: String,
    #[serde(default)]
    external_id: Option<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    skip_install_scripts: bool,
    #[serde(default = "default_true")]
    installed: bool,
    #[serde(default)]
    install_time: Option<jiff::Timestamp>,
    #[serde(default)]
    docker_labels: BTreeMap<String, String>,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    tags: BTreeSet<String>,
    #[serde(default)]
    locked: bool,
    #[serde(default)]
    rescue_enabled: bool,
    #[serde(default)]
    rescue_password: Option<String>,
    #[serde(default)]
    suspended: bool,
    #[serde(default)]
    bandwidth_limit: BandwidthLimitGb,
    #[serde(default)]
    bandwidth_usage: BandwidthUsage,
    #[serde(default)]
    speed_caps: SpeedCaps,
    #[serde(default)]
    plan_id: Option<Uuid>,
    #[serde(default)]
    reinstall_limit: u32,
    #[serde(default)]
    reinstall_count: u32,
    #[serde(default)]
    advanced: AdvancedConfig,
    #[serde(default)]
    resource_limits: ResourceLimits,
    #[serde(default)]
    feature_limits: FeatureLimits,
    #[serde(default)]
    self_shutdown: Option<SelfShutdown>,
    #[serde(default)]
    previous_status: Option<ServerStatus>,
    #[serde(default)]
    pending_node: Option<NodeId>,
    #[serde(default)]
    vnc_keymap: String,
    #[serde(default)]
    vnc_password_ciphertext: Option<String>,
    #[serde(default)]
    egg_id: Option<EggId>,
    #[serde(default)]
    startup: Option<String>,
    #[serde(default)]
    egg_variables: BTreeMap<String, String>,
    #[serde(default)]
    observed: Option<ObservedInstanceState>,
    #[serde(default)]
    drift: Option<DriftRecord>,
}

impl Server {
    /// Build a server in [`ServerStatus::Provisioning`].
    ///
    /// Creation is the start of provisioning, so the record never exists in a
    /// state that claims an instance the node does not have yet.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn new(
        id: ServerId,
        owner: ServerOwner,
        node_id: NodeId,
        name: String,
        kind: ServerKind,
        spec: ServerSpec,
    ) -> Result<Self, DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }

        Ok(Self {
            id,
            owner,
            node_id,
            name,
            kind,
            spec,
            status: ServerStatus::Provisioning,
            error_reason: None,
            provider_id: None,
            description: None,
            short_id: short_id_for(id),
            external_id: None,
            icon: None,
            skip_install_scripts: false,
            installed: true,
            install_time: None,
            docker_labels: BTreeMap::new(),
            extras: BTreeMap::new(),
            hostname: None,
            template_id: None,
            iso_id: None,
            notes: String::new(),
            tags: BTreeSet::new(),
            locked: false,
            rescue_enabled: false,
            rescue_password: None,
            suspended: false,
            bandwidth_limit: BandwidthLimitGb::unlimited(),
            bandwidth_usage: BandwidthUsage::zero(),
            speed_caps: SpeedCaps::none(),
            plan_id: None,
            reinstall_limit: 0,
            reinstall_count: 0,
            advanced: AdvancedConfig::default(),
            resource_limits: ResourceLimits::default(),
            feature_limits: FeatureLimits::default(),
            self_shutdown: None,
            previous_status: None,
            pending_node: None,
            vnc_keymap: "en-us".to_owned(),
            vnc_password_ciphertext: None,
            egg_id: None,
            startup: None,
            egg_variables: BTreeMap::new(),
            observed: None,
            drift: None,
        })
    }

    /// The server identifier.
    #[must_use]
    pub fn id(&self) -> ServerId {
        self.id
    }

    /// The user or organization that owns the server.
    #[must_use]
    pub fn owner(&self) -> ServerOwner {
        self.owner
    }

    /// Hand the server to a new owner.
    pub fn transfer_owner(&mut self, owner: ServerOwner) {
        self.owner = owner;
    }

    /// The node that hosts the instance.
    #[must_use]
    pub fn node_id(&self) -> NodeId {
        self.node_id
    }

    /// The operator-facing name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// What kind of instance this is.
    #[must_use]
    pub fn kind(&self) -> ServerKind {
        self.kind
    }

    /// The resources the instance was created with.
    #[must_use]
    pub fn spec(&self) -> &ServerSpec {
        &self.spec
    }

    /// The current state.
    #[must_use]
    pub fn status(&self) -> ServerStatus {
        self.status
    }

    /// Why the last operation failed, while the server is in
    /// [`ServerStatus::Error`] or a failed restore returned it to its prior
    /// state.
    #[must_use]
    pub fn error_reason(&self) -> Option<&str> {
        self.error_reason.as_deref()
    }

    /// The identifier the node's provider gave the instance, once it exists.
    #[must_use]
    pub fn provider_id(&self) -> Option<&str> {
        self.provider_id.as_deref()
    }

    /// Provider-specific extras the instance was created with.
    #[must_use]
    pub fn extras(&self) -> &BTreeMap<String, String> {
        &self.extras
    }

    /// The hostname configured inside the guest OS.
    #[must_use]
    pub fn hostname(&self) -> Option<&str> {
        self.hostname.as_deref()
    }

    /// The template the server was created from.
    #[must_use]
    pub fn template_id(&self) -> Option<Uuid> {
        self.template_id
    }

    /// The ISO the server was created from, when any.
    #[must_use]
    pub fn iso_id(&self) -> Option<Uuid> {
        self.iso_id
    }

    /// Administrator or owner notes attached to the server.
    #[must_use]
    pub fn notes(&self) -> &str {
        &self.notes
    }

    /// The tags attached to the server.
    #[must_use]
    pub fn tags(&self) -> &BTreeSet<String> {
        &self.tags
    }

    /// Whether an administrator locked the server against power and lifecycle
    /// actions.
    #[must_use]
    pub fn is_locked(&self) -> bool {
        self.locked
    }

    /// Whether the server boots the rescue image.
    #[must_use]
    pub fn rescue_enabled(&self) -> bool {
        self.rescue_enabled
    }

    /// The rescue password, when rescue mode was enabled.
    #[must_use]
    pub fn rescue_password(&self) -> Option<&str> {
        self.rescue_password.as_deref()
    }

    /// Whether the server is suspended.
    #[must_use]
    pub fn is_suspended(&self) -> bool {
        self.suspended
    }

    /// The monthly bandwidth allowance.
    #[must_use]
    pub fn bandwidth_limit(&self) -> BandwidthLimitGb {
        self.bandwidth_limit
    }

    /// Bandwidth used this month and whether overuse suspended the network.
    #[must_use]
    pub fn bandwidth_usage(&self) -> BandwidthUsage {
        self.bandwidth_usage
    }

    /// The upload, download, and interface speed caps.
    #[must_use]
    pub fn speed_caps(&self) -> SpeedCaps {
        self.speed_caps
    }

    /// The operator-facing description, when set.
    #[must_use]
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    /// Replace the description.
    pub fn set_description(&mut self, description: Option<String>) {
        self.description = description;
    }

    /// The eight-character short identifier.
    #[must_use]
    pub fn short_id(&self) -> &str {
        &self.short_id
    }
    /// The external identifier, when set.
    #[must_use]
    pub fn external_id(&self) -> Option<&str> {
        self.external_id.as_deref()
    }
    /// The server icon, when set.
    #[must_use]
    pub fn icon(&self) -> Option<&str> {
        self.icon.as_deref()
    }
    /// Whether the egg install script is skipped.
    #[must_use]
    pub fn skip_install_scripts(&self) -> bool {
        self.skip_install_scripts
    }
    /// Whether the server is marked installed.
    #[must_use]
    pub fn is_installed(&self) -> bool {
        self.installed
    }
    /// When the server was marked installed.
    #[must_use]
    pub fn install_time(&self) -> Option<jiff::Timestamp> {
        self.install_time
    }
    /// The Docker labels attached to the instance.
    #[must_use]
    pub fn docker_labels(&self) -> &BTreeMap<String, String> {
        &self.docker_labels
    }
    /// Set the short identifier.
    pub fn set_short_id(&mut self, short_id: String) {
        self.short_id = short_id;
    }
    /// Set the external identifier.
    pub fn set_external_id(&mut self, external_id: Option<String>) {
        self.external_id = external_id;
    }
    /// Set or clear the icon.
    pub fn set_icon(&mut self, icon: Option<String>) {
        self.icon = icon;
    }
    /// Set whether install scripts are skipped.
    pub fn set_skip_install_scripts(&mut self, skip: bool) {
        self.skip_install_scripts = skip;
    }
    /// Mark the server installed or uninstalled at `at`.
    pub fn set_installed(&mut self, installed: bool, at: jiff::Timestamp) {
        self.installed = installed;
        self.install_time = installed.then_some(at);
    }
    /// Replace the Docker labels.
    pub fn set_docker_labels(&mut self, labels: BTreeMap<String, String>) {
        self.docker_labels = labels;
    }

    /// Replace the Docker image.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the image is blank.
    pub fn set_image(&mut self, image: impl Into<String>) -> Result<(), DomainError> {
        self.spec.set_image(image)
    }

    /// The egg this server was created from, when any.
    #[must_use]
    pub fn egg_id(&self) -> Option<EggId> {
        self.egg_id
    }

    /// Record the egg the server uses.
    pub fn set_egg_id(&mut self, egg_id: Option<EggId>) {
        self.egg_id = egg_id;
    }

    /// The selected startup command, when any.
    #[must_use]
    pub fn startup(&self) -> Option<&str> {
        self.startup.as_deref()
    }

    /// Replace the selected startup command.
    pub fn set_startup(&mut self, startup: Option<String>) {
        self.startup = startup;
    }

    /// The stored values of the egg's variables, keyed by environment name.
    #[must_use]
    pub fn egg_variables(&self) -> &BTreeMap<String, String> {
        &self.egg_variables
    }

    /// The stored value of one variable, when the server has one.
    #[must_use]
    pub fn variable_value(&self, env_variable: &str) -> Option<&str> {
        self.egg_variables.get(env_variable).map(String::as_str)
    }

    /// Replace the stored values of the egg's variables.
    pub fn set_egg_variables(&mut self, values: BTreeMap<String, String>) {
        self.egg_variables = values;
    }

    /// Store one variable value.
    pub fn set_variable(&mut self, env_variable: impl Into<String>, value: impl Into<String>) {
        self.egg_variables.insert(env_variable.into(), value.into());
    }

    /// The resource limits applied to the instance.
    #[must_use]
    pub fn resource_limits(&self) -> &ResourceLimits {
        &self.resource_limits
    }

    /// The feature quotas the server carries.
    #[must_use]
    pub fn feature_limits(&self) -> FeatureLimits {
        self.feature_limits
    }

    /// Replace the resource limits.
    pub fn set_resource_limits(&mut self, limits: ResourceLimits) {
        self.resource_limits = limits;
    }

    /// Replace the feature quotas.
    pub fn set_feature_limits(&mut self, limits: FeatureLimits) {
        self.feature_limits = limits;
    }

    /// The plan the server references, when any.
    #[must_use]
    pub fn plan_id(&self) -> Option<Uuid> {
        self.plan_id
    }

    /// The OS reinstall limit; zero means unlimited.
    #[must_use]
    pub fn reinstall_limit(&self) -> u32 {
        self.reinstall_limit
    }

    /// How many times the server was reinstalled.
    #[must_use]
    pub fn reinstall_count(&self) -> u32 {
        self.reinstall_count
    }

    /// The advanced VM configuration.
    #[must_use]
    pub fn advanced(&self) -> &AdvancedConfig {
        &self.advanced
    }

    /// The configured self-shutdown time, when any.
    #[must_use]
    pub fn self_shutdown(&self) -> Option<SelfShutdown> {
        self.self_shutdown
    }

    /// Record the identifier the provider assigned.
    pub fn set_provider_id(&mut self, provider_id: Option<String>) {
        self.provider_id = provider_id;
    }

    /// The latest observation of this server's instance on its node, when one
    /// has been recorded.
    ///
    /// The observation is separate from [`Server::status`] and never changes
    /// it by itself.
    #[must_use]
    pub fn observed_instance(&self) -> Option<&ObservedInstanceState> {
        self.observed.as_ref()
    }

    /// Record the node's latest observation of this server's instance.
    ///
    /// The server's own status is untouched; reconciliation decides separately
    /// whether any business transition is permitted.
    pub fn record_observed_instance(&mut self, observed: ObservedInstanceState) {
        self.observed = Some(observed);
    }

    /// Record that the node reported the server's provider instance absent.
    pub fn mark_missing(&mut self, observed_at: jiff::Timestamp) {
        match &mut self.observed {
            Some(observed) => observed.mark_missing(observed_at),
            None => self.observed = Some(ObservedInstanceState::missing(observed_at)),
        }
    }

    /// Whether the node reported the server's provider instance absent.
    #[must_use]
    pub fn is_missing(&self) -> bool {
        self.observed
            .as_ref()
            .is_some_and(ObservedInstanceState::is_missing)
    }

    /// The recorded drift between the panel's desired power state and the
    /// node's observation, when one exists.
    #[must_use]
    pub fn drift(&self) -> Option<&DriftRecord> {
        self.drift.as_ref()
    }

    /// Record or replace the current drift.
    pub fn record_drift(&mut self, drift: DriftRecord) {
        self.drift = Some(drift);
    }

    /// Clear the recorded drift once the node agrees with the desired state.
    pub fn clear_drift(&mut self) {
        self.drift = None;
    }

    /// Rehydrate the stored observation and drift, used when loading a row.
    pub fn restore_observed(
        &mut self,
        observed: Option<ObservedInstanceState>,
        drift: Option<DriftRecord>,
    ) {
        self.observed = observed;
        self.drift = drift;
    }

    /// Replace the provider-specific extras.
    pub fn set_extras(&mut self, extras: BTreeMap<String, String>) {
        self.extras = extras;
    }

    /// Record the template the server was created from.
    pub fn set_template_id(&mut self, template_id: Option<Uuid>) {
        self.template_id = template_id;
    }

    /// Record the ISO the server was created from.
    pub fn set_iso_id(&mut self, iso_id: Option<Uuid>) {
        self.iso_id = iso_id;
    }

    /// Replace the notes.
    pub fn set_notes(&mut self, notes: String) {
        self.notes = notes;
    }

    /// Replace the tag set, trimming entries and rejecting blank ones.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when a tag is blank.
    pub fn set_tags(&mut self, tags: impl IntoIterator<Item = String>) -> Result<(), DomainError> {
        let mut normalized = BTreeSet::new();
        for tag in tags {
            let trimmed = tag.trim();
            if trimmed.is_empty() {
                return Err(DomainError::validation("tags", "blank tag"));
            }
            normalized.insert(trimmed.to_owned());
        }

        self.tags = normalized;
        Ok(())
    }

    /// Add one tag, rejecting a blank tag.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the tag is blank.
    pub fn add_tag(&mut self, tag: impl Into<String>) -> Result<(), DomainError> {
        let tag = tag.into();
        let trimmed = tag.trim();
        if trimmed.is_empty() {
            return Err(DomainError::validation("tags", "blank tag"));
        }

        self.tags.insert(trimmed.to_owned());
        Ok(())
    }

    /// Remove a tag, reporting whether it was present.
    pub fn remove_tag(&mut self, tag: &str) -> bool {
        self.tags.remove(tag.trim())
    }

    /// Whether the server carries a tag.
    #[must_use]
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.contains(tag.trim())
    }

    /// Lock the server against power and lifecycle actions.
    pub fn lock(&mut self) {
        self.locked = true;
    }

    /// Unlock the server.
    pub fn unlock(&mut self) {
        self.locked = false;
    }

    /// Change the guest hostname.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the hostname is blank, longer
    /// than 253 characters, or contains a label that is not 1 to 63 letters,
    /// digits, or hyphens.
    pub fn set_hostname(&mut self, hostname: String) -> Result<(), DomainError> {
        validate_hostname(&hostname)?;
        self.hostname = Some(hostname);
        Ok(())
    }

    /// Change the root password of a running server.
    ///
    /// The password itself is not stored on the record: the caller forwards it
    /// to the node, and the domain only enforces the state and value rules.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the server is locked or not
    /// running, and [`DomainError::Validation`] when the password is blank.
    pub fn change_root_password(&mut self, password: &str) -> Result<(), DomainError> {
        if self.locked {
            return Err(DomainError::conflict("the server is locked"));
        }
        if self.status != ServerStatus::Running {
            return Err(DomainError::conflict(
                "the root password can only be changed on a running server",
            ));
        }
        if password.trim().is_empty() {
            return Err(DomainError::validation("root_password", "blank"));
        }

        Ok(())
    }

    /// Finish provisioning, or restart a stopped instance.
    ///
    /// `error` is deliberately not a source state: the spec permits only
    /// `provisioning → running` and `stopped → running`, so recovering from a
    /// failure is a new provisioning run, not a power operation.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] from any state but `provisioning` and
    /// `stopped`, or when the server is locked.
    pub fn mark_running(&mut self) -> Result<(), DomainError> {
        if self.locked {
            return Err(DomainError::conflict("the server is locked"));
        }

        match self.status {
            ServerStatus::Provisioning | ServerStatus::Stopped => {
                self.status = if self.suspended {
                    ServerStatus::Suspended
                } else {
                    ServerStatus::Running
                };
                Ok(())
            }
            current => Err(Self::rejected(current, ServerStatus::Running)),
        }
    }

    /// Power off a running instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] from any state but `running`, or when
    /// the server is locked.
    pub fn mark_stopped(&mut self) -> Result<(), DomainError> {
        if self.locked {
            return Err(DomainError::conflict("the server is locked"));
        }

        match self.status {
            ServerStatus::Running => {
                self.status = ServerStatus::Stopped;
                Ok(())
            }
            current => Err(Self::rejected(current, ServerStatus::Stopped)),
        }
    }

    /// Begin an install or reinstall.
    ///
    /// Initial installs start from `provisioning`; reinstalls start from
    /// `running` or `stopped` and remember the prior state.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] from any other state or when locked.
    pub fn start_install(&mut self) -> Result<(), DomainError> {
        if self.locked {
            return Err(DomainError::conflict("the server is locked"));
        }
        match self.status {
            ServerStatus::Provisioning => {
                self.previous_status = None;
                self.status = ServerStatus::Installing;
                self.error_reason = None;
                Ok(())
            }
            ServerStatus::Running | ServerStatus::Stopped | ServerStatus::Suspended => {
                self.previous_status = Some(if self.status == ServerStatus::Running {
                    ServerStatus::Running
                } else {
                    ServerStatus::Stopped
                });
                self.status = ServerStatus::Installing;
                self.error_reason = None;
                Ok(())
            }
            current => Err(Self::rejected(current, ServerStatus::Installing)),
        }
    }

    /// Complete an install or reinstall, returning to the prior state.
    ///
    /// A suspended server stays suspended: the flag is preserved and the state
    /// lands on `suspended`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when no install is running.
    pub fn finish_install(&mut self) -> Result<(), DomainError> {
        if self.status != ServerStatus::Installing {
            return Err(Self::rejected(self.status, ServerStatus::Installing));
        }
        if self.suspended {
            self.status = ServerStatus::Suspended;
            self.previous_status = None;
        } else {
            self.status = self.previous_status.take().unwrap_or(ServerStatus::Running);
        }
        self.error_reason = None;
        Ok(())
    }

    /// Record an install or reinstall failure with its reason.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when no install is running.
    pub fn fail_install(&mut self, reason: impl Into<String>) -> Result<(), DomainError> {
        if self.status != ServerStatus::Installing {
            return Err(Self::rejected(self.status, ServerStatus::Installing));
        }
        self.status = if self.previous_status.is_some() {
            ServerStatus::ReinstallFailed
        } else {
            ServerStatus::InstallFailed
        };
        self.error_reason = Some(reason.into());
        Ok(())
    }

    /// Record an install or reinstall failure, choosing the failed state from
    /// the report's own reinstall flag.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when no install is running.
    pub fn fail_install_marked(
        &mut self,
        reinstall: bool,
        reason: impl Into<String>,
    ) -> Result<(), DomainError> {
        if self.status != ServerStatus::Installing {
            return Err(Self::rejected(self.status, ServerStatus::Installing));
        }
        self.status = if reinstall {
            ServerStatus::ReinstallFailed
        } else {
            ServerStatus::InstallFailed
        };
        self.error_reason = Some(reason.into());
        Ok(())
    }

    /// Whether the server is in a conflict state that refuses user actions.
    #[must_use]
    pub fn is_conflict(&self) -> bool {
        self.suspended
            || !self.installed
            || matches!(
                self.status,
                ServerStatus::Suspended
                    | ServerStatus::Installing
                    | ServerStatus::InstallFailed
                    | ServerStatus::ReinstallFailed
                    | ServerStatus::RestoringBackup
                    | ServerStatus::Migrating
            )
    }

    /// Record a failure and why it happened.
    ///
    /// Allowed from any state but `error` itself, which already carries a
    /// reason: a second failure is a bug in the caller, not new information.
    /// Clears any pending operation so a failed operation never resumes.
    pub fn mark_failed(&mut self, reason: impl Into<String>) {
        if self.status == ServerStatus::Error {
            return;
        }

        self.status = ServerStatus::Error;
        self.error_reason = Some(reason.into());
        self.previous_status = None;
        self.pending_node = None;
    }

    /// Begin removing the instance.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the server is already `deleting`.
    pub fn mark_deleting(&mut self) -> Result<(), DomainError> {
        if self.status == ServerStatus::Deleting {
            return Err(Self::rejected(self.status, ServerStatus::Deleting));
        }

        self.status = ServerStatus::Deleting;
        self.previous_status = None;
        self.pending_node = None;
        Ok(())
    }

    /// Rename the server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub fn rename(&mut self, name: String) -> Result<(), DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::validation("name", "blank"));
        }

        self.name = name;
        Ok(())
    }

    /// Suspend the server, which excludes it from scheduled backups.
    ///
    /// A server that is running, stopped, or in a failed state enters
    /// [`ServerStatus::Suspended`]. A server in an operation state keeps that
    /// state until the operation finishes, which then lands on `suspended`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the server is being deleted.
    pub fn suspend(&mut self) -> Result<(), DomainError> {
        if self.status == ServerStatus::Deleting {
            return Err(DomainError::conflict(
                "a deleting server cannot be suspended",
            ));
        }

        self.suspended = true;
        if matches!(
            self.status,
            ServerStatus::Running
                | ServerStatus::Stopped
                | ServerStatus::Error
                | ServerStatus::InstallFailed
                | ServerStatus::ReinstallFailed
        ) {
            self.status = ServerStatus::Suspended;
            self.previous_status = None;
        }
        Ok(())
    }

    /// Clear the suspension flag, returning a suspended server to stopped.
    pub fn unsuspend(&mut self) {
        self.suspended = false;
        if self.status == ServerStatus::Suspended {
            self.status = ServerStatus::Stopped;
            self.previous_status = None;
        }
    }

    /// Replace the monthly bandwidth allowance.
    pub fn set_bandwidth_limit(&mut self, limit: BandwidthLimitGb) {
        self.bandwidth_limit = limit;
    }

    /// Add transferred bytes to the current month and report whether the limit
    /// was reached now, so the caller suspends the server's network.
    pub fn record_bandwidth(&mut self, bytes: u64) -> bool {
        self.bandwidth_usage.add_bytes(bytes, self.bandwidth_limit)
    }

    /// Reset the monthly counter to zero.
    pub fn reset_bandwidth_usage(&mut self) {
        self.bandwidth_usage.reset();
    }

    /// Clear a bandwidth overuse suspension.
    pub fn unsuspend_bandwidth(&mut self) {
        self.bandwidth_usage.unsuspend();
    }

    /// Whether overuse suspended the network.
    #[must_use]
    pub fn is_bandwidth_suspended(&self) -> bool {
        self.bandwidth_usage.is_suspended()
    }

    /// Restore a stored bandwidth usage record, used when loading from storage.
    pub fn restore_bandwidth_usage(&mut self, usage: BandwidthUsage) {
        self.bandwidth_usage = usage;
    }

    /// Replace the network speed caps.
    pub fn set_speed_caps(&mut self, caps: SpeedCaps) {
        self.speed_caps = caps;
    }

    /// Set or clear the plan reference.
    pub fn set_plan_id(&mut self, plan_id: Option<Uuid>) {
        self.plan_id = plan_id;
    }

    /// Override the OS reinstall limit; zero means unlimited.
    pub fn set_reinstall_limit(&mut self, limit: u32) {
        self.reinstall_limit = limit;
    }

    /// Reset the reinstall counter to zero.
    pub fn reset_reinstall_count(&mut self) {
        self.reinstall_count = 0;
    }

    /// Restore the stored reinstall counter, used when loading from storage.
    pub fn restore_reinstall_count(&mut self, count: u32) {
        self.reinstall_count = count;
    }

    /// Access the advanced configuration for validated edits.
    pub fn advanced_mut(&mut self) -> &mut AdvancedConfig {
        &mut self.advanced
    }

    /// Replace the advanced configuration.
    pub fn set_advanced(&mut self, advanced: AdvancedConfig) {
        self.advanced = advanced;
    }

    /// Configure or clear the self-shutdown time.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the server is locked.
    pub fn set_self_shutdown(&mut self, at: Option<SelfShutdown>) -> Result<(), DomainError> {
        if self.locked {
            return Err(DomainError::conflict("the server is locked"));
        }
        self.self_shutdown = at;
        Ok(())
    }

    /// Restore a stored self-shutdown time, used when loading from storage.
    pub fn restore_self_shutdown(&mut self, at: Option<SelfShutdown>) {
        self.self_shutdown = at;
    }

    /// The VNC keymap configured for the server.
    #[must_use]
    pub fn vnc_keymap(&self) -> &str {
        &self.vnc_keymap
    }

    /// Replace the VNC keymap.
    ///
    /// The caller validates the value against the node-supported list before
    /// storing it; the domain rejects a blank keymap.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the keymap is blank.
    pub fn set_vnc_keymap(&mut self, keymap: String) -> Result<(), DomainError> {
        if keymap.trim().is_empty() {
            return Err(DomainError::validation("keymap", "blank"));
        }
        self.vnc_keymap = keymap;
        Ok(())
    }

    /// The stored VNC password ciphertext, when a password was set.
    #[must_use]
    pub fn vnc_password_ciphertext(&self) -> Option<&str> {
        self.vnc_password_ciphertext.as_deref()
    }

    /// Store the encrypted VNC password.
    pub fn set_vnc_password_ciphertext(&mut self, ciphertext: Option<String>) {
        self.vnc_password_ciphertext = ciphertext;
    }

    /// Restore stored VNC settings when loading from storage.
    pub fn restore_vnc(&mut self, keymap: String, password_ciphertext: Option<String>) {
        if !keymap.trim().is_empty() {
            self.vnc_keymap = keymap;
        }
        self.vnc_password_ciphertext = password_ciphertext;
    }

    /// Begin an OS rebuild from a template.
    ///
    /// Refused while the server is provisioning, deleting, migrating, or
    /// rescuing, while rescue mode is enabled, when the server is locked, and
    /// when a non-administrator has reached the reinstall limit. Each accepted
    /// rebuild counts as one reinstall.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the rebuild is refused.
    pub fn begin_rebuild(&mut self, is_admin: bool) -> Result<(), DomainError> {
        if self.locked {
            return Err(DomainError::conflict("the server is locked"));
        }
        if self.rescue_enabled {
            return Err(DomainError::conflict(
                "the server is in rescue mode and cannot be rebuilt",
            ));
        }

        match self.status {
            ServerStatus::Running
            | ServerStatus::Stopped
            | ServerStatus::Suspended
            | ServerStatus::Error => {}
            current => return Err(Self::rejected(current, ServerStatus::Rebuilding)),
        }

        if !is_admin && self.reinstall_limit > 0 && self.reinstall_count >= self.reinstall_limit {
            return Err(DomainError::conflict("the reinstall limit is reached"));
        }

        let previous = if matches!(self.status, ServerStatus::Stopped | ServerStatus::Suspended) {
            ServerStatus::Stopped
        } else {
            // A rebuild reinstalls and starts the OS, so anything but a
            // stopped server comes back running.
            ServerStatus::Running
        };
        self.reinstall_count = self.reinstall_count.saturating_add(1);
        self.previous_status = Some(previous);
        self.status = ServerStatus::Rebuilding;
        Ok(())
    }

    /// Begin a reinstall, entering the `installing` state.
    ///
    /// Applies the same preconditions as [`Server::begin_rebuild`] and counts
    /// the reinstall, but uses the install lifecycle states.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the reinstall is refused.
    pub fn begin_reinstall(&mut self, is_admin: bool) -> Result<(), DomainError> {
        if self.locked {
            return Err(DomainError::conflict("the server is locked"));
        }
        if self.rescue_enabled {
            return Err(DomainError::conflict(
                "the server is in rescue mode and cannot be reinstalled",
            ));
        }
        match self.status {
            ServerStatus::Running
            | ServerStatus::Stopped
            | ServerStatus::Suspended
            | ServerStatus::Error => {}
            current => return Err(Self::rejected(current, ServerStatus::Installing)),
        }
        if !is_admin && self.reinstall_limit > 0 && self.reinstall_count >= self.reinstall_limit {
            return Err(DomainError::conflict("the reinstall limit is reached"));
        }
        let previous = if matches!(self.status, ServerStatus::Stopped | ServerStatus::Suspended) {
            ServerStatus::Stopped
        } else {
            ServerStatus::Running
        };
        self.reinstall_count = self.reinstall_count.saturating_add(1);
        self.previous_status = Some(previous);
        self.status = ServerStatus::Installing;
        self.error_reason = None;
        Ok(())
    }

    /// Begin cloning the server into a new one.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the server is locked, in rescue
    /// mode, or not running or stopped.
    pub fn begin_clone(&mut self) -> Result<(), DomainError> {
        self.begin_operation(ServerStatus::Cloning, true)
    }

    /// Begin moving the server to `target`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the destination equals the
    /// current node, and [`DomainError::Conflict`] when the server is locked or
    /// not running or stopped.
    pub fn begin_migrate(&mut self, target: NodeId) -> Result<(), DomainError> {
        if target == self.node_id {
            return Err(DomainError::validation(
                "node_id",
                "destination equals the current node",
            ));
        }

        self.begin_operation(ServerStatus::Migrating, false)?;
        self.pending_node = Some(target);
        Ok(())
    }

    /// Complete a migration, moving the server to the destination node and
    /// returning it to its prior state.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when no migration is in progress.
    pub fn complete_migrate(&mut self) -> Result<(), DomainError> {
        if self.status != ServerStatus::Migrating {
            return Err(Self::rejected(self.status, ServerStatus::Migrating));
        }

        let target = self
            .pending_node
            .take()
            .ok_or_else(|| DomainError::conflict("the migration has no destination"))?;
        self.node_id = target;
        self.finish_operation();
        Ok(())
    }

    /// Fail a migration: the server stays on its original node and the reason
    /// is recorded.
    pub fn fail_migrate(&mut self, reason: impl Into<String>) {
        self.pending_node = None;
        self.mark_failed(reason);
    }

    /// Begin resizing the server's resources.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the server is locked, in rescue
    /// mode, or not running or stopped.
    pub fn begin_resize(&mut self) -> Result<(), DomainError> {
        self.begin_operation(ServerStatus::Resizing, true)
    }

    /// Complete a resize with the new spec.
    ///
    /// Shrinking the disk is always refused; scaling down CPU or memory is
    /// refused on a running server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the disk shrinks and
    /// [`DomainError::Conflict`] when no resize is in progress or a running
    /// server would scale down.
    pub fn complete_resize(&mut self, spec: ServerSpec) -> Result<(), DomainError> {
        if self.status != ServerStatus::Resizing {
            return Err(Self::rejected(self.status, ServerStatus::Resizing));
        }
        if spec.disk_gb() < self.spec.disk_gb() {
            return Err(DomainError::validation(
                "disk_gb",
                "shrinking a disk is not allowed",
            ));
        }
        let scales_down =
            spec.cores() < self.spec.cores() || spec.memory_mb() < self.spec.memory_mb();
        if scales_down && self.previous_status != Some(ServerStatus::Stopped) {
            return Err(DomainError::conflict(
                "scaling down requires the server to be stopped",
            ));
        }

        self.spec = spec;
        self.finish_operation();
        Ok(())
    }

    /// Move the server to another plan.
    ///
    /// A plan with smaller resources than the current ones is refused unless
    /// the server is stopped.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the plan downgrades a server that
    /// is not stopped.
    pub fn upgrade_plan(&mut self, plan_id: Uuid, spec: ServerSpec) -> Result<(), DomainError> {
        let scales_down =
            spec.cores() < self.spec.cores() || spec.memory_mb() < self.spec.memory_mb();
        if (scales_down || spec.disk_gb() < self.spec.disk_gb())
            && self.status != ServerStatus::Stopped
        {
            return Err(DomainError::conflict(
                "a downgrade requires the server to be stopped",
            ));
        }

        self.spec = spec;
        self.plan_id = Some(plan_id);
        Ok(())
    }

    /// Enable rescue mode with a rescue password and boot the rescue image.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the password is blank, and
    /// [`DomainError::Conflict`] when the server is locked, already in rescue
    /// mode, or not running or stopped.
    pub fn enable_rescue(&mut self, password: String) -> Result<(), DomainError> {
        if self.locked {
            return Err(DomainError::conflict("the server is locked"));
        }
        if self.rescue_enabled {
            return Err(DomainError::conflict("rescue mode is already enabled"));
        }
        if password.trim().is_empty() {
            return Err(DomainError::validation("rescue_password", "blank"));
        }
        match self.status {
            ServerStatus::Running | ServerStatus::Stopped => {}
            current => return Err(Self::rejected(current, ServerStatus::Rescuing)),
        }

        self.rescue_enabled = true;
        self.rescue_password = Some(password);
        self.previous_status = Some(ServerStatus::Running);
        self.status = ServerStatus::Rescuing;
        Ok(())
    }

    /// Disable rescue mode and clear the rescue flag.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when rescue mode is not enabled or the
    /// server is locked.
    pub fn disable_rescue(&mut self) -> Result<(), DomainError> {
        if self.locked {
            return Err(DomainError::conflict("the server is locked"));
        }
        if !self.rescue_enabled {
            return Err(DomainError::conflict("rescue mode is not enabled"));
        }

        self.rescue_enabled = false;
        self.rescue_password = None;
        if self.status == ServerStatus::Rescuing {
            self.finish_operation();
        }
        Ok(())
    }

    /// Begin restoring the server's disks from a backup.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when the server is locked, in rescue
    /// mode, or not running or stopped.
    pub fn begin_restore(&mut self) -> Result<(), DomainError> {
        self.begin_operation(ServerStatus::RestoringBackup, true)
    }

    /// Complete a restore: the server returns to running.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when no restore is in progress.
    pub fn complete_restore(&mut self) -> Result<(), DomainError> {
        if self.status != ServerStatus::RestoringBackup {
            return Err(Self::rejected(self.status, ServerStatus::RestoringBackup));
        }

        self.previous_status = None;
        self.status = if self.suspended {
            ServerStatus::Suspended
        } else {
            ServerStatus::Running
        };
        Ok(())
    }

    /// Fail a restore: the server returns to its prior state with the failure
    /// recorded.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when no restore is in progress.
    pub fn fail_restore(&mut self, reason: impl Into<String>) -> Result<(), DomainError> {
        if self.status != ServerStatus::RestoringBackup {
            return Err(Self::rejected(self.status, ServerStatus::RestoringBackup));
        }

        let prior = self.previous_status.take().unwrap_or(ServerStatus::Running);
        self.status = if self.suspended {
            ServerStatus::Suspended
        } else {
            prior
        };
        self.error_reason = Some(reason.into());
        Ok(())
    }

    /// Complete the operation in progress, returning the server to the state
    /// it held before the operation started.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when no operation is in progress.
    pub fn complete_operation(&mut self) -> Result<(), DomainError> {
        if !self.status.is_operation() {
            return Err(DomainError::conflict(format!(
                "a {} server has no operation to complete",
                self.status
            )));
        }

        self.finish_operation();
        Ok(())
    }

    /// Rehydrate a stored state, validating the invariants that tie the state
    /// to the stored reason, prior state, and migration target.
    ///
    /// Adapters use this when loading a row; live code moves state through the
    /// operation methods instead.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the combination cannot be
    /// stored: an `error` without a reason, an operation state without a prior
    /// state, or a migration without a distinct destination.
    pub fn restore_state(
        &mut self,
        status: ServerStatus,
        error_reason: Option<String>,
        previous_status: Option<ServerStatus>,
        pending_node: Option<NodeId>,
    ) -> Result<(), DomainError> {
        if matches!(
            status,
            ServerStatus::Error | ServerStatus::InstallFailed | ServerStatus::ReinstallFailed
        ) && error_reason.is_none()
        {
            return Err(DomainError::validation(
                "error_reason",
                "a failed server needs a reason",
            ));
        }

        if status == ServerStatus::Installing {
            if !matches!(
                previous_status,
                None | Some(ServerStatus::Running | ServerStatus::Stopped)
            ) {
                return Err(DomainError::validation(
                    "previous_status",
                    "an installing server needs no or a running/stopped prior state",
                ));
            }
        } else if status.is_operation() {
            if !matches!(
                previous_status,
                Some(ServerStatus::Running | ServerStatus::Stopped)
            ) {
                return Err(DomainError::validation(
                    "previous_status",
                    "an operation state needs a running or stopped prior state",
                ));
            }
            if status == ServerStatus::Migrating {
                match pending_node {
                    Some(target) if target != self.node_id => {}
                    _ => {
                        return Err(DomainError::validation(
                            "pending_node",
                            "a migration needs a distinct destination node",
                        ));
                    }
                }
            }
        }

        self.status = status;
        self.error_reason = error_reason;
        self.previous_status = if status == ServerStatus::Installing || status.is_operation() {
            previous_status
        } else {
            None
        };
        self.pending_node = if status == ServerStatus::Migrating {
            pending_node
        } else {
            None
        };
        if status == ServerStatus::Suspended {
            self.suspended = true;
        }

        Ok(())
    }

    /// The prior state stored for an operation in progress, if any.
    #[must_use]
    pub fn previous_status(&self) -> Option<ServerStatus> {
        self.previous_status
    }

    /// The destination node of a migration in progress, if any.
    #[must_use]
    pub fn pending_node(&self) -> Option<NodeId> {
        self.pending_node
    }

    /// Rehydrate the stored rescue flag and password.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the flag is set without a
    /// password.
    pub fn restore_rescue(
        &mut self,
        enabled: bool,
        password: Option<String>,
    ) -> Result<(), DomainError> {
        if enabled
            && password
                .as_deref()
                .is_none_or(|value| value.trim().is_empty())
        {
            return Err(DomainError::validation(
                "rescue_password",
                "rescue mode needs a password",
            ));
        }

        self.rescue_enabled = enabled;
        self.rescue_password = if enabled { password } else { None };
        Ok(())
    }

    /// Start an operation state, enforcing the shared preconditions.
    fn begin_operation(
        &mut self,
        target: ServerStatus,
        refuse_in_rescue: bool,
    ) -> Result<(), DomainError> {
        if self.locked {
            return Err(DomainError::conflict("the server is locked"));
        }
        if refuse_in_rescue && self.rescue_enabled {
            return Err(DomainError::conflict(
                "the server is in rescue mode and cannot be modified",
            ));
        }

        match self.status {
            ServerStatus::Running | ServerStatus::Stopped => {
                self.previous_status = Some(self.status);
                self.status = target;
                Ok(())
            }
            current => Err(Self::rejected(current, target)),
        }
    }

    fn finish_operation(&mut self) {
        let prior = self.previous_status.take().unwrap_or(ServerStatus::Running);
        self.status = if self.suspended {
            ServerStatus::Suspended
        } else {
            prior
        };
    }

    /// The conflict reported for a transition the table does not permit.
    fn rejected(from: ServerStatus, to: ServerStatus) -> DomainError {
        DomainError::conflict(format!("a {from} server cannot become {to}"))
    }
}

fn default_true() -> bool {
    true
}

fn short_id_for(id: ServerId) -> String {
    // The leading bits of a UUIDv7 are a timestamp, so two servers created
    // within the same second would share them. The trailing hex digits are
    // random, which keeps the eight-character short id unique in practice.
    id.as_uuid().simple().to_string().chars().skip(24).collect()
}
/// Validate a hostname: dot-separated labels of 1 to 63 letters, digits,
/// underscores, or hyphens, not starting or ending with a hyphen, 253
/// characters at most. The lifecycle spec permits underscores in hostnames.
fn validate_hostname(hostname: &str) -> Result<(), DomainError> {
    if hostname.is_empty() || hostname.len() > 253 {
        return Err(DomainError::validation("hostname", "blank or too long"));
    }

    for label in hostname.split('.') {
        if label.is_empty() || label.len() > 63 {
            return Err(DomainError::validation("hostname", "empty or long label"));
        }
        if label.starts_with('-') || label.ends_with('-') {
            return Err(DomainError::validation(
                "hostname",
                "label starts or ends with a hyphen",
            ));
        }
        if !label.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '-' || character == '_'
        }) {
            return Err(DomainError::validation(
                "hostname",
                "label contains an invalid character",
            ));
        }
    }

    Ok(())
}

/// Validate a root password supplied for an OS rebuild.
///
/// The password needs at least eight characters and characters from at least
/// two of the four classes (lowercase, uppercase, digits, others), the
/// strength floor the lifecycle spec sets for reinstalls.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] when the password is too short or too
/// weak.
pub fn validate_rebuild_password(password: &str) -> Result<(), DomainError> {
    if password.len() < 8 {
        return Err(DomainError::validation(
            "root_password",
            "must be at least 8 characters",
        ));
    }

    let has_lower = password
        .chars()
        .any(|character| character.is_ascii_lowercase());
    let has_upper = password
        .chars()
        .any(|character| character.is_ascii_uppercase());
    let has_digit = password.chars().any(|character| character.is_ascii_digit());
    let has_other = password
        .chars()
        .any(|character| !character.is_ascii_alphanumeric());
    let classes = [has_lower, has_upper, has_digit, has_other]
        .into_iter()
        .filter(|present| *present)
        .count();
    if classes < 2 {
        return Err(DomainError::validation(
            "root_password",
            "must mix at least two character classes",
        ));
    }

    Ok(())
}

#[cfg(test)]
#[path = "server_tests.rs"]
mod tests;
