//! `PlatformService`: plans, API credentials, notices, email, recipes, hooks,
//! panel operations, imports, baremetal, load balancers, and passthrough
//! devices.

pub mod panel_service;
pub mod tools;
pub use panel_service::{PanelDatabaseArchive, PanelPorts, PanelService};
use std::sync::Arc;
pub use tools::{EDIT_LIMIT_BYTES, FileContent, FileEntry, ToolsService, normalize_file_path};

use domain_audit::{
    AuditContext, AuditEvent, AuditOutcome, AuditSink, AuditSubject, FieldChange, SubjectType,
};
use domain_nodes::NodeGateway;
use domain_nodes::gateway::NodeGatewayParity;
use domain_platform::{
    ApiCredential, ApiCredentialId, ApiCredentialRepository, BaremetalId, BaremetalRepository,
    BaremetalServer, CredentialScope, DeviceKind, DiscoveredInstance, EmailSettings, EmailTemplate,
    EmailTemplateId, EmailTemplateKind, EmailTemplateRepository, HighAvailability,
    HighAvailabilityRepository, HookPoint, HookRegistration, HookRepository, ImportPlatform,
    ImportSource, ImportSourceId, ImportSourceRepository, LoadBalancer, LoadBalancerAlgorithm,
    LoadBalancerId, LoadBalancerMember, LoadBalancerMode, LoadBalancerRepository,
    LoadBalancerStats, ManagementController, NodeGroup, NodeGroupId, NodeGroupRepository, Notice,
    NoticeAudience, NoticeId, NoticeRepository, PanelOperations, PanelSetting,
    PanelSettingsRepository, PassthroughDevice, PassthroughDeviceId, PassthroughDeviceRepository,
    PlanFeatures, PlanResources, Recipe, RecipeId, RecipeRepository, RequestedResources,
    ServerGroupId, UserPlan, UserPlanCaps, UserPlanId, UserPlanRepository, UserUsage, VpsPlan,
    VpsPlanId, VpsPlanRepository, WriteRefusal, ordered_hooks,
};
use domain_servers::ServerRepository;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};
use serde_json::json;
use sha2::Digest as _;

/// The result of authenticating an API credential pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialAuth {
    /// The pair is valid and acts as its owner.
    Authenticated {
        /// The owner the call acts as.
        owner: UserId,
        /// Whether the call is written to the API log.
        logging: bool,
    },
    /// The pair is valid but the source address is outside its allowlist.
    AddressRefused,
    /// The key id or secret is invalid or revoked.
    Refused,
}

/// Platform use cases over the domain ports.
pub struct PlatformService {
    vps_plans: Arc<dyn VpsPlanRepository>,
    user_plans: Arc<dyn UserPlanRepository>,
    credentials: Arc<dyn ApiCredentialRepository>,
    node_groups: Arc<dyn NodeGroupRepository>,
    imports: Arc<dyn ImportSourceRepository>,
    baremetal: Arc<dyn BaremetalRepository>,
    balancers: Arc<dyn LoadBalancerRepository>,
    passthrough: Arc<dyn PassthroughDeviceRepository>,
    notices: Arc<dyn NoticeRepository>,
    email_templates: Arc<dyn EmailTemplateRepository>,
    recipes: Arc<dyn RecipeRepository>,
    settings: Arc<dyn PanelSettingsRepository>,
    hooks: Arc<dyn HookRepository>,
    availability: Arc<dyn HighAvailabilityRepository>,
    servers: Arc<dyn ServerRepository>,
    gateway: Arc<dyn NodeGateway>,
    audit: Arc<dyn AuditSink>,
}

