//! `PanelService`: panel identity, updates, certificates, support access,
//! database tools, universal search, multi-virtualization, license, cloud
//! setup, mail and template administration, and MCP keys.

use std::collections::BTreeMap;
use std::sync::Arc;

use domain_media::{IsoRepository, TemplateRepository};
use domain_networking::IpPoolRepository;
use domain_nodes::NodeRepository;
use domain_operations::{AuditLogEntry, AuditLogId, AuditLogKind, AuditLogRepository};
use domain_platform::{
    CertificateIssuer, CloudSetup, DatabaseMaintenance, EmailTemplate, EmailTemplateId,
    EmailTemplateKind, EmailTemplateRepository, HostInfo, LicenseInfo, McpKey, McpSettings,
    NodeGroupId, NodeVirtualization, PanelHost, PanelSetting, PanelSettingsRepository, SearchHit,
    SearchQuery, SearchableServer, ServiceState, SupportGrant, UpdateManifest, UpdateSource,
    VirtualizationKind, visible_servers,
};
use domain_servers::ServerRepository;
use domain_users::{PanelCertificate, UserRepository};
use leaf_kernel::cipher::SecretCipher;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, UserId};
use leaf_kernel::mail::{Mailer, OutgoingMail};
use serde::{Deserialize, Serialize};
use sha2::Digest as _;

/// The ports the panel-level use cases need.
pub struct PanelPorts {
    /// Host information and services.
    pub host: Arc<dyn PanelHost>,
    /// Update source.
    pub updates: Arc<dyn UpdateSource>,
    /// Certificate issuer.
    pub certificates: Arc<dyn CertificateIssuer>,
    /// Database maintenance.
    pub database: Arc<dyn DatabaseMaintenance>,
    /// Secret cipher for keys and private material.
    pub cipher: Arc<dyn SecretCipher>,
    /// Clock.
    pub clock: Arc<dyn Clock>,
    /// Outgoing mail transport.
    pub mailer: Arc<dyn Mailer>,
    /// User accounts, for mail and search.
    pub users: Arc<dyn UserRepository>,
    /// Nodes, for search.
    pub nodes: Arc<dyn NodeRepository>,
    /// Templates, for search and default selection.
    pub templates: Arc<dyn TemplateRepository>,
    /// ISOs, for search.
    pub isos: Arc<dyn IsoRepository>,
    /// IP pools, for search.
    pub ip_pools: Arc<dyn IpPoolRepository>,
    /// Audit log, for admin actions.
    pub logs: Arc<dyn AuditLogRepository>,
    /// Panel settings.
    pub settings: Arc<dyn PanelSettingsRepository>,
    /// Email templates.
    pub email_templates: Arc<dyn EmailTemplateRepository>,
    /// Servers, for search.
    pub servers: Arc<dyn ServerRepository>,
    /// HMAC key that verifies update packages.
    pub update_key: String,
}

/// Panel operations, notifications, and MCP use cases.
pub struct PanelService {
    host: Arc<dyn PanelHost>,
    updates: Arc<dyn UpdateSource>,
    certificates: Arc<dyn CertificateIssuer>,
    database: Arc<dyn DatabaseMaintenance>,
    cipher: Arc<dyn SecretCipher>,
    clock: Arc<dyn Clock>,
    mailer: Arc<dyn Mailer>,
    users: Arc<dyn UserRepository>,
    nodes: Arc<dyn NodeRepository>,
    templates: Arc<dyn TemplateRepository>,
    isos: Arc<dyn IsoRepository>,
    ip_pools: Arc<dyn IpPoolRepository>,
    logs: Arc<dyn AuditLogRepository>,
    settings: Arc<dyn PanelSettingsRepository>,
    email_templates: Arc<dyn EmailTemplateRepository>,
    servers: Arc<dyn ServerRepository>,
    update_key: String,
}

