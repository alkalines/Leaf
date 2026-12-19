//! `SeaORM` entities for database hosts and server databases.
//!
//! Each table stores its aggregate as jsonb in `payload` beside the lookup
//! columns the domain queries by; the persistence adapter maps the payload to
//! and from the domain entity.

/// The `database_hosts` table.
pub mod database_host {
    use sea_orm::entity::prelude::*;

    /// The stored row.
    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "database_hosts")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        #[sea_orm(column_type = "JsonBinary")]
        pub payload: Json,
        pub name: String,
    }

    /// No relation is declared; adapters filter by the id columns.
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

/// The `server_databases` table.
pub mod server_database {
    use sea_orm::entity::prelude::*;

    /// The stored row.
    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "server_databases")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        #[sea_orm(column_type = "JsonBinary")]
        pub payload: Json,
        pub server_id: Uuid,
        pub host_id: Uuid,
    }

    /// No relation is declared; adapters filter by the id columns.
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}
