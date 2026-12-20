//! `SubuserService`: server subuser management and the server permission
//! catalog.

use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex, PoisonError};

use app_auth::PasswordHasher;
use domain_access::{
    AccessEvent, AccessEvents, Permission, ServerAccess, ServerPermission, ServerPermissionArea,
    ServerPermissionSet, SftpRevoker, Subuser, SubuserId, SubuserRepository,
};
use domain_extensions::ExtensionPointRegistry;
use domain_notifications::{NotificationEvent, Notifier};
use domain_servers::{Server, ServerOwner, ServerRepository};
use domain_users::{Email, User, UserRepository, Username};
use jiff::{SignedDuration, Timestamp};
use leaf_kernel::clock::{Clock, SystemClock};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{NodeId, ServerId, UserId};

use crate::ratelimit::{RateLimitAction, RateLimitRequest, RateLimitSubject, RateLimiter};
use domain_audit::{ActivityDraft, AuditEvent, AuditSink, AuditSubject};
use rand::distr::{Alphanumeric, SampleString};

use crate::actor::Actor;

/// How many failed SFTP logins inside the window trigger throttling.
pub const SFTP_FAILURE_LIMIT: usize = 5;
/// The window in which failed SFTP logins count toward throttling, in seconds.
pub const SFTP_FAILURE_WINDOW_SECS: i64 = 60;

/// What Wings posts to authenticate an SFTP login.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SftpLoginRequest {
    /// `password` or `public_key`.
    pub kind: String,
    /// `user.server` with the server's full or short identifier.
    pub username: String,
    /// The password, or the authorized key line for `public_key`.
    pub password: String,
    /// The client address, when reported.
    pub ip: Option<String>,
}

/// The outcome of one SFTP login attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SftpLoginOutcome {
    /// The login was accepted with the server and effective permissions.
    Accepted {
        /// The server the login reaches.
        server: ServerId,
        /// The account username.
        user: String,
        /// The effective permission names.
        permissions: Vec<String>,
    },
    /// The username, server, password, or key did not match.
    InvalidCredentials,
    /// The account exists but lacks `file.sftp`.
    Denied,
    /// Too many failures inside the throttle window.
    Throttled,
}

/// A subuser assignment together with the account's email address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubuserEntry {
    /// The assignment.
    pub subuser: Subuser,
    /// The email address of the account granted access.
    pub email: String,
}

/// Subuser management over the ports it needs.
pub struct SubuserService {
    subusers: Arc<dyn SubuserRepository>,
    users: Arc<dyn UserRepository>,
    servers: Arc<dyn ServerRepository>,
    hasher: Arc<dyn PasswordHasher>,
    revoker: Arc<dyn SftpRevoker>,
    events: Arc<dyn AccessEvents>,
    rate_limiter: Arc<RateLimiter>,
    audit: Arc<dyn AuditSink>,
    notifier: Option<Arc<dyn Notifier>>,
    extension_points: Option<Arc<ExtensionPointRegistry>>,
    clock: Arc<dyn Clock>,
    sftp_failures: Mutex<BTreeMap<String, Vec<Timestamp>>>,
}