impl PanelService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(ports: PanelPorts) -> Self {
        Self {
            host: ports.host,
            updates: ports.updates,
            certificates: ports.certificates,
            database: ports.database,
            cipher: ports.cipher,
            clock: ports.clock,
            mailer: ports.mailer,
            users: ports.users,
            nodes: ports.nodes,
            templates: ports.templates,
            isos: ports.isos,
            ip_pools: ports.ip_pools,
            logs: ports.logs,
            settings: ports.settings,
            email_templates: ports.email_templates,
            servers: ports.servers,
            update_key: ports.update_key,
        }
    }

    // --- Panel identity ------------------------------------------------------

    /// The current instant, read through the service clock.
    #[must_use]
    pub fn now(&self) -> jiff::Timestamp {
        self.clock.now()
    }

    /// The panel hostname.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn panel_hostname(&self) -> Result<String, DomainError> {
        Ok(self.settings.find("panel.hostname").await?.map_or_else(
            || "panel.local".to_owned(),
            |setting| setting.value().to_owned(),
        ))
    }

    /// Change the panel hostname.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank hostname.
    pub async fn set_panel_hostname(
        &self,
        actor: UserId,
        hostname: String,
    ) -> Result<String, DomainError> {
        if hostname.trim().is_empty() {
            return Err(DomainError::validation("hostname", "blank"));
        }
        self.settings
            .save(&PanelSetting::new(
                "panel.hostname".to_owned(),
                hostname.clone(),
                false,
            )?)
            .await?;
        self.audit(actor, "change panel hostname", Some(hostname.clone()), true)
            .await?;
        Ok(hostname)
    }

    /// The host information.
    ///
    /// # Errors
    ///
    /// Propagates the host adapter failure.
    pub fn host_info(&self) -> Result<HostInfo, DomainError> {
        self.host.info()
    }

    /// Restart the panel services.
    ///
    /// # Errors
    ///
    /// Propagates the host adapter failure.
    pub async fn restart_services(&self, actor: UserId) -> Result<Vec<ServiceState>, DomainError> {
        let services = self.host.restart_services()?;
        self.audit(actor, "restart panel services", None, true)
            .await?;
        Ok(services)
    }

    // --- Updates -------------------------------------------------------------

    /// The current panel version.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn panel_version(&self) -> Result<String, DomainError> {
        Ok(self.settings.find("panel.version").await?.map_or_else(
            || env!("CARGO_PKG_VERSION").to_owned(),
            |setting| setting.value().to_owned(),
        ))
    }

    /// Check for an available update.
    ///
    /// # Errors
    ///
    /// Propagates the update source failure.
    pub async fn check_update(&self) -> Result<Option<UpdateManifest>, DomainError> {
        self.updates.latest().await
    }

    /// Apply the available update after verifying its signature.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the signature does not verify
    /// and [`DomainError::NotFound`] when no update is available.
    pub async fn apply_update(&self, actor: UserId) -> Result<String, DomainError> {
        let manifest = self
            .updates
            .latest()
            .await?
            .ok_or_else(|| DomainError::not_found("update"))?;
        self.set_update_running(true).await?;
        if let Err(error) = manifest.verify(&self.update_key) {
            self.set_update_running(false).await?;
            self.audit(actor, "apply update", Some(manifest.version), false)
                .await?;
            return Err(error);
        }
        if let Err(error) = self.host.apply_update(&manifest.version, &manifest.payload) {
            self.set_update_running(false).await?;
            self.audit(actor, "apply update", Some(manifest.version), false)
                .await?;
            return Err(error);
        }
        self.settings
            .save(&PanelSetting::new(
                "panel.version".to_owned(),
                manifest.version.clone(),
                false,
            )?)
            .await?;
        self.set_update_running(false).await?;
        self.audit(actor, "apply update", Some(manifest.version.clone()), true)
            .await?;
        // The restart runs detached so this response is sent first; the
        // version, maintenance flag, and audit are already recorded.
        self.host.schedule_restart()?;
        Ok(manifest.version)
    }

    async fn set_update_running(&self, running: bool) -> Result<(), DomainError> {
        self.settings
            .save(&PanelSetting::new(
                "panel.update_running".to_owned(),
                running.to_string(),
                false,
            )?)
            .await
    }

    // --- SSL certificates ----------------------------------------------------

    /// The installed panel certificate, without its key.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn panel_certificate(&self) -> Result<Option<PanelCertificate>, DomainError> {
        let Some(setting) = self.settings.find("panel.ssl_certificate").await? else {
            return Ok(None);
        };
        serde_json::from_str(setting.value())
            .map(Some)
            .map_err(|error| DomainError::validation("certificate", error.to_string()))
    }

    /// Install a certificate and key; the key is encrypted before storage.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for blank fields and the cipher's
    /// failure.
    pub async fn install_certificate(
        &self,
        actor: UserId,
        domain: String,
        certificate_pem: String,
        private_key: String,
        issuer: String,
        expires_at: jiff::Timestamp,
    ) -> Result<PanelCertificate, DomainError> {
        let ciphertext = self.cipher.encrypt(&private_key)?;
        let certificate = PanelCertificate::new(
            domain,
            certificate_pem,
            ciphertext,
            issuer,
            expires_at,
            false,
        )?;
        self.save_certificate(actor, &certificate).await?;
        Ok(certificate)
    }

    /// Issue and install a self-signed or Let's Encrypt certificate.
    ///
    /// # Errors
    ///
    /// Propagates the issuer and cipher failures.
    pub async fn issue_certificate(
        &self,
        actor: UserId,
        domain: String,
        lets_encrypt: bool,
    ) -> Result<PanelCertificate, DomainError> {
        let issued = if lets_encrypt {
            self.certificates.issue_lets_encrypt(&domain).await?
        } else {
            self.certificates.issue_self_signed(&domain).await?
        };
        let ciphertext = self.cipher.encrypt(&issued.private_key_pem)?;
        let certificate = PanelCertificate::new(
            domain,
            issued.certificate_pem,
            ciphertext,
            issued.issuer,
            issued.expires_at,
            issued.self_signed,
        )?;
        self.save_certificate(actor, &certificate).await?;
        Ok(certificate)
    }

    async fn save_certificate(
        &self,
        actor: UserId,
        certificate: &PanelCertificate,
    ) -> Result<(), DomainError> {
        let value = serde_json::to_string(certificate)
            .map_err(|error| DomainError::validation("certificate", error.to_string()))?;
        self.settings
            .save(&PanelSetting::new(
                "panel.ssl_certificate".to_owned(),
                value,
                false,
            )?)
            .await?;
        self.audit(
            actor,
            "install ssl certificate",
            Some(certificate.domain().to_owned()),
            true,
        )
        .await
    }

    // --- Support access ------------------------------------------------------

    /// The current support access grant.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn support_access(&self) -> Result<Option<SupportGrant>, DomainError> {
        let Some(setting) = self.settings.find("panel.support_access").await? else {
            return Ok(None);
        };
        serde_json::from_str(setting.value())
            .map(Some)
            .map_err(|error| DomainError::validation("support_access", error.to_string()))
    }

    /// Grant timed support access, returning the grant and its one-time token.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a non-positive duration.
    pub async fn grant_support_access(
        &self,
        actor: UserId,
        hours: u32,
    ) -> Result<(SupportGrant, String), DomainError> {
        if hours == 0 {
            return Err(DomainError::validation("hours", "must be positive"));
        }
        let expires_at = self.clock.now() + jiff::SignedDuration::from_hours(i64::from(hours));
        let token = uuid::Uuid::new_v4().simple().to_string();
        let grant = SupportGrant::new(expires_at).with_token_hash(token_hash(&token));
        let value = serde_json::to_string(&grant)
            .map_err(|error| DomainError::validation("support_access", error.to_string()))?;
        self.settings
            .save(&PanelSetting::new(
                "panel.support_access".to_owned(),
                value,
                false,
            )?)
            .await?;
        self.audit(actor, "grant support access", None, true)
            .await?;
        Ok((grant, token))
    }

    /// Whether `token` authenticates the support identity while the grant is
    /// active.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn verify_support_token(&self, token: &str) -> Result<bool, DomainError> {
        let Some(grant) = self.support_access().await? else {
            return Ok(false);
        };
        Ok(grant.is_active(self.clock.now())
            && grant
                .token_hash()
                .is_some_and(|hash| hash == token_hash(token)))
    }

    /// Revoke support access.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when no grant exists.
    pub async fn revoke_support_access(&self, actor: UserId) -> Result<SupportGrant, DomainError> {
        let mut grant = self
            .support_access()
            .await?
            .ok_or_else(|| DomainError::not_found("support access"))?;
        grant.revoke();
        let value = serde_json::to_string(&grant)
            .map_err(|error| DomainError::validation("support_access", error.to_string()))?;
        self.settings
            .save(&PanelSetting::new(
                "panel.support_access".to_owned(),
                value,
                false,
            )?)
            .await?;
        self.audit(actor, "revoke support access", None, true)
            .await?;
        Ok(grant)
    }

    // --- Database tools ------------------------------------------------------

    /// Back up the panel database.
    ///
    /// # Errors
    ///
    /// Propagates the adapter failure.
    pub async fn backup_database(&self, actor: UserId) -> Result<Vec<u8>, DomainError> {
        let bytes = self.database.backup().await?;
        self.audit(actor, "backup panel database", None, true)
            .await?;
        Ok(bytes)
    }

    /// Restore the panel database from a backup.
    ///
    /// # Errors
    ///
    /// Propagates the adapter failure.
    pub async fn restore_database(
        &self,
        actor: UserId,
        backup: Vec<u8>,
    ) -> Result<(), DomainError> {
        self.database.restore(&backup).await?;
        self.audit(actor, "restore panel database", None, true)
            .await?;
        Ok(())
    }

    /// Repair the panel database.
    ///
    /// # Errors
    ///
    /// Propagates the adapter failure.
    pub async fn repair_database(&self, actor: UserId) -> Result<String, DomainError> {
        let result = self.database.repair().await?;
        self.audit(actor, "repair panel database", Some(result.clone()), true)
            .await?;
        Ok(result)
    }

    // --- Universal search ----------------------------------------------------

    /// Search across records the actor may see.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn search(
        &self,
        actor: UserId,
        actor_is_admin: bool,
        text: &str,
    ) -> Result<Vec<SearchHit>, DomainError> {
        let query = SearchQuery {
            text: text.to_owned(),
            actor,
            actor_is_admin,
        };
        let mut hits = Vec::new();
        let needle = text.to_lowercase();

        let servers: Vec<SearchableServer> = self
            .servers
            .list()
            .await?
            .into_iter()
            .map(|server| SearchableServer {
                id: server.id(),
                owner: server.owner_id(),
                name: server.name().to_owned(),
            })
            .collect();
        hits.extend(visible_servers(&query, &servers));

        if actor_is_admin {
            for node in self.nodes.list().await? {
                if node.name().to_lowercase().contains(&needle) {
                    hits.push(SearchHit {
                        kind: "node".to_owned(),
                        id: node.id().to_string(),
                        label: node.name().to_owned(),
                    });
                }
            }
            for user in self.users.list().await? {
                if user.email().as_str().to_lowercase().contains(&needle) {
                    hits.push(SearchHit {
                        kind: "user".to_owned(),
                        id: user.id().to_string(),
                        label: user.email().as_str().to_owned(),
                    });
                }
            }
            for template in self.templates.list().await? {
                if template.name().to_lowercase().contains(&needle) {
                    hits.push(SearchHit {
                        kind: "template".to_owned(),
                        id: template.id().to_string(),
                        label: template.name().to_owned(),
                    });
                }
            }
            for iso in self.isos.list().await? {
                if iso.name().to_lowercase().contains(&needle) {
                    hits.push(SearchHit {
                        kind: "iso".to_owned(),
                        id: iso.id().to_string(),
                        label: iso.name().to_owned(),
                    });
                }
            }
            for pool in self.ip_pools.list().await? {
                for ip in pool.addresses() {
                    if ip.address().to_string().contains(&needle) {
                        hits.push(SearchHit {
                            kind: "ip".to_owned(),
                            id: ip.id().to_string(),
                            label: ip.address().to_string(),
                        });
                    }
                }
            }
        }

        Ok(hits)
    }

    // --- Multi-virtualization ------------------------------------------------

    /// The virtualization kinds configured on a node.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn node_virtualization(
        &self,
        node: NodeId,
    ) -> Result<NodeVirtualization, DomainError> {
        let key = format!("panel.node.{node}.virtualization");
        let Some(setting) = self.settings.find(&key).await? else {
            let mut all = NodeVirtualization::default();
            all.set_kinds(VirtualizationKind::all());
            return Ok(all);
        };
        let kinds: Vec<VirtualizationKind> = serde_json::from_str(setting.value())
            .map_err(|error| DomainError::validation("kinds", error.to_string()))?;
        let mut config = NodeVirtualization::default();
        config.set_kinds(kinds);
        Ok(config)
    }

    /// Configure the virtualization kinds a node serves.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when no kind is configured.
    pub async fn set_node_virtualization(
        &self,
        actor: UserId,
        node: NodeId,
        kinds: Vec<VirtualizationKind>,
    ) -> Result<NodeVirtualization, DomainError> {
        if kinds.is_empty() {
            return Err(DomainError::validation(
                "kinds",
                "at least one kind is required",
            ));
        }
        let mut config = NodeVirtualization::default();
        config.set_kinds(kinds);
        let list: Vec<VirtualizationKind> = config.kinds().iter().copied().collect();
        let value = serde_json::to_string(&list)
            .map_err(|error| DomainError::validation("kinds", error.to_string()))?;
        self.settings
            .save(&PanelSetting::new(
                format!("panel.node.{node}.virtualization"),
                value,
                false,
            )?)
            .await?;
        self.audit(
            actor,
            "configure node virtualization",
            Some(node.to_string()),
            true,
        )
        .await?;
        Ok(config)
    }

    // --- License -------------------------------------------------------------

    /// The panel license state.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn license(&self) -> Result<LicenseInfo, DomainError> {
        let Some(setting) = self.settings.find("panel.license").await? else {
            return Ok(LicenseInfo::new(true, None, BTreeMap::new()));
        };
        let stored: StoredLicense = serde_json::from_str(setting.value())
            .map_err(|error| DomainError::validation("license", error.to_string()))?;
        Ok(LicenseInfo::new(
            stored.valid,
            stored.expires_at,
            stored.limits,
        ))
    }

    /// Store a license report.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn save_license(
        &self,
        actor: UserId,
        valid: bool,
        expires_at: Option<jiff::Timestamp>,
        limits: BTreeMap<String, String>,
    ) -> Result<LicenseInfo, DomainError> {
        let stored = StoredLicense {
            valid,
            expires_at,
            limits: limits.clone(),
        };
        let value = serde_json::to_string(&stored)
            .map_err(|error| DomainError::validation("license", error.to_string()))?;
        self.settings
            .save(&PanelSetting::new(
                "panel.license".to_owned(),
                value,
                false,
            )?)
            .await?;
        self.audit(actor, "save license", None, true).await?;
        Ok(LicenseInfo::new(valid, expires_at, limits))
    }

    // --- Cloud setup ---------------------------------------------------------

    /// The saved cloud setup, when configured.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn cloud_setup(&self) -> Result<Option<CloudSetup>, DomainError> {
        let Some(setting) = self.settings.find("panel.cloud_setup").await? else {
            return Ok(None);
        };
        serde_json::from_str(setting.value())
            .map(Some)
            .map_err(|error| DomainError::validation("cloud_setup", error.to_string()))
    }

    /// Save the cloud setup.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for a blank region.
    pub async fn save_cloud_setup(
        &self,
        actor: UserId,
        region: String,
        node_group: NodeGroupId,
        default_template_ids: Vec<uuid::Uuid>,
    ) -> Result<CloudSetup, DomainError> {
        let setup = CloudSetup::new(region, node_group, default_template_ids)?;
        let value = serde_json::to_string(&setup)
            .map_err(|error| DomainError::validation("cloud_setup", error.to_string()))?;
        self.settings
            .save(&PanelSetting::new(
                "panel.cloud_setup".to_owned(),
                value,
                false,
            )?)
            .await?;
        self.audit(
            actor,
            "save cloud setup",
            Some(setup.region().to_owned()),
            true,
        )
        .await?;
        Ok(setup)
    }

    /// The default template for new servers, from the cloud setup.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn default_template_id(&self) -> Result<Option<uuid::Uuid>, DomainError> {
        Ok(self
            .cloud_setup()
            .await?
            .and_then(|setup| setup.default_template_ids().first().copied()))
    }

    // --- Notifications -------------------------------------------------------

    /// Seed the default template for every kind that has none.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn ensure_email_templates(&self) -> Result<Vec<EmailTemplate>, DomainError> {
        let stored = self.email_templates.list().await?;
        let mut templates = stored.clone();
        for kind in EmailTemplateKind::all() {
            if !stored.iter().any(|template| template.kind() == kind) {
                let default = kind.default_template()?;
                self.email_templates.create(&default).await?;
                templates.push(default);
            }
        }
        Ok(templates)
    }

    /// Edit an email template.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown template and
    /// [`DomainError::Validation`] for blank fields.
    pub async fn update_email_template(
        &self,
        id: EmailTemplateId,
        subject: String,
        body: String,
    ) -> Result<EmailTemplate, DomainError> {
        let mut template = self
            .email_templates
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("email template"))?;
        template.edit(subject, body)?;
        self.email_templates.update(&template).await?;
        Ok(template)
    }

    /// Reset an email template to its default text.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown template.
    pub async fn reset_email_template(
        &self,
        id: EmailTemplateId,
    ) -> Result<EmailTemplate, DomainError> {
        let mut template = self
            .email_templates
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("email template"))?;
        template.reset_to_default();
        self.email_templates.update(&template).await?;
        Ok(template)
    }

    /// Send a message to one user or to every user.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown user and propagates
    /// mail failures.
    pub async fn send_mail(
        &self,
        actor: UserId,
        user_id: Option<UserId>,
        subject: String,
        body: String,
    ) -> Result<usize, DomainError> {
        let recipients = match user_id {
            Some(id) => vec![
                self.users
                    .find_by_id(id)
                    .await?
                    .ok_or_else(|| DomainError::not_found("user"))?,
            ],
            None => self.users.list().await?,
        };
        let mut sent = 0;
        for user in recipients {
            let mail = OutgoingMail::new(
                user.email().as_str().to_owned(),
                subject.clone(),
                body.clone(),
            )?;
            self.mailer.send(&mail).await?;
            sent += 1;
        }
        self.audit(actor, "send mail", user_id.map(|id| id.to_string()), true)
            .await?;
        Ok(sent)
    }

    /// Send a test message through the configured transport.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when no mail settings exist and
    /// propagates the transport failure.
    pub async fn test_email_transport(&self) -> Result<(), DomainError> {
        let settings = self
            .settings
            .load_email_settings()
            .await?
            .ok_or_else(|| DomainError::not_found("email settings"))?;
        let mail = OutgoingMail::new(
            settings.from_address().to_owned(),
            "Leaf test message".to_owned(),
            "This is a test message from your Leaf panel.".to_owned(),
        )?;
        self.mailer.send(&mail).await
    }

    // --- MCP -----------------------------------------------------------------

    /// The MCP configuration.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn mcp_settings(&self) -> Result<McpSettings, DomainError> {
        let Some(setting) = self.settings.find("mcp.settings").await? else {
            return Ok(McpSettings::default());
        };
        serde_json::from_str(setting.value())
            .map_err(|error| DomainError::validation("mcp", error.to_string()))
    }

    async fn save_mcp_settings(&self, settings: &McpSettings) -> Result<(), DomainError> {
        let value = serde_json::to_string(settings)
            .map_err(|error| DomainError::validation("mcp", error.to_string()))?;
        self.settings
            .save(&PanelSetting::new("mcp.settings".to_owned(), value, false)?)
            .await
    }

    /// Enable or disable the MCP server globally.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn set_mcp_enabled(
        &self,
        actor: UserId,
        enabled: bool,
    ) -> Result<McpSettings, DomainError> {
        let mut settings = self.mcp_settings().await?;
        settings.set_enabled(enabled);
        self.save_mcp_settings(&settings).await?;
        self.audit(
            actor,
            if enabled { "enable mcp" } else { "disable mcp" },
            None,
            true,
        )
        .await?;
        Ok(settings)
    }

    /// Generate an MCP key with an explicit tool allowlist.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] for an empty tool list.
    pub async fn create_mcp_key(
        &self,
        actor: UserId,
        owner: UserId,
        tools: Vec<String>,
    ) -> Result<(McpKey, String), DomainError> {
        let key_id = format!("mcp_{}", uuid::Uuid::now_v7().simple());
        let secret = format!("mcp_secret_{}", uuid::Uuid::now_v7().simple());
        let hash = hex::encode(sha2::Sha256::digest(secret.as_bytes()));
        let key = McpKey::new(key_id, hash, owner, tools)?;
        let mut settings = self.mcp_settings().await?;
        settings.add_key(key.clone())?;
        self.save_mcp_settings(&settings).await?;
        self.audit(actor, "create mcp key", Some(key.key_id().to_owned()), true)
            .await?;
        Ok((key, secret))
    }

    /// Rotate an MCP key's secret.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown key.
    pub async fn rotate_mcp_key(&self, actor: UserId, key_id: &str) -> Result<String, DomainError> {
        let mut settings = self.mcp_settings().await?;
        let existing = settings
            .key(key_id)
            .cloned()
            .ok_or_else(|| DomainError::not_found("mcp key"))?;
        let secret = format!("mcp_secret_{}", uuid::Uuid::now_v7().simple());
        let hash = hex::encode(sha2::Sha256::digest(secret.as_bytes()));
        let rotated = McpKey::new(
            existing.key_id().to_owned(),
            hash,
            existing.owner(),
            existing.tools().iter().cloned(),
        )?;
        settings.replace_key(rotated)?;
        self.save_mcp_settings(&settings).await?;
        self.audit(actor, "rotate mcp key", Some(key_id.to_owned()), true)
            .await?;
        Ok(secret)
    }

    /// Revoke an MCP key.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown key.
    pub async fn revoke_mcp_key(&self, actor: UserId, key_id: &str) -> Result<(), DomainError> {
        let mut settings = self.mcp_settings().await?;
        settings.revoke_key(key_id)?;
        self.save_mcp_settings(&settings).await?;
        self.audit(actor, "revoke mcp key", Some(key_id.to_owned()), true)
            .await?;
        Ok(())
    }

    /// Authorize an MCP tool call.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Conflict`] when MCP is disabled,
    /// [`DomainError::Forbidden`] for an unknown or revoked key, and
    /// [`DomainError::Validation`] for an unlisted tool.
    pub async fn authorize_mcp_tool(&self, key_id: &str, tool: &str) -> Result<(), DomainError> {
        self.mcp_settings().await?.authorize_tool(key_id, tool)
    }

    async fn audit(
        &self,
        actor: UserId,
        action: &str,
        subject: Option<String>,
        success: bool,
    ) -> Result<(), DomainError> {
        let entry = AuditLogEntry::new(
            AuditLogId::new(),
            AuditLogKind::Admin,
            Some(actor),
            action.to_owned(),
            subject,
            serde_json::json!({}),
            success,
            self.clock.now(),
        )?;
        self.logs.append(&entry).await
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredLicense {
    valid: bool,
    expires_at: Option<jiff::Timestamp>,
    limits: BTreeMap<String, String>,
}

/// SHA-256 hex of a support token.
fn token_hash(token: &str) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(token.as_bytes()))
}
