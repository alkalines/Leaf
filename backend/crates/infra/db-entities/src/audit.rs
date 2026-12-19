//! Audit ledger tables: entries, subjects, and the hash-chain head.

/// One immutable audit ledger entry.
pub mod audit_entry {
    use sea_orm::entity::prelude::*;

    /// The stored row.
    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "audit_entries")]
    pub struct Model {
        /// Entry identifier.
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        /// Idempotency key.
        pub event_id: Uuid,
        /// Chain sequence number.
        pub sequence: i64,
        /// When the audited operation occurred.
        pub occurred_at: DateTimeWithTimeZone,
        /// When the entry was recorded.
        pub recorded_at: DateTimeWithTimeZone,
        /// Event category.
        pub category: String,
        /// Event name.
        pub event: String,
        /// Outcome.
        pub outcome: String,
        /// Actor kind.
        pub actor_type: String,
        /// Actor identifier.
        pub actor_id: Option<Uuid>,
        /// Actor display label.
        pub actor_label: Option<String>,
        /// Actor role or system rule.
        pub actor_role: Option<String>,
        /// Authentication method.
        pub auth_method: Option<String>,
        /// API token used.
        pub token_id: Option<Uuid>,
        /// Entry source.
        pub source: String,
        /// Organization context.
        pub organization_id: Option<Uuid>,
        /// Server context.
        pub server_id: Option<Uuid>,
        /// Node context.
        pub node_id: Option<Uuid>,
        /// Primary subject type.
        pub subject_type: String,
        /// Primary subject identifier.
        pub subject_id: String,
        /// Primary subject label.
        pub subject_label: Option<String>,
        /// Client address.
        pub ip: Option<String>,
        /// Client user agent.
        pub user_agent: Option<String>,
        /// Correlation identifier.
        pub correlation_id: Uuid,
        /// Intent identifier.
        pub intent_id: Option<Uuid>,
        /// Changed fields.
        #[sea_orm(column_type = "JsonBinary")]
        pub changes: Json,
        /// Redacted properties.
        #[sea_orm(column_type = "JsonBinary")]
        pub properties: Json,
        /// Previous entry hash.
        pub prev_hash: Option<Vec<u8>>,
        /// Entry hash.
        pub hash: Vec<u8>,
    }

    /// No relation is declared; the adapter queries explicitly.
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

/// An additional subject of an audit entry.
pub mod audit_subject {
    use sea_orm::entity::prelude::*;

    /// The stored row.
    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "audit_subjects")]
    pub struct Model {
        /// Entry identifier.
        #[sea_orm(primary_key, auto_increment = false)]
        pub entry_id: Uuid,
        /// Subject type.
        #[sea_orm(primary_key, auto_increment = false)]
        pub subject_type: String,
        /// Subject identifier.
        #[sea_orm(primary_key, auto_increment = false)]
        pub subject_id: String,
        /// Subject label.
        pub subject_label: Option<String>,
    }

    /// No relation is declared; the adapter queries explicitly.
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

/// The singleton head of the audit hash chain.
pub mod audit_chain_head {
    use sea_orm::entity::prelude::*;

    /// The stored row.
    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "audit_chain_head")]
    pub struct Model {
        /// Singleton identifier, always 1.
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: i32,
        /// Sequence of the last appended entry.
        pub last_sequence: i64,
        /// Hash of the last appended entry.
        pub last_hash: Option<Vec<u8>>,
    }

    /// No relation is declared; the adapter queries explicitly.
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}