impl SubuserService {
    /// Build the service over its ports.
    #[expect(
        clippy::too_many_arguments,
        reason = "the service takes its ports and cross-cutting limits directly"
    )]
    #[must_use]
    pub fn new(
        subusers: Arc<dyn SubuserRepository>,
        users: Arc<dyn UserRepository>,
        servers: Arc<dyn ServerRepository>,
        hasher: Arc<dyn PasswordHasher>,
        revoker: Arc<dyn SftpRevoker>,
        events: Arc<dyn AccessEvents>,
        rate_limiter: Arc<RateLimiter>,
        audit: Arc<dyn AuditSink>,
    ) -> Self {
        Self {
            subusers,
            users,
            servers,
            hasher,
            revoker,
            events,
            rate_limiter,
            audit,
            notifier: None,
            extension_points: None,
            clock: Arc::new(SystemClock),
            sftp_failures: Mutex::default(),
        }
    }

    /// Read time from `clock` instead of the system clock.
    #[must_use]
    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.clock = clock;
        self
    }

    /// Attach the notifier used for subuser and account events.
    ///
    /// The notifier's contract is infallible, so a delivery failure never
    /// fails the subuser action that triggered it.
    #[must_use]
    pub fn with_notifier(mut self, notifier: Arc<dyn Notifier>) -> Self {
        self.notifier = Some(notifier);
        self
    }

    /// Attach the extension point registry so registered subuser permissions
    /// can be granted.
    #[must_use]
    pub fn with_extension_points(mut self, registry: Arc<ExtensionPointRegistry>) -> Self {
        self.extension_points = Some(registry);
        self
    }

    /// Every registered extension subuser permission name.
    fn registered_extensions(&self) -> BTreeSet<String> {
        self.extension_points.as_ref().map_or_default(|registry| {
            registry
                .subuser_permissions()
                .into_iter()
                .map(|permission| permission.name)
                .collect()
        })
    }

    async fn notify(&self, recipient: UserId, event: NotificationEvent) {
        if let Some(notifier) = &self.notifier {
            notifier.notify(recipient, event).await;
        }
    }
    /// The server permission catalog, grouped by area.
    #[must_use]
    pub fn catalog() -> Vec<(ServerPermissionArea, Vec<ServerPermission>)> {
        ServerPermission::catalog()
    }

    /// The server access helper for an actor and a server.
    ///
    /// Returns [`DomainError::NotFound`] when the server does not exist or is
    /// invisible to the actor, so a stranger cannot learn it exists.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown or invisible server.
    pub async fn access_for(
        &self,
        actor: &Actor,
        server: &Server,
    ) -> Result<ServerAccess, DomainError> {
        let subuser = self
            .subusers
            .find_by_server_and_user(server.id(), actor.user_id())
            .await?;
        let access = build_access(
            actor,
            server,
            subuser.map(|stored| stored.permissions().clone()),
        );

        if !access.is_visible() {
            return Err(DomainError::not_found("server"));
        }

        Ok(access)
    }

    /// The permission set an actor holds on a server, when they are a subuser
    /// of it.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn subuser_permissions(
        &self,
        server_id: ServerId,
        user_id: UserId,
    ) -> Result<Option<ServerPermissionSet>, DomainError> {
        Ok(self
            .subusers
            .find_by_server_and_user(server_id, user_id)
            .await?
            .map(|subuser| subuser.permissions().clone()))
    }

    /// Every subuser user id of a server, without a caller permission check.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn subuser_ids(&self, server_id: ServerId) -> Result<Vec<UserId>, DomainError> {
        Ok(self
            .subusers
            .list_by_server(server_id)
            .await?
            .into_iter()
            .map(|subuser| subuser.user_id())
            .collect())
    }

    /// The servers from `candidates` the actor may see.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn visible_servers(
        &self,
        actor: &Actor,
        candidates: Vec<Server>,
    ) -> Result<Vec<Server>, DomainError> {
        let mut visible = Vec::new();

        for server in candidates {
            if self.access_for(actor, &server).await.is_ok() {
                visible.push(server);
            }
        }

        Ok(visible)
    }

    /// Every subuser of a server.
    ///
    /// A server owner, an actor holding `subuser list`, or a subuser holding
    /// `user.read` may list the subusers.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown or invisible server and
    /// [`DomainError::Forbidden`] without the required permission.
    pub async fn list(
        &self,
        actor: &Actor,
        server_id: ServerId,
    ) -> Result<Vec<SubuserEntry>, DomainError> {
        let (server, access) = self.management_access(actor, server_id).await?;
        access.require_subuser_management(Permission::SubuserList, ServerPermission::UserRead)?;

        let mut entries = Vec::new();
        for subuser in self.subusers.list_by_server(server.id()).await? {
            if let Some(email) = self.email_of(subuser.user_id()).await? {
                entries.push(SubuserEntry { subuser, email });
            }
        }
        entries.sort_by(|left, right| left.email.cmp(&right.email));

        Ok(entries)
    }

    /// One subuser of a server.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown or invisible server or
    /// subuser, and [`DomainError::Forbidden`] without the required permission.
    pub async fn get(
        &self,
        actor: &Actor,
        server_id: ServerId,
        user_id: UserId,
    ) -> Result<SubuserEntry, DomainError> {
        let (server, access) = self.management_access(actor, server_id).await?;
        access.require_subuser_management(Permission::SubuserView, ServerPermission::UserRead)?;

        let subuser = self
            .subusers
            .find_by_server_and_user(server.id(), user_id)
            .await?
            .ok_or_else(|| DomainError::not_found("subuser"))?;
        let email = self
            .email_of(user_id)
            .await?
            .ok_or_else(|| DomainError::not_found("subuser"))?;

        Ok(SubuserEntry { subuser, email })
    }

    /// Add a subuser by email.
    ///
    /// An unknown email creates a regular account first. The owner cannot be a
    /// subuser, a duplicate assignment is a conflict, and the granted
    /// permissions are clamped to what the actor holds (unknown names are
    /// discarded).
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown or invisible server,
    /// [`DomainError::Forbidden`] without the required permission,
    /// [`DomainError::Validation`] for a malformed email or the owner's email,
    /// and [`DomainError::Conflict`] for an existing subuser.
    pub async fn add(
        &self,
        actor: &Actor,
        server_id: ServerId,
        email: &str,
        requested: &[String],
    ) -> Result<SubuserEntry, DomainError> {
        let (server, access) = self.management_access(actor, server_id).await?;
        let authorized = access.admin_allows(Permission::SubuserCreate)
            || access.allows(ServerPermission::UserCreate);
        self.rate_limiter.check(RateLimitRequest {
            action: RateLimitAction::SubuserCreate,
            subject: RateLimitSubject::Server(server.id()),
            user_id: actor.user_id(),
            authorized,
        })?;
        access
            .require_subuser_management(Permission::SubuserCreate, ServerPermission::UserCreate)?;

        let parsed: Email = email.parse()?;
        let user = match self.users.find_by_email(&parsed).await? {
            Some(existing) => existing,
            None => self.create_regular_account(parsed).await?,
        };

        if server.owner() == ServerOwner::User(user.id()) {
            return Err(DomainError::validation(
                "email",
                "the server owner cannot be a subuser",
            ));
        }

        if self
            .subusers
            .find_by_server_and_user(server.id(), user.id())
            .await?
            .is_some()
        {
            return Err(DomainError::conflict(
                "a user with that email address is already assigned as a subuser for this server",
            ));
        }

        let registered = self.registered_extensions();
        let permissions = clamp(requested, &access, Permission::SubuserCreate, &registered);
        let subuser = Subuser::new(SubuserId::new(), server.id(), user.id(), permissions);
        self.subusers.create(&subuser).await?;

        self.events
            .record(&AccessEvent {
                event: "server:subuser.create".to_owned(),
                actor_id: actor.user_id(),
                subject_user_id: user.id(),
                server_id: server.id(),
                permissions: subuser.permissions().names(),
                previous_permissions: None,
            })
            .await?;
        self.record_activity(
            actor,
            AuditEvent::ServerSubuserCreate,
            server.id(),
            user.id(),
            serde_json::Value::Null,
        )
        .await?;
        self.notify(
            user.id(),
            NotificationEvent::SubuserAdded {
                server_id: server.id(),
                server_name: server.name().to_owned(),
            },
        )
        .await;
        Ok(SubuserEntry {
            subuser,
            email: user.email().as_str().to_owned(),
        })
    }

    /// Change a subuser's permissions.
    ///
    /// A subuser cannot edit their own permissions. The granted permissions are
    /// clamped to what the actor holds, the change revokes the subuser's active
    /// file transfer sessions, and an activity record carries the new set.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown or invisible server or
    /// subuser, [`DomainError::Forbidden`] without the required permission or
    /// when the actor targets themselves.
    pub async fn update(
        &self,
        actor: &Actor,
        server_id: ServerId,
        user_id: UserId,
        requested: &[String],
    ) -> Result<SubuserEntry, DomainError> {
        let (server, access) = self.management_access(actor, server_id).await?;
        access
            .require_subuser_management(Permission::SubuserUpdate, ServerPermission::UserUpdate)?;

        if user_id == actor.user_id() {
            return Err(DomainError::Forbidden);
        }

        let mut subuser = self
            .subusers
            .find_by_server_and_user(server.id(), user_id)
            .await?
            .ok_or_else(|| DomainError::not_found("subuser"))?;
        let email = self
            .email_of(user_id)
            .await?
            .ok_or_else(|| DomainError::not_found("subuser"))?;

        let previous = subuser.permissions().names();
        let registered = self.registered_extensions();
        let permissions = clamp(requested, &access, Permission::SubuserUpdate, &registered);
        subuser.set_permissions(permissions);
        self.subusers.update(&subuser).await?;

        self.revoker.revoke_sftp(server.id(), user_id).await?;
        self.events
            .record(&AccessEvent {
                event: "server:subuser.update".to_owned(),
                actor_id: actor.user_id(),
                subject_user_id: user_id,
                server_id: server.id(),
                permissions: subuser.permissions().names(),
                previous_permissions: Some(previous),
            })
            .await?;
        self.record_activity(
            actor,
            AuditEvent::ServerSubuserUpdate,
            server.id(),
            user_id,
            serde_json::json!({ "permissions": subuser.permissions().names() }),
        )
        .await?;

        Ok(SubuserEntry { subuser, email })
    }

    /// Remove a subuser.
    ///
    /// A subuser cannot remove themselves. Removal revokes the subuser's active
    /// file transfer sessions and records an activity event.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown or invisible server or
    /// subuser, and [`DomainError::Forbidden`] without the required permission
    /// or when the actor targets themselves.
    pub async fn remove(
        &self,
        actor: &Actor,
        server_id: ServerId,
        user_id: UserId,
    ) -> Result<(), DomainError> {
        let (server, access) = self.management_access(actor, server_id).await?;
        access
            .require_subuser_management(Permission::SubuserDelete, ServerPermission::UserDelete)?;

        if user_id == actor.user_id() {
            return Err(DomainError::Forbidden);
        }

        let subuser = self
            .subusers
            .find_by_server_and_user(server.id(), user_id)
            .await?
            .ok_or_else(|| DomainError::not_found("subuser"))?;
        let previous = subuser.permissions().names();

        self.subusers.delete(subuser.id()).await?;
        self.revoker.revoke_sftp(server.id(), user_id).await?;
        self.events
            .record(&AccessEvent {
                event: "server:subuser.delete".to_owned(),
                actor_id: actor.user_id(),
                subject_user_id: user_id,
                server_id: server.id(),
                permissions: Vec::new(),
                previous_permissions: Some(previous.clone()),
            })
            .await?;
        self.record_activity(
            actor,
            AuditEvent::ServerSubuserDelete,
            server.id(),
            user_id,
            serde_json::json!({ "permissions": previous }),
        )
        .await?;
        self.notify(
            user_id,
            NotificationEvent::SubuserRemoved {
                server_id: server.id(),
                server_name: server.name().to_owned(),
            },
        )
        .await;
        Ok(())
    }

    async fn management_access(
        &self,
        actor: &Actor,
        server_id: ServerId,
    ) -> Result<(Server, ServerAccess), DomainError> {
        let server = self.load_server(server_id).await?;
        let subuser = self
            .subusers
            .find_by_server_and_user(server.id(), actor.user_id())
            .await?;
        let access = build_access(
            actor,
            &server,
            subuser.map(|stored| stored.permissions().clone()),
        );

        Ok((server, access))
    }

    async fn record_activity(
        &self,
        actor: &Actor,
        event: AuditEvent,
        server: ServerId,
        user: UserId,
        properties: serde_json::Value,
    ) -> Result<(), DomainError> {
        let context = actor.audit_context();
        let draft = context
            .activity(event, Timestamp::now())
            .with_server(server)
            .with_subject(AuditSubject::server(server, None))
            .with_subject(AuditSubject::user(user, None))
            .with_properties(properties);
        self.audit.append_activity(&draft).await.map(|_| ())
    }

    async fn create_regular_account(&self, email: Email) -> Result<User, DomainError> {
        let password = random_password();
        let hash = self.hasher.hash(&password)?;
        let user = User::new(UserId::new(), email, hash, false);

        self.users.create(&user).await?;
        self.notify(user.id(), NotificationEvent::AccountCreated)
            .await;
        Ok(user)
    }

    async fn email_of(&self, user_id: UserId) -> Result<Option<String>, DomainError> {
        Ok(self
            .users
            .find_by_id(user_id)
            .await?
            .map(|user| user.email().as_str().to_owned()))
    }

    async fn load_server(&self, id: ServerId) -> Result<Server, DomainError> {
        self.servers
            .find_by_id(id)
            .await?
            .ok_or_else(|| DomainError::not_found("server"))
    }
    /// Validate one SFTP login from a node for a server on that node.
    ///
    /// # Errors
    ///
    /// Propagates storage failures.
    pub async fn authenticate_sftp(
        &self,
        node: NodeId,
        request: &SftpLoginRequest,
    ) -> Result<SftpLoginOutcome, DomainError> {
        let now = self.clock.now();
        if self.sftp_throttled(&request.username, now) {
            return Ok(SftpLoginOutcome::Throttled);
        }
        let outcome = self.validate_sftp(node, request).await?;
        match outcome {
            SftpLoginOutcome::Accepted { .. } => {
                self.sftp_failures
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(&request.username);
            }
            SftpLoginOutcome::InvalidCredentials | SftpLoginOutcome::Denied => {
                self.record_sftp_failure(&request.username, now);
            }
            SftpLoginOutcome::Throttled => {}
        }
        Ok(outcome)
    }

    async fn validate_sftp(
        &self,
        node: NodeId,
        request: &SftpLoginRequest,
    ) -> Result<SftpLoginOutcome, DomainError> {
        let Some((username_text, server_ref)) = request.username.rsplit_once('.') else {
            return Ok(SftpLoginOutcome::InvalidCredentials);
        };
        let Ok(username) = username_text.parse::<Username>() else {
            return Ok(SftpLoginOutcome::InvalidCredentials);
        };
        let Some(server) = self
            .servers
            .list_by_node(node)
            .await?
            .into_iter()
            .find(|server| {
                server.id().to_string() == server_ref || server.short_id() == server_ref
            })
        else {
            return Ok(SftpLoginOutcome::InvalidCredentials);
        };
        let Some(user) = self.users.find_by_username(&username).await? else {
            return Ok(SftpLoginOutcome::InvalidCredentials);
        };

        let authenticated = match request.kind.as_str() {
            "public_key" => registered_ssh_keys(&user)
                .iter()
                .any(|key| key.trim() == request.password.trim()),
            "password" => self.hasher.verify(&request.password, user.password_hash()),
            _ => false,
        };
        if !authenticated {
            return Ok(SftpLoginOutcome::InvalidCredentials);
        }

        if user.is_admin()
            || matches!(server.owner(), ServerOwner::User(owner) if owner == user.id())
        {
            return Ok(SftpLoginOutcome::Accepted {
                server: server.id(),
                user: username_text.to_owned(),
                permissions: vec!["*".to_owned()],
            });
        }
        let Some(subuser) = self
            .subusers
            .find_by_server_and_user(server.id(), user.id())
            .await?
        else {
            self.record_sftp_denial(
                &server,
                &user,
                username_text,
                request,
                "the user is not a subuser of this server",
            )
            .await?;
            return Ok(SftpLoginOutcome::Denied);
        };
        if !subuser.permissions().contains(ServerPermission::FileSftp) {
            self.record_sftp_denial(
                &server,
                &user,
                username_text,
                request,
                "the user lacks file.sftp",
            )
            .await?;
            return Ok(SftpLoginOutcome::Denied);
        }
        Ok(SftpLoginOutcome::Accepted {
            server: server.id(),
            user: username_text.to_owned(),
            permissions: subuser
                .permissions()
                .iter()
                .map(|permission| permission.as_str().to_owned())
                .collect(),
        })
    }

    async fn record_sftp_denial(
        &self,
        server: &Server,
        user: &User,
        username: &str,
        request: &SftpLoginRequest,
        reason: &str,
    ) -> Result<(), DomainError> {
        let ip = request
            .ip
            .as_deref()
            .and_then(|text| text.parse::<IpAddr>().ok())
            .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
        let draft = ActivityDraft::new(
            AuditEvent::ServerSftpDenied,
            Some(domain_audit::Actor::user(
                user.id(),
                user.email().as_str().to_owned(),
                None,
                domain_audit::AuthMethod::Session,
            )),
            Timestamp::now(),
        )
        .with_ip(Some(ip.to_string()))
        .with_server(server.id())
        .with_subject(AuditSubject::server(server.id(), None))
        .with_properties(serde_json::json!({
            "reason": reason,
            "user": username,
        }));
        self.audit.append_activity(&draft).await?;
        Ok(())
    }

    fn sftp_throttled(&self, key: &str, now: Timestamp) -> bool {
        let mut failures = self
            .sftp_failures
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(entries) = failures.get_mut(key) else {
            return false;
        };
        let cutoff = now - SignedDuration::from_secs(SFTP_FAILURE_WINDOW_SECS);
        entries.retain(|at| *at > cutoff);
        entries.len() >= SFTP_FAILURE_LIMIT
    }

    fn record_sftp_failure(&self, key: &str, now: Timestamp) {
        self.sftp_failures
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(key.to_owned())
            .or_default()
            .push(now);
    }
}

