//! `PanelService`: panel identity, updates, certificates, support access,
//! database tools, universal search, multi-virtualization, license, cloud
//! setup, and mail and template administration.

use domain_audit::{
    AuditContext, AuditEvent, AuditOutcome, AuditSink, AuditSubject, FieldChange, SubjectType,
};
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::require_user_context;
use domain_media::{IsoRepository, TemplateRepository};
use domain_networking::IpPoolRepository;
use domain_nodes::NodeRepository;
use domain_platform::PanelCertificate;
use domain_platform::{
    CertificateIssuer, CloudSetup, DatabaseMaintenance, EmailTemplate, EmailTemplateId,
    EmailTemplateKind, EmailTemplateRepository, HostInfo, LicenseInfo, NodeGroupId,
    NodeVirtualization, PanelHost, PanelSetting, PanelSettingsRepository, SearchHit, SearchQuery,
    SearchableServer, ServiceState, SupportGrant, UpdateManifest, UpdateSource, VirtualizationKind,
    visible_servers,
};
use domain_servers::ServerRepository;
use domain_users::UserRepository;
use leaf_kernel::cipher::SecretCipher;
use leaf_kernel::clock::Clock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, UserId};
use leaf_kernel::mail::{Mailer, OutgoingMail};
use serde::{Deserialize, Serialize};
use serde_json::json;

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
    /// Panel settings.
    pub settings: Arc<dyn PanelSettingsRepository>,
    /// Email templates.
    pub email_templates: Arc<dyn EmailTemplateRepository>,
    /// Servers, for search.
    pub servers: Arc<dyn ServerRepository>,
    /// HMAC key that verifies update packages.
    pub update_key: String,
    /// Audit sink for administrator actions.
    pub audit: Arc<dyn AuditSink>,
}

