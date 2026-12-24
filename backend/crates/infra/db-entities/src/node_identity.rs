//! The `node_identities` table: registered node hybrid public keys.

use sea_orm::entity::prelude::*;

/// One enrolled node identity public key set.
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "node_identities")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: Uuid,
    pub node_id: Uuid,
    /// The hybrid verifying key as JSON.
    pub signing_public_key: String,
    /// The hybrid KEM encapsulation key as JSON.
    pub kem_public_key: String,
    /// The SHA-256 fingerprint of both public keys.
    pub fingerprint: String,
    pub enrolled_at: DateTimeWithTimeZone,
    pub revoked_at: Option<DateTimeWithTimeZone>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