impl PlatformService {
    /// Build the service over its ports.
    #[expect(
        clippy::too_many_arguments,
        reason = "the platform service composes every panel-level port in one place"
    )]
    #[must_use]
    pub fn new(
        vps_plans: Arc<dyn VpsPlanRepository>,
        user_plans: Arc<dyn UserPlanRepository>,
        credentials: Arc<dyn ApiCredentialRepository>,
        node_groups: Arc<dyn NodeGroupRepository>,
        imports: Arc<dyn ImportSourceRepository>,
        baremetal: Arc<dyn BaremetalRepository>,
        balancers: Arc<dyn LoadBalancerRepository>,
        passthrough: Arc<dyn PassthroughDeviceRepository>,
        notices: Arc<dyn NoticeRepository>,
        email_templates: Arc<dyn EmailTemplateRepository>,
        recipes: Arc<dyn RecipeRepository>,
        settings: Arc<dyn PanelSettingsRepository>,
        hooks: Arc<dyn HookRepository>,
        availability: Arc<dyn HighAvailabilityRepository>,
        servers: Arc<dyn ServerRepository>,
        gateway: Arc<dyn NodeGateway>,
        audit: Arc<dyn AuditSink>,
    ) -> Self {
        Self {
            vps_plans,
            user_plans,
            credentials,
            node_groups,
            imports,
            baremetal,
            balancers,
            passthrough,
            notices,
            email_templates,
            recipes,
            settings,
            hooks,
            availability,
            servers,
            gateway,
            audit,
        }
    }

    // --- Plans ---------------------------------------------------------------

    /// Create a VPS plan.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank or a resource
    /// is zero.
    pub async fn create_vps_plan(
        &self,
        name: String,
        resources: PlanResources,
        features: PlanFeatures,
        reinstall_limit: u32,
    ) -> Result<VpsPlan, DomainError> {
        let plan = VpsPlan::new(VpsPlanId::new(), name, resources, features, reinstall_limit)?;
        self.vps_plans.create(&plan).await?;
        Ok(plan)
    }

    /// Every VPS plan.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_vps_plans(&self) -> Result<Vec<VpsPlan>, DomainError> {
        self.vps_plans.list().await
    }

    /// Find one VPS plan by identifier.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown plan.
    pub async fn vps_plan(&self, id: VpsPlanId) -> Result<VpsPlan, DomainError> {
        self.vps_plans
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("vps plan"))
    }

    /// The user plan assigned to an account, when any.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn user_plan_for(&self, user: UserId) -> Result<Option<UserPlan>, DomainError> {
        Ok(self
            .user_plans
            .list()
            .await?
            .into_iter()
            .find(|plan| plan.is_assigned_to(user)))
    }

    /// Delete a VPS plan not referenced by any server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown plan and
    /// [`DomainError::Conflict`] when a server references it.
    pub async fn delete_vps_plan(&self, id: VpsPlanId) -> Result<(), DomainError> {
        let plan = self
            .vps_plans
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("vps plan"))?;
        let referenced = self
            .servers
            .list()
            .await?
            .iter()
            .any(|server| server.plan_id() == Some(id.as_uuid()));
        plan.ensure_deletable(referenced)?;
        self.vps_plans.delete(id).await
    }

    /// Create a user plan.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the name is blank.
    pub async fn create_user_plan(
        &self,
        name: String,
        caps: UserPlanCaps,
    ) -> Result<UserPlan, DomainError> {
        let plan = UserPlan::new(UserPlanId::new(), name, caps)?;
        self.user_plans.create(&plan).await?;
        Ok(plan)
    }

    /// Every user plan.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_user_plans(&self) -> Result<Vec<UserPlan>, DomainError> {
        self.user_plans.list().await
    }

    /// Check a user's plan caps before creating a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when a cap would be exceeded.
    pub async fn check_user_caps(
        &self,
        user: UserId,
        usage: UserUsage,
        requested: RequestedResources,
    ) -> Result<(), DomainError> {
        let plans = self.user_plans.list().await?;
        for plan in plans.into_iter().filter(|plan| plan.is_assigned_to(user)) {
            plan.check_new_server(usage, requested)?;
        }
        Ok(())
    }

    // --- API credentials -----------------------------------------------------

    /// Create an API credential pair from a key id and hashed secret.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank key id or hash.
    pub async fn create_credential(
        &self,
        key_id: String,
        owner: UserId,
        scope: CredentialScope,
        secret_hash: String,
    ) -> Result<ApiCredential, DomainError> {
        let credential =
            ApiCredential::new(ApiCredentialId::new(), key_id, owner, scope, secret_hash)?;
        self.credentials.create(&credential).await?;
        Ok(credential)
    }

    /// Credentials owned by an account.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_credentials(&self, owner: UserId) -> Result<Vec<ApiCredential>, DomainError> {
        Ok(self
            .credentials
            .list()
            .await?
            .into_iter()
            .filter(|credential| credential.owner() == owner)
            .collect())
    }

    /// Revoke an API credential.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown credential.
    pub async fn revoke_credential(
        &self,
        id: ApiCredentialId,
    ) -> Result<ApiCredential, DomainError> {
        let mut credential = self
            .credentials
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("api credential"))?;
        credential.revoke();
        self.credentials.update(&credential).await?;
        Ok(credential)
    }

    /// Find a credential by its public key id.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn credential_by_key_id(
        &self,
        key_id: &str,
    ) -> Result<Option<ApiCredential>, DomainError> {
        Ok(self
            .credentials
            .list()
            .await?
            .into_iter()
            .find(|credential| credential.key_id() == key_id))
    }

    /// Update a credential's memo, allowlist, and logging flag.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown credential and
    /// [`DomainError::Validation`] for an invalid allowlist entry.
    pub async fn update_credential(
        &self,
        id: ApiCredentialId,
        memo: Option<String>,
        allowed_ips: Option<Vec<String>>,
        logging: Option<bool>,
    ) -> Result<ApiCredential, DomainError> {
        let mut credential = self
            .credentials
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("api credential"))?;
        if let Some(memo) = memo {
            credential.set_memo(memo);
        }
        if let Some(allowed_ips) = allowed_ips {
            credential.set_allowed_ips(allowed_ips)?;
        }
        if let Some(logging) = logging {
            credential.set_logging(logging);
        }
        self.credentials.update(&credential).await?;
        Ok(credential)
    }

    /// Authenticate a credential pair.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn authenticate_credential(
        &self,
        key_id: &str,
        secret: &str,
        source: Option<std::net::IpAddr>,
    ) -> Result<CredentialAuth, DomainError> {
        let Some(credential) = self.credential_by_key_id(key_id).await? else {
            return Ok(CredentialAuth::Refused);
        };
        if credential.is_revoked() {
            return Ok(CredentialAuth::Refused);
        }
        let digest = sha2::Sha256::digest(secret.as_bytes());
        if hex::encode(digest) != credential.secret_hash() {
            return Ok(CredentialAuth::Refused);
        }
        if !credential.allowed_ips().is_empty() {
            let Some(address) = source else {
                return Ok(CredentialAuth::AddressRefused);
            };
            if !credential.allows_address(address) {
                return Ok(CredentialAuth::AddressRefused);
            }
        }
        Ok(CredentialAuth::Authenticated {
            owner: credential.owner(),
            logging: credential.is_logging(),
        })
    }

    /// The current maintenance and update flags, read from panel settings.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn panel_operations(&self) -> Result<PanelOperations, DomainError> {
        let mut operations = PanelOperations::default();
        if let Some(setting) = self.settings.find("panel.maintenance").await? {
            operations.set_maintenance(setting.value() == "true");
        }
        if let Some(setting) = self.settings.find("panel.update_running").await? {
            operations.set_update_running(setting.value() == "true");
        }
        Ok(operations)
    }

    /// Enable or disable maintenance mode.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a non-user actor and propagates
    /// storage or audit failures.
    pub async fn set_maintenance(
        &self,
        actor: impl Into<AuditContext>,
        enabled: bool,
    ) -> Result<PanelOperations, DomainError> {
        let context = require_user_context(actor)?;
        let previous = self.panel_operations().await?.maintenance();
        self.settings
            .save(&PanelSetting::new(
                "panel.maintenance".to_owned(),
                enabled.to_string(),
                false,
            )?)
            .await?;
        let changes: Vec<FieldChange> =
            FieldChange::diff("value", Some(json!(previous)), Some(json!(enabled)))
                .into_iter()
                .collect();
        self.audit_setting_change(
            &context,
            "panel.maintenance",
            "Maintenance mode",
            changes,
            json!({ "key": "panel.maintenance", "value": enabled }),
        )
        .await?;
        self.panel_operations().await
    }

    /// Mark a panel update as running or finished.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a non-user actor and propagates
    /// storage or audit failures.
    pub async fn set_update_running(
        &self,
        actor: impl Into<AuditContext>,
        running: bool,
    ) -> Result<PanelOperations, DomainError> {
        let context = require_user_context(actor)?;
        let previous = self.panel_operations().await?.update_running();
        self.settings
            .save(&PanelSetting::new(
                "panel.update_running".to_owned(),
                running.to_string(),
                false,
            )?)
            .await?;
        let changes: Vec<FieldChange> =
            FieldChange::diff("value", Some(json!(previous)), Some(json!(running)))
                .into_iter()
                .collect();
        self.audit_setting_change(
            &context,
            "panel.update_running",
            "Update running",
            changes,
            json!({ "key": "panel.update_running", "value": running }),
        )
        .await?;
        self.panel_operations().await
    }

    /// Refuse a write operation when maintenance mode or an update is active.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] under maintenance for a
    /// non-administrator and [`DomainError::Conflict`] during an update.
    pub async fn ensure_writable(&self, actor_is_admin: bool) -> Result<(), DomainError> {
        let operations = self.panel_operations().await?;
        Self::refuse_write(&operations, actor_is_admin)
    }

    /// Whether `presented` matches the active maintenance bypass credential.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn maintenance_bypass_valid(&self, presented: &str) -> Result<bool, DomainError> {
        let Some(setting) = self.settings.find("panel.maintenance_bypass").await? else {
            return Ok(false);
        };
        Ok(constant_time_eq(
            setting.value().as_bytes(),
            presented.as_bytes(),
        ))
    }

    // --- Notices, email ------------------------------------------------------

    /// Create a notice.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank title or body.
    pub async fn create_notice(
        &self,
        title: String,
        body: String,
        audience: NoticeAudience,
    ) -> Result<Notice, DomainError> {
        let notice = Notice::new(NoticeId::new(), title, body, audience)?;
        self.notices.create(&notice).await?;
        Ok(notice)
    }

    /// Edit a notice's title, body, and audience.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown notice and
    /// [`DomainError::Validation`] for a blank title or body.
    pub async fn update_notice(
        &self,
        id: NoticeId,
        title: String,
        body: String,
        audience: NoticeAudience,
    ) -> Result<Notice, DomainError> {
        let mut notice = self
            .notices
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("notice"))?;
        notice.edit(title, body, audience)?;
        self.notices.update(&notice).await?;
        Ok(notice)
    }

    /// Every notice.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_notices(&self) -> Result<Vec<Notice>, DomainError> {
        self.notices.list().await
    }

    /// Notices visible to a user.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn notices_for(
        &self,
        user: UserId,
        is_admin: bool,
    ) -> Result<Vec<Notice>, DomainError> {
        Ok(self
            .notices
            .list()
            .await?
            .into_iter()
            .filter(|notice| notice.shows_to(user, is_admin))
            .collect())
    }

    /// Dismiss a notice for a user.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown notice.
    pub async fn dismiss_notice(&self, id: NoticeId, user: UserId) -> Result<Notice, DomainError> {
        let mut notice = self
            .notices
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("notice"))?;
        notice.dismiss(user);
        self.notices.update(&notice).await?;
        Ok(notice)
    }

    /// Delete a notice.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown notice.
    pub async fn delete_notice(&self, id: NoticeId) -> Result<(), DomainError> {
        self.notices.delete(id).await
    }

    /// Create an email template.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank subject or body.
    pub async fn create_email_template(
        &self,
        kind: EmailTemplateKind,
        subject: String,
        body: String,
    ) -> Result<EmailTemplate, DomainError> {
        let template = EmailTemplate::new(EmailTemplateId::new(), kind, subject, body)?;
        self.email_templates.create(&template).await?;
        Ok(template)
    }

    /// Every email template, seeding the defaults for any missing kind first.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_email_templates(&self) -> Result<Vec<EmailTemplate>, DomainError> {
        self.ensure_email_templates().await
    }

    /// Seed the default template for every kind that has none.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn ensure_email_templates(&self) -> Result<Vec<EmailTemplate>, DomainError> {
        ensure_default_email_templates(self.email_templates.as_ref()).await
    }

    /// Store the mail settings.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a non-user actor and propagates
    /// storage or audit failures.
    pub async fn save_email_settings(
        &self,
        actor: impl Into<AuditContext>,
        settings: &EmailSettings,
    ) -> Result<(), DomainError> {
        let context = require_user_context(actor)?;
        let previous = self.settings.load_email_settings().await?;
        let changes: Vec<FieldChange> = [
            FieldChange::diff(
                "transport",
                previous.as_ref().map(|stored| json!(stored.transport())),
                Some(json!(settings.transport())),
            ),
            FieldChange::diff(
                "host",
                previous.as_ref().map(|stored| json!(stored.host())),
                Some(json!(settings.host())),
            ),
            FieldChange::diff(
                "port",
                previous.as_ref().map(|stored| json!(stored.port())),
                Some(json!(settings.port())),
            ),
            FieldChange::diff(
                "username",
                previous.as_ref().map(|stored| json!(stored.username())),
                Some(json!(settings.username())),
            ),
            FieldChange::diff(
                "password",
                previous
                    .as_ref()
                    .and_then(|stored| stored.password_ciphertext())
                    .map(|ciphertext| json!(ciphertext)),
                settings
                    .password_ciphertext()
                    .map(|ciphertext| json!(ciphertext)),
            ),
            FieldChange::diff(
                "from_address",
                previous.as_ref().map(|stored| json!(stored.from_address())),
                Some(json!(settings.from_address())),
            ),
        ]
        .into_iter()
        .flatten()
        .collect();
        self.settings.save_email_settings(settings).await?;
        self.audit_setting_change(
            &context,
            "panel.email_settings",
            "Email settings",
            changes,
            json!({ "key": "panel.email_settings" }),
        )
        .await?;
        Ok(())
    }

    /// The stored mail settings, when configured.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn email_settings(&self) -> Result<Option<EmailSettings>, DomainError> {
        self.settings.load_email_settings().await
    }

    // --- Recipes and hooks ---------------------------------------------------

    /// Create a recipe.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank name or script.
    pub async fn create_recipe(
        &self,
        name: String,
        description: String,
        supported_os: Vec<String>,
        script: String,
    ) -> Result<Recipe, DomainError> {
        let recipe = Recipe::new(RecipeId::new(), name, description, supported_os, script)?;
        self.recipes.create(&recipe).await?;
        Ok(recipe)
    }

    /// Every recipe.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_recipes(&self) -> Result<Vec<Recipe>, DomainError> {
        self.recipes.list().await
    }

    /// Delete a recipe.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown recipe.
    pub async fn delete_recipe(&self, id: RecipeId) -> Result<(), DomainError> {
        self.recipes.delete(id).await
    }

    /// Register an extension hook.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank extension name.
    pub async fn register_hook(
        &self,
        point: HookPoint,
        extension: String,
        priority: i32,
    ) -> Result<HookRegistration, DomainError> {
        let registration = HookRegistration::new(point, extension, priority)?;
        self.hooks.register(&registration).await?;
        Ok(registration)
    }

    /// Hooks registered at a point, in priority order.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn hooks_at(&self, point: HookPoint) -> Result<Vec<HookRegistration>, DomainError> {
        let registrations = self.hooks.list().await?;
        Ok(ordered_hooks(&registrations, point)
            .into_iter()
            .cloned()
            .collect())
    }

    /// Remove a hook registration.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn unregister_hook(
        &self,
        point: HookPoint,
        extension: &str,
    ) -> Result<(), DomainError> {
        self.hooks.unregister(point, extension).await
    }

    // --- Panel operations ----------------------------------------------------

    /// Read a panel setting.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn setting(&self, key: &str) -> Result<Option<PanelSetting>, DomainError> {
        self.settings.find(key).await
    }

    /// Store a panel setting.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank key,
    /// [`DomainError::Forbidden`] for a non-user actor, and propagates storage
    /// or audit failures.
    pub async fn save_setting(
        &self,
        actor: impl Into<AuditContext>,
        key: String,
        value: String,
        read_only: bool,
    ) -> Result<PanelSetting, DomainError> {
        let context = require_user_context(actor)?;
        let setting = PanelSetting::new(key, value, read_only)?;
        let previous = self.settings.find(setting.key()).await?;
        let changes: Vec<FieldChange> = [
            FieldChange::diff(
                "value",
                previous.as_ref().map(|stored| json!(stored.value())),
                Some(json!(setting.value())),
            ),
            FieldChange::diff(
                "read_only",
                previous.as_ref().map(|stored| json!(stored.is_read_only())),
                Some(json!(setting.is_read_only())),
            ),
        ]
        .into_iter()
        .flatten()
        .collect();
        self.settings.save(&setting).await?;
        self.audit_setting_change(
            &context,
            setting.key(),
            "Panel setting",
            changes,
            json!({ "key": setting.key() }),
        )
        .await?;
        Ok(setting)
    }

    /// Refuse a write operation under maintenance or an update.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Unavailable`] under maintenance and
    /// [`DomainError::Conflict`] during an update.
    pub fn refuse_write(
        operations: &PanelOperations,
        actor_is_admin: bool,
    ) -> Result<(), DomainError> {
        match operations.refuse_write(actor_is_admin) {
            Some(WriteRefusal::Maintenance) => {
                Err(DomainError::unavailable("the panel is in maintenance mode"))
            }
            Some(WriteRefusal::UpdateInProgress) => {
                Err(DomainError::conflict("a panel update is running"))
            }
            None => Ok(()),
        }
    }

    // --- Imports -------------------------------------------------------------

    /// Register an import source.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank address.
    pub async fn create_import_source(
        &self,
        platform: ImportPlatform,
        address: String,
        credentials_ciphertext: Option<String>,
    ) -> Result<ImportSource, DomainError> {
        let mut source = ImportSource::new(ImportSourceId::new(), platform, address)?;
        source.set_credentials(credentials_ciphertext);
        self.imports.create(&source).await?;
        Ok(source)
    }

    /// Every import source.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_import_sources(&self) -> Result<Vec<ImportSource>, DomainError> {
        self.imports.list().await
    }

    /// Record discovered instances on an import source.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown source.
    pub async fn set_discovered(
        &self,
        id: ImportSourceId,
        instances: Vec<DiscoveredInstance>,
    ) -> Result<ImportSource, DomainError> {
        let mut source = self
            .imports
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("import source"))?;
        source.set_discovered(instances);
        self.imports.update(&source).await?;
        Ok(source)
    }

    // --- Baremetal -----------------------------------------------------------

    /// Register a baremetal server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank name or address.
    pub async fn create_baremetal(
        &self,
        name: String,
        hardware: String,
        controller: ManagementController,
        management_address: String,
    ) -> Result<BaremetalServer, DomainError> {
        let server = BaremetalServer::new(
            BaremetalId::new(),
            name,
            hardware,
            controller,
            management_address,
        )?;
        self.baremetal.create(&server).await?;
        Ok(server)
    }

    /// Every baremetal server.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_baremetal(&self) -> Result<Vec<BaremetalServer>, DomainError> {
        self.baremetal.list().await
    }

    /// Power a baremetal server on or off.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown server.
    pub async fn set_baremetal_power(
        &self,
        id: BaremetalId,
        on: bool,
    ) -> Result<BaremetalServer, DomainError> {
        let mut server = self
            .baremetal
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("baremetal server"))?;
        if on {
            server.power_on();
        } else {
            server.power_off();
        }
        self.baremetal.update(&server).await?;
        Ok(server)
    }

    // --- Load balancers ------------------------------------------------------

    /// Create a load balancer.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank name or address or a
    /// zero port.
    pub async fn create_load_balancer(
        &self,
        name: String,
        address: String,
        port: u16,
        mode: LoadBalancerMode,
        algorithm: LoadBalancerAlgorithm,
    ) -> Result<LoadBalancer, DomainError> {
        let balancer =
            LoadBalancer::new(LoadBalancerId::new(), name, address, port, mode, algorithm)?;
        self.balancers.create(&balancer).await?;
        Ok(balancer)
    }

    /// Every load balancer.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_load_balancers(&self) -> Result<Vec<LoadBalancer>, DomainError> {
        self.balancers.list().await
    }

    /// Add a member server to a load balancer.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown balancer,
    /// [`DomainError::Validation`] when the member is another balancer.
    pub async fn add_lb_member(
        &self,
        id: LoadBalancerId,
        server: ServerId,
        port: u16,
        weight: u16,
    ) -> Result<LoadBalancer, DomainError> {
        let mut balancer = self
            .balancers
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("load balancer"))?;
        let is_balancer = self.balancers.list().await?.iter().any(|other| {
            other.id() == id && other.members().iter().any(|m| m.server_id() == server)
        });
        let member = LoadBalancerMember::new(server, port, weight)?;
        balancer.add_member(member, is_balancer)?;
        self.balancers.update(&balancer).await?;
        Ok(balancer)
    }

    /// Record live statistics for a load balancer.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown balancer.
    pub async fn report_lb_stats(
        &self,
        id: LoadBalancerId,
        stats: LoadBalancerStats,
    ) -> Result<LoadBalancer, DomainError> {
        let mut balancer = self
            .balancers
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("load balancer"))?;
        balancer.report_stats(stats);
        self.balancers.update(&balancer).await?;
        Ok(balancer)
    }

    // --- Passthrough ---------------------------------------------------------

    /// Refresh passthrough devices reported by a node.
    ///
    /// # Errors
    ///
    /// Propagates gateway and storage failures.
    pub async fn refresh_passthrough(&self, node: NodeId) -> Result<(), DomainError> {
        let gateway = Arc::clone(&self.gateway);
        let parity: &dyn NodeGatewayParity = gateway.as_ref();
        for info in parity.list_passthrough_devices(node).await? {
            let kind = match info.kind.as_str() {
                "usb" => DeviceKind::Usb,
                _ if info.name.to_lowercase().contains("gpu") => DeviceKind::Gpu,
                _ => DeviceKind::Other,
            };
            let device = PassthroughDevice::new(
                PassthroughDeviceId::new(),
                node,
                info.vendor,
                info.product,
                kind,
            )?;
            self.passthrough.create(&device).await?;
        }
        Ok(())
    }

    /// Every passthrough device.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn list_passthrough(&self) -> Result<Vec<PassthroughDevice>, DomainError> {
        self.passthrough.list().await
    }

    /// Attach a passthrough device to a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown device or server and
    /// [`DomainError::Conflict`] when already attached or hot-plug is refused.
    pub async fn attach_passthrough(
        &self,
        device: PassthroughDeviceId,
        server: ServerId,
        hot_plug_supported: bool,
    ) -> Result<PassthroughDevice, DomainError> {
        let mut record = self
            .passthrough
            .find_by_id(device)
            .await?
            .ok_or_else(|| DomainError::not_found("passthrough device"))?;
        let machine = self
            .servers
            .find_by_id(server)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))?;
        let running = machine.status() == domain_servers::ServerStatus::Running;
        record.attach(server, running, hot_plug_supported)?;
        if let Some(provider_id) = machine.provider_id() {
            let gateway = Arc::clone(&self.gateway);
            let parity: &dyn NodeGatewayParity = gateway.as_ref();
            let kind = device_kind_name(record.kind());
            parity
                .attach_passthrough_device(machine.node_id(), provider_id, record.vendor_id(), kind)
                .await?;
        }
        self.passthrough.update(&record).await?;
        Ok(record)
    }

    // --- Node groups ---------------------------------------------------------

    /// Create a node group.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank name.
    pub async fn create_node_group(&self, name: String) -> Result<NodeGroup, DomainError> {
        let group = NodeGroup::new(NodeGroupId::new(), name)?;
        self.node_groups.create(&group).await?;
        Ok(group)
    }

    /// High availability for a server, when recorded.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn ha_for(&self, server: ServerId) -> Result<Option<HighAvailability>, DomainError> {
        self.availability.find_by_server(server).await
    }

    async fn audit_setting_change(
        &self,
        context: &AuditContext,
        key: &str,
        label: &str,
        changes: Vec<FieldChange>,
        properties: serde_json::Value,
    ) -> Result<(), DomainError> {
        if changes.is_empty() {
            return Ok(());
        }
        let subject = AuditSubject::new(
            SubjectType::PanelSetting,
            key.to_owned(),
            Some(label.to_owned()),
        )?;
        let draft = context
            .draft(AuditEvent::AdminSettingsUpdated, jiff::Timestamp::now())
            .with_outcome(AuditOutcome::Success)
            .with_subject(subject)
            .with_changes(changes)
            .with_properties(properties);
        self.audit.append(&draft).await?;
        Ok(())
    }
}

/// Seed the default template for every kind that has none.
///
/// # Errors
///
/// Propagates storage failures.
pub async fn ensure_default_email_templates(
    templates: &dyn EmailTemplateRepository,
) -> Result<Vec<EmailTemplate>, DomainError> {
    let stored = templates.list().await?;
    let mut all = stored.clone();
    for kind in EmailTemplateKind::all() {
        if !stored.iter().any(|template| template.kind() == kind) {
            let default = kind.default_template()?;
            templates.create(&default).await?;
            all.push(default);
        }
    }
    Ok(all)
}

/// The wire form of a passthrough device kind.
fn device_kind_name(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Gpu => "gpu",
        DeviceKind::Usb => "usb",
        DeviceKind::Other => "other",
    }
}

/// Reference a server group id type so the import stays used.
const _: fn(ServerGroupId) = |_| {};

/// Compare two secrets without short-circuiting on the first differing byte.
fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.is_empty() || left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}

/// Require an authenticated user context for an administrative action.
pub(crate) fn require_user_context(
    actor: impl Into<AuditContext>,
) -> Result<AuditContext, DomainError> {
    let context: AuditContext = actor.into();
    if context.user_id().is_none() {
        return Err(DomainError::Forbidden);
    }
    Ok(context)
}
