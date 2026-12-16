//! `SubuserService`: server subuser management and the server permission
//! catalog.

use std::sync::Arc;

use app_auth::PasswordHasher;
use domain_access::{
    AccessEvent, AccessEvents, Actor, ServerAccess, ServerPermission, ServerPermissionArea,
    ServerPermissionSet, SftpRevoker, Subuser, SubuserId, SubuserRepository,
};
use domain_servers::{Server, ServerRepository};
use domain_users::{Email, User, UserRepository};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{ServerId, UserId};
use rand::Rng as _;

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
}

impl SubuserService {
    /// Build the service over its ports.
    #[must_use]
    pub fn new(
        subusers: Arc<dyn SubuserRepository>,
        users: Arc<dyn UserRepository>,
        servers: Arc<dyn ServerRepository>,
        hasher: Arc<dyn PasswordHasher>,
        revoker: Arc<dyn SftpRevoker>,
        events: Arc<dyn AccessEvents>,
    ) -> Self {
        Self {
            subusers,
            users,
            servers,
            hasher,
            revoker,
            events,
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

        let access = ServerAccess::new(
            actor.clone(),
            server.owner_id(),
            server.node_id(),
            subuser.map(|subuser| subuser.permissions().clone()),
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

    /// Every subuser of a server, for an actor holding `user.read`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown or invisible server and
    /// [`DomainError::Forbidden`] without `user.read`.
    pub async fn list(
        &self,
        actor: &Actor,
        server_id: ServerId,
    ) -> Result<Vec<SubuserEntry>, DomainError> {
        let server = self.load_server(server_id).await?;
        let access = self.access_for(actor, &server).await?;
        access.require(ServerPermission::UserRead)?;

        let mut entries = Vec::new();
        for subuser in self.subusers.list_by_server(server_id).await? {
            if let Some(email) = self.email_of(subuser.user_id()).await? {
                entries.push(SubuserEntry { subuser, email });
            }
        }
        entries.sort_by(|left, right| left.email.cmp(&right.email));

        Ok(entries)
    }

    /// One subuser of a server, for an actor holding `user.read`.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown or invisible server or
    /// subuser, and [`DomainError::Forbidden`] without `user.read`.
    pub async fn get(
        &self,
        actor: &Actor,
        server_id: ServerId,
        user_id: UserId,
    ) -> Result<SubuserEntry, DomainError> {
        let server = self.load_server(server_id).await?;
        let access = self.access_for(actor, &server).await?;
        access.require(ServerPermission::UserRead)?;

        let subuser = self
            .subusers
            .find_by_server_and_user(server_id, user_id)
            .await?
            .ok_or_else(|| DomainError::not_found("subuser"))?;
        let email = self
            .email_of(user_id)
            .await?
            .ok_or_else(|| DomainError::not_found("subuser"))?;

        Ok(SubuserEntry { subuser, email })
    }

    /// Add a subuser by email, for an actor holding `user.create`.
    ///
    /// An unknown email creates a regular account first. The owner cannot be a
    /// subuser, a duplicate assignment is a conflict, and the granted
    /// permissions are clamped to what the actor holds (unknown names are
    /// discarded).
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown or invisible server,
    /// [`DomainError::Forbidden`] without `user.create`,
    /// [`DomainError::Validation`] for a malformed email or the owner's email,
    /// and [`DomainError::Conflict`] for an existing subuser.
    pub async fn add(
        &self,
        actor: &Actor,
        server_id: ServerId,
        email: &str,
        requested: &[String],
    ) -> Result<SubuserEntry, DomainError> {
        let server = self.load_server(server_id).await?;
        let access = self.access_for(actor, &server).await?;
        access.require(ServerPermission::UserCreate)?;

        let parsed: Email = email.parse()?;
        let user = match self.users.find_by_email(&parsed).await? {
            Some(existing) => existing,
            None => self.create_regular_account(parsed).await?,
        };

        if user.id() == server.owner_id() {
            return Err(DomainError::validation(
                "email",
                "the server owner cannot be a subuser",
            ));
        }

        if self
            .subusers
            .find_by_server_and_user(server_id, user.id())
            .await?
            .is_some()
        {
            return Err(DomainError::conflict(
                "a user with that email address is already assigned as a subuser for this server",
            ));
        }

        let permissions = clamp(requested, &access);
        let subuser = Subuser::new(SubuserId::new(), server_id, user.id(), permissions);
        self.subusers.create(&subuser).await?;

        self.events
            .record(&AccessEvent {
                event: "server:subuser.create".to_owned(),
                actor_id: actor.user_id(),
                subject_user_id: user.id(),
                server_id,
                permissions: subuser.permissions().names(),
                previous_permissions: None,
            })
            .await?;

        Ok(SubuserEntry {
            subuser,
            email: user.email().as_str().to_owned(),
        })
    }

    /// Change a subuser's permissions, for an actor holding `user.update`.
    ///
    /// A subuser cannot edit their own permissions. The granted permissions are
    /// clamped to what the actor holds, the change revokes the subuser's active
    /// file transfer sessions, and an activity record carries the new set.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown or invisible server or
    /// subuser, [`DomainError::Forbidden`] without `user.update` or when the
    /// actor targets themselves.
    pub async fn update(
        &self,
        actor: &Actor,
        server_id: ServerId,
        user_id: UserId,
        requested: &[String],
    ) -> Result<SubuserEntry, DomainError> {
        let server = self.load_server(server_id).await?;
        let access = self.access_for(actor, &server).await?;
        access.require(ServerPermission::UserUpdate)?;

        if user_id == actor.user_id() {
            return Err(DomainError::Forbidden);
        }

        let mut subuser = self
            .subusers
            .find_by_server_and_user(server_id, user_id)
            .await?
            .ok_or_else(|| DomainError::not_found("subuser"))?;
        let email = self
            .email_of(user_id)
            .await?
            .ok_or_else(|| DomainError::not_found("subuser"))?;

        let previous = subuser.permissions().names();
        let permissions = clamp(requested, &access);
        subuser.set_permissions(permissions);
        self.subusers.update(&subuser).await?;

        self.revoker.revoke_sftp(server_id, user_id).await?;
        self.events
            .record(&AccessEvent {
                event: "server:subuser.update".to_owned(),
                actor_id: actor.user_id(),
                subject_user_id: user_id,
                server_id,
                permissions: subuser.permissions().names(),
                previous_permissions: Some(previous),
            })
            .await?;

        Ok(SubuserEntry { subuser, email })
    }

    /// Remove a subuser, for an actor holding `user.delete`.
    ///
    /// A subuser cannot remove themselves. Removal revokes the subuser's active
    /// file transfer sessions and records an activity event.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::NotFound`] for an unknown or invisible server or
    /// subuser, and [`DomainError::Forbidden`] without `user.delete` or when
    /// the actor targets themselves.
    pub async fn remove(
        &self,
        actor: &Actor,
        server_id: ServerId,
        user_id: UserId,
    ) -> Result<(), DomainError> {
        let server = self.load_server(server_id).await?;
        let access = self.access_for(actor, &server).await?;
        access.require(ServerPermission::UserDelete)?;

        if user_id == actor.user_id() {
            return Err(DomainError::Forbidden);
        }

        let subuser = self
            .subusers
            .find_by_server_and_user(server_id, user_id)
            .await?
            .ok_or_else(|| DomainError::not_found("subuser"))?;
        let previous = subuser.permissions().names();

        self.subusers.delete(subuser.id()).await?;
        self.revoker.revoke_sftp(server_id, user_id).await?;
        self.events
            .record(&AccessEvent {
                event: "server:subuser.delete".to_owned(),
                actor_id: actor.user_id(),
                subject_user_id: user_id,
                server_id,
                permissions: Vec::new(),
                previous_permissions: Some(previous),
            })
            .await?;

        Ok(())
    }

    async fn create_regular_account(&self, email: Email) -> Result<User, DomainError> {
        let password = random_password();
        let hash = self.hasher.hash(&password)?;
        let user = User::new(UserId::new(), email, hash, false);

        self.users.create(&user).await?;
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

fn clamp(requested: &[String], access: &ServerAccess) -> ServerPermissionSet {
    let held = access.effective_permissions();
    let asked = ServerPermissionSet::from_names(requested);
    let allowed: Vec<ServerPermission> = asked
        .iter()
        .filter(|permission| held.contains(*permission))
        .collect();

    ServerPermissionSet::new(allowed)
}

fn random_password() -> String {
    rand::thread_rng()
        .sample_iter(&rand::distributions::Alphanumeric)
        .take(32)
        .map(char::from)
        .collect()
}
