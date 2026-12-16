//! The access tables: `roles`, `role_assignments`, and `subusers`.
//!

/// One administrative role. The permission set and node restriction live in
/// `payload`; `name` is a lookup column.
pub mod role {
    use sea_orm::entity::prelude::*;

    /// The stored row.
    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "roles")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub name: String,
        #[sea_orm(column_type = "JsonBinary")]
        pub payload: Json,
    }

    /// No relation is declared; the adapter filters by the id column.
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

/// One role assigned to one user.
pub mod role_assignment {
    use sea_orm::entity::prelude::*;

    /// The stored row.
    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "role_assignments")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub user_id: Uuid,
        #[sea_orm(primary_key, auto_increment = false)]
        pub role_id: Uuid,
    }

    /// No relation is declared; the adapter filters by the id columns.
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

/// One subuser assignment. The permission set lives in `payload`.
pub mod subuser {
    use sea_orm::entity::prelude::*;

    /// The stored row.
    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "subusers")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub server_id: Uuid,
        pub user_id: Uuid,
        #[sea_orm(column_type = "JsonBinary")]
        pub payload: Json,
    }

    /// No relation is declared; the adapter filters by the id columns.
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}
