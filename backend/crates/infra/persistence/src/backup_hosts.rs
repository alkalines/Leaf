//! `Pg` adapters for backup hosts and the backup settings document.

use async_trait::async_trait;
use db_entities::backup_hosts::{self as row_backup_host, backup_setting as row_backup_setting};
use db_entities::pending_uploads as row_pending_upload;
use db_entities::restores as row_restore;
use domain_backups::{
    BackupHost, BackupHostId, BackupHostRepository, BackupId, BackupSettings,
    BackupSettingsRepository, PendingUpload, PendingUploadRepository, RestoreId, RestoreRecord,
    RestoreRepository,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::ServerId;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, Set, Unchanged,
};

use crate::aggregate::{decode, encode};

/// `backup_hosts` behind `BackupHostRepository`.
#[derive(Debug, Clone)]
pub struct PgBackupHostRepository {
    connection: DatabaseConnection,
}

impl PgBackupHostRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl BackupHostRepository for PgBackupHostRepository {
    async fn create(&self, host: &BackupHost) -> Result<(), DomainError> {
        row_backup_host::ActiveModel {
            id: Set(host.id().as_uuid()),
            payload: Set(encode(host)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(&self, id: BackupHostId) -> Result<Option<BackupHost>, DomainError> {
        let row = row_backup_host::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn update(&self, host: &BackupHost) -> Result<(), DomainError> {
        let existing = row_backup_host::Entity::find_by_id(host.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("backup host"))?;
        let mut active: row_backup_host::ActiveModel = existing.into();
        active.payload = Set(encode(host)?);
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn delete(&self, id: BackupHostId) -> Result<(), DomainError> {
        row_backup_host::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list(&self) -> Result<Vec<BackupHost>, DomainError> {
        let rows = row_backup_host::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.into_iter().map(|row| decode(&row.payload)).collect()
    }
}

/// The `backup_settings` row behind `BackupSettingsRepository`.
#[derive(Debug, Clone)]
pub struct PgBackupSettingsRepository {
    connection: DatabaseConnection,
}

impl PgBackupSettingsRepository {
    /// The single settings row identifier.
    const ROW: &'static str = "default";

    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl BackupSettingsRepository for PgBackupSettingsRepository {
    async fn load(&self) -> Result<BackupSettings, DomainError> {
        let row = row_backup_setting::Entity::find_by_id(Self::ROW.to_owned())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        match row {
            Some(row) => decode(&row.payload),
            None => Ok(BackupSettings::default()),
        }
    }

    async fn save(&self, settings: &BackupSettings) -> Result<(), DomainError> {
        let payload = encode(settings)?;
        let existing = row_backup_setting::Entity::find_by_id(Self::ROW.to_owned())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        if existing.is_some() {
            let active = row_backup_setting::ActiveModel {
                id: Unchanged(Self::ROW.to_owned()),
                payload: Set(payload),
            };
            active
                .update(&self.connection)
                .await
                .map_err(crate::error::from_db_err)?;
        } else {
            row_backup_setting::ActiveModel {
                id: Set(Self::ROW.to_owned()),
                payload: Set(payload),
            }
            .insert(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        }
        Ok(())
    }
}

/// `restore_records` behind `RestoreRepository`.
#[derive(Debug, Clone)]
pub struct PgRestoreRepository {
    connection: DatabaseConnection,
}

impl PgRestoreRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl RestoreRepository for PgRestoreRepository {
    async fn create(&self, restore: &RestoreRecord) -> Result<(), DomainError> {
        row_restore::ActiveModel {
            id: Set(restore.id().as_uuid()),
            server_id: Set(restore.server_id().as_uuid()),
            payload: Set(encode(restore)?),
        }
        .insert(&self.connection)
        .await
        .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_by_id(&self, id: RestoreId) -> Result<Option<RestoreRecord>, DomainError> {
        let row = row_restore::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn update(&self, restore: &RestoreRecord) -> Result<(), DomainError> {
        let existing = row_restore::Entity::find_by_id(restore.id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?
            .ok_or_else(|| DomainError::not_found("restore"))?;
        let mut active: row_restore::ActiveModel = existing.into();
        active.payload = Set(encode(restore)?);
        active
            .update(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list_by_server(&self, server_id: ServerId) -> Result<Vec<RestoreRecord>, DomainError> {
        let rows = row_restore::Entity::find()
            .filter(row_restore::Column::ServerId.eq(server_id.as_uuid()))
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        let mut restores: Vec<RestoreRecord> = rows
            .into_iter()
            .map(|row| decode(&row.payload))
            .collect::<Result<_, _>>()?;
        restores.sort_by_key(RestoreRecord::created_at);
        Ok(restores)
    }

    async fn list_all(&self) -> Result<Vec<RestoreRecord>, DomainError> {
        let rows = row_restore::Entity::find()
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        let mut restores: Vec<RestoreRecord> = rows
            .into_iter()
            .map(|row| decode(&row.payload))
            .collect::<Result<_, _>>()?;
        restores.sort_by_key(RestoreRecord::created_at);
        Ok(restores)
    }
}

/// `pending_uploads` behind `PendingUploadRepository`.
#[derive(Debug, Clone)]
pub struct PgPendingUploadRepository {
    connection: DatabaseConnection,
}

impl PgPendingUploadRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl PendingUploadRepository for PgPendingUploadRepository {
    async fn save(&self, upload: &PendingUpload) -> Result<(), DomainError> {
        let payload = encode(upload)?;
        let existing = row_pending_upload::Entity::find_by_id(upload.backup_id().as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        if existing.is_some() {
            let active = row_pending_upload::ActiveModel {
                backup_id: Unchanged(upload.backup_id().as_uuid()),
                payload: Set(payload),
            };
            active
                .update(&self.connection)
                .await
                .map_err(crate::error::from_db_err)?;
        } else {
            row_pending_upload::ActiveModel {
                backup_id: Set(upload.backup_id().as_uuid()),
                payload: Set(payload),
            }
            .insert(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        }
        Ok(())
    }

    async fn find_by_id(&self, id: BackupId) -> Result<Option<PendingUpload>, DomainError> {
        let row = row_pending_upload::Entity::find_by_id(id.as_uuid())
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.map(|row| decode(&row.payload)).transpose()
    }

    async fn delete(&self, id: BackupId) -> Result<(), DomainError> {
        row_pending_upload::Entity::delete_by_id(id.as_uuid())
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }
}
