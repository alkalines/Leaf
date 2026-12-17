//! The `users` table.

use sea_orm::entity::prelude::*;

/// One panel account.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "users")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    #[sea_orm(unique)]
    pub email: String,
    pub password_hash: String,
    pub is_admin: bool,
    pub totp_secret: Option<String>,
    pub pending_totp_secret: Option<String>,
    #[sea_orm(default_value = false)]
    pub email_two_factor: bool,
}

/// A user owns servers; the relation is declared on the owning side only,
/// because the panel never walks from a user to its servers through `SeaORM`.
#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
