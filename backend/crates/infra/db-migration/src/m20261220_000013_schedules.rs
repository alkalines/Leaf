//! Per-server cron schedules and their ordered tasks.

use sea_orm_migration::prelude::*;

/// Creates `schedules` and `schedule_tasks`.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(Schedules::Table)
                    .col(
                        ColumnDef::new(Schedules::Id)
                            .uuid()
                            .not_null()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(Schedules::ServerId).uuid().not_null())
                    .col(ColumnDef::new(Schedules::Name).text().not_null())
                    .col(ColumnDef::new(Schedules::Minute).text().not_null())
                    .col(ColumnDef::new(Schedules::Hour).text().not_null())
                    .col(ColumnDef::new(Schedules::DayOfMonth).text().not_null())
                    .col(ColumnDef::new(Schedules::Month).text().not_null())
                    .col(ColumnDef::new(Schedules::DayOfWeek).text().not_null())
                    .col(ColumnDef::new(Schedules::Timezone).text().not_null())
                    .col(ColumnDef::new(Schedules::Active).boolean().not_null())
                    .col(ColumnDef::new(Schedules::OnlineOnly).boolean().not_null())
                    .col(
                        ColumnDef::new(Schedules::NextRunAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(Schedules::CreatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .col(
                        ColumnDef::new(Schedules::UpdatedAt)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_schedules_server")
                            .from(Schedules::Table, Schedules::ServerId)
                            .to(Servers::Table, Servers::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("ix_schedules_server")
                    .table(Schedules::Table)
                    .col(Schedules::ServerId)
                    .to_owned(),
            )
            .await?;

        manager
            .create_table(
                Table::create()
                    .table(ScheduleTasks::Table)
                    .col(
                        ColumnDef::new(ScheduleTasks::Id)
                            .uuid()
                            .not_null()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(ScheduleTasks::ScheduleId).uuid().not_null())
                    .col(ColumnDef::new(ScheduleTasks::Action).text().not_null())
                    .col(ColumnDef::new(ScheduleTasks::Payload).text().not_null())
                    .col(ColumnDef::new(ScheduleTasks::Sequence).integer().not_null())
                    .col(
                        ColumnDef::new(ScheduleTasks::OffsetSeconds)
                            .integer()
                            .not_null(),
                    )
                    .col(ColumnDef::new(ScheduleTasks::Queued).boolean().not_null())
                    .col(
                        ColumnDef::new(ScheduleTasks::ContinueOnFailure)
                            .boolean()
                            .not_null(),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_schedule_tasks_schedule")
                            .from(ScheduleTasks::Table, ScheduleTasks::ScheduleId)
                            .to(Schedules::Table, Schedules::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("ix_schedule_tasks_schedule")
                    .table(ScheduleTasks::Table)
                    .col(ScheduleTasks::ScheduleId)
                    .to_owned(),
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(ScheduleTasks::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Schedules::Table).to_owned())
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum Schedules {
    Table,
    Id,
    ServerId,
    Name,
    Minute,
    Hour,
    DayOfMonth,
    Month,
    DayOfWeek,
    Timezone,
    Active,
    OnlineOnly,
    NextRunAt,
    CreatedAt,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum ScheduleTasks {
    Table,
    Id,
    ScheduleId,
    Action,
    Payload,
    Sequence,
    OffsetSeconds,
    Queued,
    ContinueOnFailure,
}

#[derive(DeriveIden)]
enum Servers {
    Table,
    Id,
}
