//! Operational activity tables: the per-server feed and its subjects.

/// One operational activity record.
pub mod activity_entry {
    use sea_orm::entity::prelude::*;

    /// The stored row.
    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "activity_logs")]
    pub struct Model {
        /// Activity identifier.
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        /// When the activity occurred.
        pub occurred_at: DateTimeWithTimeZone,
        /// Event name.
        pub event: String,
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
        /// Client address.
        pub ip: Option<String>,
        /// Optional description.
        pub description: Option<String>,
        /// Redacted properties.
        #[sea_orm(column_type = "JsonBinary")]
        pub properties: Json,
        /// Server context.
        pub server_id: Option<Uuid>,
        /// Organization context.
        pub organization_id: Option<Uuid>,
        /// Entry source.
        pub source: String,
    }

    /// No relation is declared; the adapter queries explicitly.
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

/// An additional subject of an activity record.
pub mod activity_subject {
    use sea_orm::entity::prelude::*;

    /// The stored row.
    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "activity_subjects")]
    pub struct Model {
        /// Activity identifier.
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
