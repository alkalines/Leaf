//! `PgNodeIdentityRepository`: the `node_identities` table behind the
//! `NodeIdentityRepository` port.

use async_trait::async_trait;
use db_entities::node_identity;
use domain_nodes::{NodeIdentity, NodeIdentityRepository};
use leaf_kernel::error::DomainError;
use leaf_kernel::id::NodeId;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, Set,
    TransactionTrait,
};

/// Stores registered node identity public keys in Postgres.
#[derive(Debug, Clone)]
pub struct PgNodeIdentityRepository {
    connection: DatabaseConnection,
}

impl PgNodeIdentityRepository {
    /// Wrap an open connection.
    #[must_use]
    pub fn new(connection: DatabaseConnection) -> Self {
        Self { connection }
    }
}

#[async_trait]
impl NodeIdentityRepository for PgNodeIdentityRepository {
    async fn bind(&self, identity: &NodeIdentity) -> Result<(), DomainError> {
        let signing = serde_json::to_string(identity.identity().signing())
            .map_err(|error| DomainError::validation("signing_public_key", error.to_string()))?;
        let kem = serde_json::to_string(identity.identity().kem())
            .map_err(|error| DomainError::validation("kem_public_key", error.to_string()))?;
        let tx = self
            .connection
            .begin()
            .await
            .map_err(crate::error::from_db_err)?;

        let active = node_identity::Entity::find()
            .filter(node_identity::Column::NodeId.eq(identity.node_id().as_uuid()))
            .filter(node_identity::Column::RevokedAt.is_null())
            .all(&tx)
            .await
            .map_err(crate::error::from_db_err)?;
        let revoked_at = crate::timestamp::to_db(identity.enrolled_at());
        for row in active {
            let mut active_model: node_identity::ActiveModel = row.into();
            active_model.revoked_at = Set(Some(revoked_at));
            active_model
                .update(&tx)
                .await
                .map_err(crate::error::from_db_err)?;
        }

        node_identity::ActiveModel {
            id: Set(uuid::Uuid::new_v4()),
            node_id: Set(identity.node_id().as_uuid()),
            signing_public_key: Set(signing),
            kem_public_key: Set(kem),
            fingerprint: Set(identity.fingerprint().to_owned()),
            enrolled_at: Set(crate::timestamp::to_db(identity.enrolled_at())),
            revoked_at: Set(identity.revoked_at().map(crate::timestamp::to_db)),
        }
        .insert(&tx)
        .await
        .map_err(crate::error::from_db_err)?;

        tx.commit().await.map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn find_active(&self, node_id: NodeId) -> Result<Option<NodeIdentity>, DomainError> {
        let row = node_identity::Entity::find()
            .filter(node_identity::Column::NodeId.eq(node_id.as_uuid()))
            .filter(node_identity::Column::RevokedAt.is_null())
            .order_by_desc(node_identity::Column::EnrolledAt)
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.as_ref().map(to_domain).transpose()
    }

    async fn find_active_by_fingerprint(
        &self,
        fingerprint: &str,
    ) -> Result<Option<NodeIdentity>, DomainError> {
        let row = node_identity::Entity::find()
            .filter(node_identity::Column::Fingerprint.eq(fingerprint))
            .filter(node_identity::Column::RevokedAt.is_null())
            .order_by_desc(node_identity::Column::EnrolledAt)
            .one(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        row.as_ref().map(to_domain).transpose()
    }

    async fn revoke(&self, node_id: NodeId, at: jiff::Timestamp) -> Result<(), DomainError> {
        let active = node_identity::Entity::find()
            .filter(node_identity::Column::NodeId.eq(node_id.as_uuid()))
            .filter(node_identity::Column::RevokedAt.is_null())
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        let revoked_at = crate::timestamp::to_db(at);
        for row in active {
            let mut active_model: node_identity::ActiveModel = row.into();
            active_model.revoked_at = Set(Some(revoked_at));
            active_model
                .update(&self.connection)
                .await
                .map_err(crate::error::from_db_err)?;
        }
        Ok(())
    }

    async fn delete_for_node(&self, node_id: NodeId) -> Result<(), DomainError> {
        node_identity::Entity::delete_many()
            .filter(node_identity::Column::NodeId.eq(node_id.as_uuid()))
            .exec(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        Ok(())
    }

    async fn list_for_node(&self, node_id: NodeId) -> Result<Vec<NodeIdentity>, DomainError> {
        let rows = node_identity::Entity::find()
            .filter(node_identity::Column::NodeId.eq(node_id.as_uuid()))
            .order_by_desc(node_identity::Column::EnrolledAt)
            .all(&self.connection)
            .await
            .map_err(crate::error::from_db_err)?;
        rows.iter().map(to_domain).collect()
    }
}

fn to_domain(row: &node_identity::Model) -> Result<NodeIdentity, DomainError> {
    let signing: pq_envelope::HybridVerifyingKey = serde_json::from_str(&row.signing_public_key)
        .map_err(|error| DomainError::validation("signing_public_key", error.to_string()))?;
    let kem: pq_envelope::HybridKemPublicKey = serde_json::from_str(&row.kem_public_key)
        .map_err(|error| DomainError::validation("kem_public_key", error.to_string()))?;
    let identity = pq_envelope::IdentityPublic::new(signing, kem);
    if identity.fingerprint() != row.fingerprint {
        return Err(DomainError::validation(
            "fingerprint",
            "does not match the stored public keys",
        ));
    }
    Ok(NodeIdentity::restore(
        NodeId::from_uuid(row.node_id),
        identity,
        crate::timestamp::from_db(row.enrolled_at),
        row.revoked_at.map(crate::timestamp::from_db),
    ))
}
