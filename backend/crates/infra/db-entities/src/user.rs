//! The `users` table.

use sea_orm::entity::prelude::*;

/// One panel account.
// Mirrors the users table columns, which carry independent boolean flags.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "users")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    #[sea_orm(unique)]
    pub email: String,
    #[sea_orm(unique)]
    pub username: Option<String>,
    pub password_hash: String,
    pub is_admin: bool,
    pub totp_secret: Option<String>,
    pub pending_totp_secret: Option<String>,
    pub display_name: Option<String>,
    pub language: Option<String>,
    pub timezone: Option<String>,
    pub appearance: Option<String>,
    pub avatar: Option<String>,
    pub customization: Json,
    pub email_verified: bool,
    #[sea_orm(unique)]
    pub external_id: Option<String>,
    pub externally_managed: bool,
    pub recovery_codes: Json,
    pub email_mfa_enabled: bool,
}

/// A user owns servers; the relation is declared on the owning side only,
/// because the panel never walks from a user to its servers through `SeaORM`.
#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
