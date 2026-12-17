//! Activity log and subject tables.

use sea_orm_migration::prelude::*;

/// Creates `activity_logs` and `activity_subjects`.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(ActivityLogs::Table)
                    .col(
                        ColumnDef::new(ActivityLogs::Id)
                            .uuid()
                            .not_null()
                            .primary_key(),
                    )
                    .col(ColumnDef::new(ActivityLogs::Event).text().not_null())
                    .col(
                        ColumnDef::new(ActivityLogs::At)
                            .timestamp_with_time_zone()
                            .not_null(),
                    )
                    .col(ColumnDef::new(ActivityLogs::Actor).uuid())
                    .col(ColumnDef::new(ActivityLogs::Ip).text().not_null())
                    .col(ColumnDef::new(ActivityLogs::Description).text())
                    .col(
                        ColumnDef::new(ActivityLogs::Properties)
                            .json_binary()
                            .not_null(),
                    )
                    .col(ColumnDef::new(ActivityLogs::AccessToken).uuid())
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("ix_activity_logs_at")
                    .table(ActivityLogs::Table)
                    .col(ActivityLogs::At)
                    .to_owned(),
            )
            .await?;

        manager
            .create_table(
                Table::create()
                    .table(ActivitySubjects::Table)
                    .col(
                        ColumnDef::new(ActivitySubjects::ActivityId)
                            .uuid()
                            .not_null(),
                    )
                    .col(ColumnDef::new(ActivitySubjects::Kind).text().not_null())
                    .col(
                        ColumnDef::new(ActivitySubjects::SubjectId)
                            .text()
                            .not_null(),
                    )
                    .primary_key(
                        Index::create()
                            .col(ActivitySubjects::ActivityId)
                            .col(ActivitySubjects::Kind)
                            .col(ActivitySubjects::SubjectId),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_activity_subjects_log")
                            .from(ActivitySubjects::Table, ActivitySubjects::ActivityId)
                            .to(ActivityLogs::Table, ActivityLogs::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .name("ix_activity_subjects_subject")
                    .table(ActivitySubjects::Table)
                    .col(ActivitySubjects::Kind)
                    .col(ActivitySubjects::SubjectId)
                    .to_owned(),
            )
            .await?;

        manager
            .get_connection()
            .execute_unprepared(
                "create function activity_logs_append_only() returns trigger language plpgsql as $$
                 begin
                   if tg_op = 'DELETE' and current_setting('leaf.activity_prune', true) = 'on' then
                     return old;
                   end if;
                   raise exception 'activity_logs is append-only';
                 end $$;
                 create trigger activity_logs_append_only
                   before update or delete on activity_logs
                   for each row execute function activity_logs_append_only();",
            )
            .await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "drop trigger if exists activity_logs_append_only on activity_logs;
                 drop function if exists activity_logs_append_only();",
            )
            .await?;
        manager
            .drop_table(Table::drop().table(ActivitySubjects::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(ActivityLogs::Table).to_owned())
            .await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum ActivityLogs {
    Table,
    Id,
    Event,
    At,
    Actor,
    Ip,
    Description,
    Properties,
    AccessToken,
}

#[derive(DeriveIden)]
enum ActivitySubjects {
    Table,
    ActivityId,
    Kind,
    SubjectId,
}
