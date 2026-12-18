//! The schedule tables: `schedules` and `schedule_tasks`.

/// Per-server cron schedules.
pub mod schedule {
    use sea_orm::entity::prelude::*;

    /// The stored row.
    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "schedules")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub server_id: Uuid,
        pub name: String,
        pub minute: String,
        pub hour: String,
        pub day_of_month: String,
        pub month: String,
        pub day_of_week: String,
        pub timezone: String,
        pub active: bool,
        pub online_only: bool,
        pub processing: bool,
        pub next_run_at: DateTimeWithTimeZone,
        pub created_at: DateTimeWithTimeZone,
        pub updated_at: DateTimeWithTimeZone,
    }

    /// No relation is declared; the adapter queries by server id directly.
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

/// Ordered tasks in a schedule.
pub mod schedule_task {
    use sea_orm::entity::prelude::*;

    /// The stored row.
    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "schedule_tasks")]
    pub struct Model {
        #[sea_orm(primary_key, auto_increment = false)]
        pub id: Uuid,
        pub schedule_id: Uuid,
        pub action: String,
        pub payload: String,
        pub sequence: i32,
        pub offset_seconds: i32,
        pub queued: bool,
        pub continue_on_failure: bool,
    }

    /// No relation is declared; the adapter queries by schedule id directly.
    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}
