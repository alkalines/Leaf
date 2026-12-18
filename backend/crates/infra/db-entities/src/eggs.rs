//! The `eggs` and `egg_variables` tables.

/// One egg aggregate row.
pub mod egg {
    use sea_orm::entity::prelude::*;

    /// The stored row: the serialized egg plus its unique identifier.
    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "eggs")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        #[sea_orm(column_type = "JsonBinary")]
        pub payload: Json,
        pub identifier: String,
    }

    /// No relation is declared; adapters filter by the id columns.
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

/// One egg variable row.
pub mod egg_variable {
    use sea_orm::entity::prelude::*;

    /// The stored row: the serialized variable and its owning egg.
    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "egg_variables")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub egg_id: Uuid,
        #[sea_orm(column_type = "JsonBinary")]
        pub payload: Json,
    }

    /// No relation is declared; adapters filter by the id columns.
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

/// The last egg catalog fetched from the configured index.
pub mod egg_catalog_cache {
    use sea_orm::entity::prelude::*;

    /// One catalog cache document under a fixed key.
    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "egg_catalog_cache")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub key: String,
        #[sea_orm(column_type = "JsonBinary")]
        pub payload: Json,
    }

    /// No relation is declared; the cache is one standalone row.
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}
