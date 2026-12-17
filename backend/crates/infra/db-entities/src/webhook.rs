//! The webhook tables: `webhooks` and `webhook_deliveries`.

/// Webhook configurations.
pub mod configuration {
    use sea_orm::entity::prelude::*;

    /// The stored row.
    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "webhooks")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub name: String,
        pub description: Option<String>,
        pub endpoint: String,
        #[sea_orm(column_type = "JsonBinary")]
        pub events: Json,
        pub webhook_type: String,
        pub payload_template: Option<String>,
        #[sea_orm(column_type = "JsonBinary")]
        pub headers: Json,
        pub secret: String,
        pub scope: String,
        pub server_id: Option<Uuid>,
        pub deleted_at: Option<DateTimeWithTimeZone>,
    }

    /// No relation is declared; the adapter queries deliveries directly.
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

/// Webhook delivery attempts.
pub mod webhook_delivery {
    use sea_orm::entity::prelude::*;

    /// The stored row.
    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "webhook_deliveries")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub webhook_id: Uuid,
        pub event: String,
        pub endpoint_host: String,
        #[sea_orm(column_type = "JsonBinary")]
        pub payload: Json,
        pub success: bool,
        pub status: Option<i32>,
        pub error: Option<String>,
        pub attempted_at: DateTimeWithTimeZone,
    }

    /// No relation is declared; the adapter queries by the webhook id column.
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}
