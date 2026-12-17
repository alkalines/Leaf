//! The activity log tables: `activity_logs` and `activity_subjects`.

/// One append-only activity record.
pub mod activity_log {
    use sea_orm::entity::prelude::*;

    /// The stored row.
    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "activity_logs")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub event: String,
        pub at: DateTimeWithTimeZone,
        pub actor: Option<Uuid>,
        pub ip: String,
        pub description: Option<String>,
        #[sea_orm(column_type = "JsonBinary")]
        pub properties: Json,
        pub access_token: Option<Uuid>,
    }

    /// No relation is declared; the adapter filters by the id column.
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

/// One subject an activity record concerns.
pub mod activity_subject {
    use sea_orm::entity::prelude::*;

    /// The stored row.
    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "activity_subjects")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub activity_id: Uuid,
        #[sea_orm(primary_key, auto_increment = false)]
        pub kind: String,
        #[sea_orm(primary_key, auto_increment = false)]
        pub subject_id: String,
    }

    /// No relation is declared; the adapter filters by the activity id column.
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}