/// The SSH public keys registered in a user's profile customization.
fn registered_ssh_keys(user: &User) -> Vec<String> {
    user.profile()
        .customization()
        .and_then(|value| value.get("ssh_keys"))
        .and_then(serde_json::Value::as_array)
        .map_or_default(|keys| {
            keys.iter()
                .filter_map(serde_json::Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
}

fn build_access(
    actor: &Actor,
    server: &Server,
    subuser_permissions: Option<ServerPermissionSet>,
) -> ServerAccess {
    let (owner_id, owner_organization) = match server.owner() {
        ServerOwner::User(id) => (Some(id), None),
        ServerOwner::Organization(id) => (None, Some(id)),
    };

    ServerAccess::new(
        actor.user_id(),
        actor.permissions().clone(),
        actor.allowed_nodes().cloned(),
        owner_id,
        server.node_id(),
        subuser_permissions,
    )
    .with_organization_owner(owner_organization, actor.organizations().clone())
    .with_read_only(actor.is_read_only())
}

fn clamp(
    requested: &[String],
    access: &ServerAccess,
    admin_permission: Permission,
    registered_extensions: &BTreeSet<String>,
) -> ServerPermissionSet {
    let grants_all = access.admin_allows(admin_permission) || access.holds_all_permissions();
    let held = if grants_all {
        ServerPermissionSet::all()
    } else {
        access.effective_permissions()
    };
    let allowed_extensions: BTreeSet<String> = if grants_all {
        registered_extensions.clone()
    } else {
        access
            .effective_permissions()
            .extension_names()
            .cloned()
            .collect()
    };
    let asked = ServerPermissionSet::from_names_with_extensions(requested, registered_extensions);
    let allowed: Vec<ServerPermission> = asked
        .iter()
        .filter(|permission| held.contains(*permission))
        .collect();
    let extensions: Vec<String> = asked
        .extension_names()
        .filter(|name| allowed_extensions.contains(*name))
        .cloned()
        .collect();

    ServerPermissionSet::with_extensions(allowed, extensions)
}

fn random_password() -> String {
    Alphanumeric.sample_string(&mut rand::rng(), 32)
}