/// Panel operations and notifications use cases.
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
    settings: Arc<dyn PanelSettingsRepository>,
    email_templates: Arc<dyn EmailTemplateRepository>,
    servers: Arc<dyn ServerRepository>,
    update_key: String,
    audit: Arc<dyn AuditSink>,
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
            settings: ports.settings,
            email_templates: ports.email_templates,
            servers: ports.servers,
            update_key: ports.update_key,
            audit: ports.audit,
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
    /// Returns [`DomainError::Validation`] for a blank hostname,
    /// [`DomainError::Forbidden`] for a non-user actor, and propagates storage
    /// or audit failures.
    pub async fn set_panel_hostname(
        &self,
        actor: impl Into<AuditContext>,
        hostname: String,
    ) -> Result<String, DomainError> {
        if hostname.trim().is_empty() {
            return Err(DomainError::validation("hostname", "blank"));
        }
        let context = require_user_context(actor)?;
        let previous = self.panel_hostname().await?;
        self.settings
            .save(&PanelSetting::new(
                "panel.hostname".to_owned(),
                hostname.clone(),
                false,
            )?)
            .await?;
        if let Some(change) = FieldChange::diff(
            "hostname",
            Some(json!(previous)),
            Some(json!(hostname.clone())),
        ) {
            let draft = context
                .draft(AuditEvent::AdminHostnameChanged, self.clock.now())
                .with_outcome(AuditOutcome::Success)
                .with_subject(panel_setting_subject("panel.hostname", "Panel hostname")?)
                .with_changes(vec![change])
                .with_properties(json!({ "hostname": hostname.clone() }));
            self.audit.append(&draft).await?;
        }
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
    /// Returns [`DomainError::Forbidden`] for a non-user actor and propagates
    /// the host adapter or audit failure.
    pub async fn restart_services(
        &self,
        actor: impl Into<AuditContext>,
    ) -> Result<Vec<ServiceState>, DomainError> {
        let context = require_user_context(actor)?;
        let services = self.host.restart_services()?;
        let names: Vec<&str> = services
            .iter()
            .map(|service| service.name.as_str())
            .collect();
        let draft = context
            .draft(AuditEvent::AdminServicesRestarted, self.clock.now())
            .with_outcome(AuditOutcome::Success)
            .with_properties(json!({ "services": names }));
        self.audit.append(&draft).await?;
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
    /// Returns [`DomainError::Validation`] when the signature does not verify,
    /// [`DomainError::NotFound`] when no update is available,
    /// [`DomainError::Forbidden`] for a non-user actor, and propagates the host
    /// adapter or audit failure.
    pub async fn apply_update(
        &self,
        actor: impl Into<AuditContext>,
    ) -> Result<String, DomainError> {
        let context = require_user_context(actor)?;
        let Some(manifest) = self.updates.latest().await? else {
            self.audit_update(
                &context,
                AuditOutcome::Failure,
                Vec::new(),
                json!({ "reason": "no update available" }),
            )
            .await?;
            return Err(DomainError::not_found("update"));
        };
        self.set_update_running(true).await?;
        if let Err(error) = manifest.verify(&self.update_key) {
            self.set_update_running(false).await?;
            self.audit_update(
                &context,
                AuditOutcome::Failure,
                Vec::new(),
                json!({ "version": manifest.version.clone(), "reason": error.to_string() }),
            )
            .await?;
            return Err(error);
        }
        if let Err(error) = self.host.apply_update(&manifest.version, &manifest.payload) {
            self.set_update_running(false).await?;
            self.audit_update(
                &context,
                AuditOutcome::Failure,
                Vec::new(),
                json!({ "version": manifest.version.clone(), "reason": error.to_string() }),
            )
            .await?;
            return Err(error);
        }
        let previous = self.panel_version().await?;
        self.settings
            .save(&PanelSetting::new(
                "panel.version".to_owned(),
                manifest.version.clone(),
                false,
            )?)
            .await?;
        self.set_update_running(false).await?;
        let changes: Vec<FieldChange> = FieldChange::diff(
            "version",
            Some(json!(previous)),
            Some(json!(manifest.version.clone())),
        )
        .into_iter()
        .collect();
        self.audit_update(
            &context,
            AuditOutcome::Success,
            changes,
            json!({ "version": manifest.version.clone() }),
        )
        .await?;
        // The restart runs detached so this response is sent first; the
        // version, maintenance flag, and audit are already recorded.
        self.host.schedule_restart()?;
        Ok(manifest.version)
    }

    async fn audit_update(
        &self,
        context: &AuditContext,
        outcome: AuditOutcome,
        changes: Vec<FieldChange>,
        properties: serde_json::Value,
    ) -> Result<(), DomainError> {
        let draft = context
            .draft(AuditEvent::AdminUpdateApplied, self.clock.now())
            .with_outcome(outcome)
            .with_subject(panel_setting_subject("panel.version", "Panel version")?)
            .with_changes(changes)
            .with_properties(properties);
        self.audit.append(&draft).await?;
        Ok(())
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
    /// Returns [`DomainError::Validation`] for blank fields,
    /// [`DomainError::Forbidden`] for a non-user actor, and propagates the
    /// cipher, storage, or audit failure.
    pub async fn install_certificate(
        &self,
        actor: impl Into<AuditContext>,
        domain: String,
        certificate_pem: String,
        private_key: String,
        issuer: String,
        expires_at: jiff::Timestamp,
    ) -> Result<PanelCertificate, DomainError> {
        let context = require_user_context(actor)?;
        let ciphertext = self.cipher.encrypt(&private_key)?;
        let certificate = PanelCertificate::new(
            domain,
            certificate_pem,
            ciphertext,
            issuer,
            expires_at,
            false,
        )?;
        self.save_certificate(&context, &certificate).await?;
        Ok(certificate)
    }

    /// Issue and install a self-signed or Let's Encrypt certificate.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a non-user actor and propagates
    /// the issuer, cipher, storage, or audit failure.
    pub async fn issue_certificate(
        &self,
        actor: impl Into<AuditContext>,
        domain: String,
        lets_encrypt: bool,
    ) -> Result<PanelCertificate, DomainError> {
        let context = require_user_context(actor)?;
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
        self.save_certificate(&context, &certificate).await?;
        Ok(certificate)
    }

    async fn save_certificate(
        &self,
        context: &AuditContext,
        certificate: &PanelCertificate,
    ) -> Result<(), DomainError> {
        let previous = self.panel_certificate().await?;
        let value = serde_json::to_string(certificate)
            .map_err(|error| DomainError::validation("certificate", error.to_string()))?;
        self.settings
            .save(&PanelSetting::new(
                "panel.ssl_certificate".to_owned(),
                value,
                false,
            )?)
            .await?;
        let changes: Vec<FieldChange> = [
            FieldChange::diff(
                "domain",
                previous.as_ref().map(|stored| json!(stored.domain())),
                Some(json!(certificate.domain())),
            ),
            FieldChange::diff(
                "issuer",
                previous.as_ref().map(|stored| json!(stored.issuer())),
                Some(json!(certificate.issuer())),
            ),
            FieldChange::diff(
                "expires_at",
                previous
                    .as_ref()
                    .map(|stored| json!(stored.expires_at().to_string())),
                Some(json!(certificate.expires_at().to_string())),
            ),
            FieldChange::diff(
                "self_signed",
                previous
                    .as_ref()
                    .map(|stored| json!(stored.is_self_signed())),
                Some(json!(certificate.is_self_signed())),
            ),
        ]
        .into_iter()
        .flatten()
        .collect();
        if !changes.is_empty() {
            let draft = context
                .draft(AuditEvent::AdminCertificateInstalled, self.clock.now())
                .with_outcome(AuditOutcome::Success)
                .with_subject(panel_setting_subject(
                    "panel.ssl_certificate",
                    "Panel TLS certificate",
                )?)
                .with_changes(changes)
                .with_properties(json!({
                    "domain": certificate.domain(),
                    "issuer": certificate.issuer(),
                    "self_signed": certificate.is_self_signed(),
                }));
            self.audit.append(&draft).await?;
        }
        Ok(())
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
    /// Returns [`DomainError::Validation`] for a non-positive duration,
    /// [`DomainError::Forbidden`] for a non-user actor, and propagates storage
    /// or audit failures.
    pub async fn grant_support_access(
        &self,
        actor: impl Into<AuditContext>,
        hours: u32,
    ) -> Result<(SupportGrant, String), DomainError> {
        if hours == 0 {
            return Err(DomainError::validation("hours", "must be positive"));
        }
        let context = require_user_context(actor)?;
        let previous = self.support_access().await?;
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
        let changes: Vec<FieldChange> = FieldChange::diff(
            "expires_at",
            previous
                .as_ref()
                .map(|stored| json!(stored.expires_at().to_string())),
            Some(json!(expires_at.to_string())),
        )
        .into_iter()
        .collect();
        let draft = context
            .draft(AuditEvent::AdminSupportAccessGranted, self.clock.now())
            .with_outcome(AuditOutcome::Success)
            .with_subject(panel_setting_subject(
                "panel.support_access",
                "Support access",
            )?)
            .with_changes(changes)
            .with_properties(json!({
                "hours": hours,
                "expires_at": expires_at.to_string(),
            }));
        self.audit.append(&draft).await?;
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
    /// Returns [`DomainError::NotFound`] when no grant exists,
    /// [`DomainError::Forbidden`] for a non-user actor, and propagates storage
    /// or audit failures.
    pub async fn revoke_support_access(
        &self,
        actor: impl Into<AuditContext>,
    ) -> Result<SupportGrant, DomainError> {
        let context = require_user_context(actor)?;
        let mut grant = self
            .support_access()
            .await?
            .ok_or_else(|| DomainError::not_found("support access"))?;
        let was_revoked = grant.is_revoked();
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
        let changes: Vec<FieldChange> =
            FieldChange::diff("revoked", Some(json!(was_revoked)), Some(json!(true)))
                .into_iter()
                .collect();
        let draft = context
            .draft(AuditEvent::AdminSupportAccessRevoked, self.clock.now())
            .with_outcome(AuditOutcome::Success)
            .with_subject(panel_setting_subject(
                "panel.support_access",
                "Support access",
            )?)
            .with_changes(changes)
            .with_properties(json!({ "expires_at": grant.expires_at().to_string() }));
        self.audit.append(&draft).await?;
        Ok(grant)
    }

    // --- Database tools ------------------------------------------------------

    /// Back up the panel database.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a non-user actor and propagates
    /// the adapter or audit failure.
    pub async fn backup_database(
        &self,
        actor: impl Into<AuditContext>,
    ) -> Result<Vec<u8>, DomainError> {
        let context = require_user_context(actor)?;
        let bytes = self.database.backup().await?;
        let draft = context
            .draft(AuditEvent::AdminDatabaseBackedUp, self.clock.now())
            .with_outcome(AuditOutcome::Success)
            .with_subject(panel_database_subject()?)
            .with_properties(json!({ "bytes": bytes.len() }));
        self.audit.append(&draft).await?;
        Ok(bytes)
    }

    /// Restore the panel database from a backup.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a non-user actor and propagates
    /// the adapter or audit failure.
    pub async fn restore_database(
        &self,
        actor: impl Into<AuditContext>,
        backup: Vec<u8>,
    ) -> Result<(), DomainError> {
        let context = require_user_context(actor)?;
        self.database.restore(&backup).await?;
        let draft = context
            .draft(AuditEvent::AdminDatabaseRestored, self.clock.now())
            .with_outcome(AuditOutcome::Success)
            .with_subject(panel_database_subject()?)
            .with_properties(json!({ "bytes": backup.len() }));
        self.audit.append(&draft).await?;
        Ok(())
    }

    /// Repair the panel database.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Forbidden`] for a non-user actor and propagates
    /// the adapter or audit failure.
    pub async fn repair_database(
        &self,
        actor: impl Into<AuditContext>,
    ) -> Result<String, DomainError> {
        let context = require_user_context(actor)?;
        let result = self.database.repair().await?;
        let draft = context
            .draft(AuditEvent::AdminDatabaseRepaired, self.clock.now())
            .with_outcome(AuditOutcome::Success)
            .with_subject(panel_database_subject()?)
            .with_properties(json!({ "result": result.clone() }));
        self.audit.append(&draft).await?;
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
            .map(|server| {
                let owner = match server.owner() {
                    domain_servers::ServerOwner::User(id) => id,
                    domain_servers::ServerOwner::Organization(_) if actor_is_admin => actor,
                    domain_servers::ServerOwner::Organization(_) => UserId::new(),
                };
                SearchableServer {
                    id: server.id(),
                    owner,
                    name: server.name().to_owned(),
                }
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
    /// Returns [`DomainError::Validation`] when no kind is configured,
    /// [`DomainError::Forbidden`] for a non-user actor, and propagates storage
    /// or audit failures.
    pub async fn set_node_virtualization(
        &self,
        actor: impl Into<AuditContext>,
        node: NodeId,
        kinds: Vec<VirtualizationKind>,
    ) -> Result<NodeVirtualization, DomainError> {
        if kinds.is_empty() {
            return Err(DomainError::validation(
                "kinds",
                "at least one kind is required",
            ));
        }
        let context = require_user_context(actor)?;
        let previous = self.node_virtualization(node).await?;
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
        let previous_kinds: Vec<&str> = previous
            .kinds()
            .iter()
            .map(VirtualizationKind::as_str)
            .collect();
        let new_kinds: Vec<&str> = list.iter().map(VirtualizationKind::as_str).collect();
        let previous_value = json!(previous_kinds);
        let new_value = json!(new_kinds);
        if let Some(change) =
            FieldChange::diff("kinds", Some(previous_value), Some(new_value.clone()))
        {
            let draft = context
                .draft(
                    AuditEvent::AdminNodeVirtualizationConfigured,
                    self.clock.now(),
                )
                .with_outcome(AuditOutcome::Success)
                .with_node(node)
                .with_subject(AuditSubject::node(node, None))
                .with_changes(vec![change])
                .with_properties(json!({ "kinds": new_value }));
            self.audit.append(&draft).await?;
        }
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
    /// Returns [`DomainError::Forbidden`] for a non-user actor and propagates
    /// storage or audit failures.
    pub async fn save_license(
        &self,
        actor: impl Into<AuditContext>,
        valid: bool,
        expires_at: Option<jiff::Timestamp>,
        limits: BTreeMap<String, String>,
    ) -> Result<LicenseInfo, DomainError> {
        let context = require_user_context(actor)?;
        let previous = self.license().await?;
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
        let previous_expiry = previous.expires_at().map(|at| at.to_string());
        let new_expiry = expires_at.map(|at| at.to_string());
        let changes: Vec<FieldChange> = [
            FieldChange::diff(
                "valid",
                Some(json!(previous.is_valid())),
                Some(json!(valid)),
            ),
            FieldChange::diff(
                "expires_at",
                Some(json!(previous_expiry)),
                Some(json!(new_expiry.clone())),
            ),
            FieldChange::diff(
                "limits",
                Some(json!(previous.limits())),
                Some(json!(limits.clone())),
            ),
        ]
        .into_iter()
        .flatten()
        .collect();
        if !changes.is_empty() {
            let draft = context
                .draft(AuditEvent::AdminLicenseSaved, self.clock.now())
                .with_outcome(AuditOutcome::Success)
                .with_subject(panel_setting_subject("panel.license", "Panel license")?)
                .with_changes(changes)
                .with_properties(json!({
                    "valid": valid,
                    "expires_at": new_expiry,
                }));
            self.audit.append(&draft).await?;
        }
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
    /// Returns [`DomainError::Validation`] for a blank region,
    /// [`DomainError::Forbidden`] for a non-user actor, and propagates storage
    /// or audit failures.
    pub async fn save_cloud_setup(
        &self,
        actor: impl Into<AuditContext>,
        region: String,
        node_group: NodeGroupId,
        default_template_ids: Vec<uuid::Uuid>,
    ) -> Result<CloudSetup, DomainError> {
        let context = require_user_context(actor)?;
        let previous = self.cloud_setup().await?;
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
        let template_ids: Vec<String> = setup
            .default_template_ids()
            .iter()
            .map(ToString::to_string)
            .collect();
        let previous_template_ids: Option<Vec<String>> = previous.as_ref().map(|stored| {
            stored
                .default_template_ids()
                .iter()
                .map(ToString::to_string)
                .collect()
        });
        let changes: Vec<FieldChange> = [
            FieldChange::diff(
                "region",
                previous.as_ref().map(|stored| json!(stored.region())),
                Some(json!(setup.region())),
            ),
            FieldChange::diff(
                "node_group",
                previous
                    .as_ref()
                    .map(|stored| json!(stored.node_group().to_string())),
                Some(json!(setup.node_group().to_string())),
            ),
            FieldChange::diff(
                "default_template_ids",
                previous_template_ids.map(|ids| json!(ids)),
                Some(json!(template_ids.clone())),
            ),
        ]
        .into_iter()
        .flatten()
        .collect();
        if !changes.is_empty() {
            let draft = context
                .draft(AuditEvent::AdminCloudSetupSaved, self.clock.now())
                .with_outcome(AuditOutcome::Success)
                .with_subject(panel_setting_subject("panel.cloud_setup", "Cloud setup")?)
                .with_changes(changes)
                .with_properties(json!({
                    "region": setup.region(),
                    "node_group": setup.node_group().to_string(),
                    "default_template_ids": template_ids,
                }));
            self.audit.append(&draft).await?;
        }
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
    /// Returns [`DomainError::NotFound`] for an unknown user,
    /// [`DomainError::Forbidden`] for a non-user actor, and propagates mail or
    /// audit failures.
    pub async fn send_mail(
        &self,
        actor: impl Into<AuditContext>,
        user_id: Option<UserId>,
        subject: String,
        body: String,
    ) -> Result<usize, DomainError> {
        let context = require_user_context(actor)?;
        let target_id = user_id;
        let recipients = match target_id {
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
        let mut draft = context
            .draft(AuditEvent::AdminMailSent, self.clock.now())
            .with_outcome(AuditOutcome::Success)
            .with_properties(json!({
                "subject": subject,
                "recipients": sent,
                "user_id": target_id.map(|id| id.to_string()),
                "broadcast": target_id.is_none(),
            }));
        if let Some(id) = target_id {
            draft = draft.with_subject(AuditSubject::user(id, None));
        }
        self.audit.append(&draft).await?;
        Ok(sent)
    }

    /// Send a test message through the configured transport.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] when no mail settings exist,
    /// [`DomainError::Forbidden`] for a non-user actor, and propagates the
    /// transport or audit failure.
    pub async fn test_email_transport(
        &self,
        actor: impl Into<AuditContext>,
    ) -> Result<(), DomainError> {
        let context = require_user_context(actor)?;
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
        self.mailer.send(&mail).await?;
        let draft = context
            .draft(AuditEvent::AdminMailSent, self.clock.now())
            .with_outcome(AuditOutcome::Success)
            .with_properties(json!({
                "test": true,
                "to": settings.from_address(),
            }));
        self.audit.append(&draft).await?;
        Ok(())
    }
}

fn panel_setting_subject(key: &str, label: &str) -> Result<AuditSubject, DomainError> {
    AuditSubject::new(
        SubjectType::PanelSetting,
        key.to_owned(),
        Some(label.to_owned()),
    )
}

fn panel_database_subject() -> Result<AuditSubject, DomainError> {
    AuditSubject::new(
        SubjectType::Database,
        "panel",
        Some("Panel database".to_owned()),
    )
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
