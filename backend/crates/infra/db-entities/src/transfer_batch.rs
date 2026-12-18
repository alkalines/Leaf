//! The `transfer_batches` and `transfer_batch_items` tables.

/// One batch transfer record.
pub mod batch {
    use sea_orm::entity::prelude::*;

    /// The stored row.
    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "transfer_batches")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub source_node: Uuid,
        pub target_node: Uuid,
        pub status: String,
        pub created_at: DateTimeWithTimeZone,
        pub finished_at: Option<DateTimeWithTimeZone>,
    }

    /// No relation is declared; adapters filter by the id columns.
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

/// One item of a batch transfer.
pub mod item {
    use sea_orm::entity::prelude::*;

    /// The stored row.
    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "transfer_batch_items")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub batch_id: Uuid,
        #[sea_orm(primary_key, auto_increment = false)]
        pub server_id: Uuid,
        pub position: i32,
        pub status: String,
        pub was_running: bool,
        pub error: Option<String>,
        pub started_at: Option<DateTimeWithTimeZone>,
        #[sea_orm(column_type = "JsonBinary")]
        pub allocations: Json,
        #[sea_orm(column_type = "JsonBinary")]
        pub backups: Json,
    }

    /// No relation is declared; adapters filter by the batch id.
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}
