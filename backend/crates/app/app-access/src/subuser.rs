//! `SubuserService`: server subuser management and the server permission
//! catalog.

use std::sync::Arc;

use app_auth::PasswordHasher;
use domain_access::{
    AccessEvent, AccessEvents, Permission, ServerAccess, ServerPermission, ServerPermissionArea,
    ServerPermissionSet, SftpRevoker, Subuser, SubuserId, SubuserRepository,
};
use domain_notifications::{NotificationEvent, Notifier};
use domain_servers::{Server, ServerOwner, ServerRepository};
use domain_users::{Email, User, UserRepository};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};

use crate::ratelimit::{RateLimitAction, RateLimitRequest, RateLimitSubject, RateLimiter};
use app_operations::{ActivityDraft, ActivitySink};
use rand::distr::{Alphanumeric, SampleString};

use crate::actor::Actor;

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
    activity: Arc<dyn ActivitySink>,
    notifier: Option<Arc<dyn Notifier>>,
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
        activity: Arc<dyn ActivitySink>,
    ) -> Self {
        Self {
            subusers,
            users,
            servers,
            hasher,
            revoker,
            events,
            rate_limiter,
            activity,
            notifier: None,
        }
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

        let permissions = clamp(requested, &access, Permission::SubuserCreate);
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
            actor.user_id(),
            "server:subuser.create",
            server.id(),
            user.id(),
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
        let permissions = clamp(requested, &access, Permission::SubuserUpdate);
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
            actor.user_id(),
            "server:subuser.update",
            server.id(),
            user_id,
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
                previous_permissions: Some(previous),
            })
            .await?;
        self.record_activity(
            actor.user_id(),
            "server:subuser.delete",
            server.id(),
            user_id,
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
        actor: UserId,
        event: &str,
        server: ServerId,
        user: UserId,
    ) -> Result<(), DomainError> {
        self.activity
            .record(
                ActivityDraft::new(
                    event,
                    vec![
                        app_operations::ActivitySubject::server(server),
                        app_operations::ActivitySubject::user(user),
                    ],
                )
                .with_actor(actor),
            )
            .await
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
}

fn build_access(
    actor: &Actor,
    server: &Server,
    subuser_permissions: Option<ServerPermissionSet>,
) -> ServerAccess {
    let owner_id = match server.owner() {
        ServerOwner::User(id) => Some(id),
        ServerOwner::Organization(_) => None,
    };

    ServerAccess::new(
        actor.user_id(),
        actor.permissions().clone(),
        actor.allowed_nodes().cloned(),
        owner_id,
        server.node_id(),
        subuser_permissions,
    )
    .with_read_only(actor.is_read_only())
}

fn clamp(
    requested: &[String],
    access: &ServerAccess,
    admin_permission: Permission,
) -> ServerPermissionSet {
    let held = if access.admin_allows(admin_permission) {
        ServerPermissionSet::all()
    } else {
        access.effective_permissions()
    };
    let asked = ServerPermissionSet::from_names(requested);
    let allowed: Vec<ServerPermission> = asked
        .iter()
        .filter(|permission| held.contains(*permission))
        .collect();

    ServerPermissionSet::new(allowed)
}

fn random_password() -> String {
    Alphanumeric.sample_string(&mut rand::rng(), 32)
}
