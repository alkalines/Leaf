//! The web-interface overhaul schema: device sessions, usernames, profile
//! preferences, roles, organizations, API keys, settings, and auth support
//! tables.

use sea_orm_migration::prelude::*;

/// Applies the additive schema changes for the overhauled interface.
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        extend_users(manager).await?;
        extend_servers(manager).await?;
        create_device_sessions(manager).await?;
        create_roles(manager).await?;
        create_organizations(manager).await?;
        create_api_keys(manager).await?;
        create_settings(manager).await?;
        create_auth_tables(manager).await?;
        create_sso_challenges(manager).await?;

        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(SsoChallenges::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(EmailChanges::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Passkeys::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(LinkedIdentities::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(IdentityProviders::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(AuthTokens::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Settings::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(ApiKeys::Table).to_owned())
            .await?;
        manager
            .drop_table(
                Table::drop()
                    .table(OrganizationInvitations::Table)
                    .to_owned(),
            )
            .await?;
        manager
            .drop_table(Table::drop().table(OrganizationMembers::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Organizations::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(RoleAssignments::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(Roles::Table).to_owned())
            .await?;
        manager
            .drop_table(Table::drop().table(DeviceSessions::Table).to_owned())
            .await?;

        for column in [Servers::OwnerType] {
            manager
                .alter_table(
                    Table::alter()
                        .table(Servers::Table)
                        .drop_column(column)
                        .to_owned(),
                )
                .await?;
        }

        for column in [
            Users::Username,
            Users::DisplayName,
            Users::Language,
            Users::Timezone,
            Users::Appearance,
            Users::Avatar,
            Users::Customization,
            Users::EmailVerified,
            Users::ExternalId,
            Users::ExternallyManaged,
            Users::RecoveryCodes,
            Users::EmailMfaEnabled,
        ] {
            manager
                .alter_table(
                    Table::alter()
                        .table(Users::Table)
                        .drop_column(column)
                        .to_owned(),
                )
                .await?;
        }

        Ok(())
    }
}

async fn extend_users(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    for statement in [
        "ALTER TABLE users ADD COLUMN username TEXT UNIQUE",
        "ALTER TABLE users ADD COLUMN display_name TEXT",
        "ALTER TABLE users ADD COLUMN language TEXT",
        "ALTER TABLE users ADD COLUMN timezone TEXT",
        "ALTER TABLE users ADD COLUMN appearance TEXT",
        "ALTER TABLE users ADD COLUMN avatar TEXT",
        "ALTER TABLE users ADD COLUMN customization JSONB NOT NULL DEFAULT '{}'::jsonb",
        "ALTER TABLE users ADD COLUMN email_verified BOOLEAN NOT NULL DEFAULT FALSE",
        "ALTER TABLE users ADD COLUMN external_id TEXT UNIQUE",
        "ALTER TABLE users ADD COLUMN externally_managed BOOLEAN NOT NULL DEFAULT FALSE",
        "ALTER TABLE users ADD COLUMN recovery_codes JSONB NOT NULL DEFAULT '[]'::jsonb",
        "ALTER TABLE users ADD COLUMN email_mfa_enabled BOOLEAN NOT NULL DEFAULT FALSE",
    ] {
        manager
            .get_connection()
            .execute_unprepared(statement)
            .await?;
    }

    Ok(())
}

async fn extend_servers(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    // The owner is polymorphic (a user or an organization), so the original
    // user-only foreign key no longer applies.
    manager
        .get_connection()
        .execute_unprepared("ALTER TABLE servers DROP CONSTRAINT IF EXISTS fk_servers_owner")
        .await?;
    manager
        .get_connection()
        .execute_unprepared(
            "ALTER TABLE servers ADD COLUMN owner_type TEXT NOT NULL DEFAULT 'user'",
        )
        .await?;

    Ok(())
}

async fn create_device_sessions(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_table(
            Table::create()
                .table(DeviceSessions::Table)
                .col(
                    ColumnDef::new(DeviceSessions::Id)
                        .uuid()
                        .not_null()
                        .primary_key(),
                )
                .col(ColumnDef::new(DeviceSessions::UserId).uuid().not_null())
                .col(ColumnDef::new(DeviceSessions::Name).string().not_null())
                .col(ColumnDef::new(DeviceSessions::Ip).string().null())
                .col(ColumnDef::new(DeviceSessions::UserAgent).text().null())
                .col(
                    ColumnDef::new(DeviceSessions::CreatedAt)
                        .timestamp_with_time_zone()
                        .not_null(),
                )
                .col(
                    ColumnDef::new(DeviceSessions::LastActiveAt)
                        .timestamp_with_time_zone()
                        .not_null(),
                )
                .col(
                    ColumnDef::new(DeviceSessions::ExpiresAt)
                        .timestamp_with_time_zone()
                        .not_null(),
                )
                .col(
                    ColumnDef::new(DeviceSessions::RememberMe)
                        .boolean()
                        .not_null()
                        .default(false),
                )
                .foreign_key(
                    ForeignKey::create()
                        .name("fk_device_sessions_user")
                        .from(DeviceSessions::Table, DeviceSessions::UserId)
                        .to(Users::Table, Users::Id)
                        .on_delete(ForeignKeyAction::Cascade),
                )
                .to_owned(),
        )
        .await?;

    manager
        .create_index(
            Index::create()
                .name("ix_device_sessions_user")
                .table(DeviceSessions::Table)
                .col(DeviceSessions::UserId)
                .to_owned(),
        )
        .await
}

async fn create_roles(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_table(
            Table::create()
                .table(Roles::Table)
                .col(ColumnDef::new(Roles::Id).uuid().not_null().primary_key())
                .col(ColumnDef::new(Roles::Name).string().not_null().unique_key())
                .col(ColumnDef::new(Roles::Permissions).json_binary().not_null())
                .col(ColumnDef::new(Roles::NodeIds).json_binary().null())
                .col(
                    ColumnDef::new(Roles::BuiltIn)
                        .boolean()
                        .not_null()
                        .default(false),
                )
                .to_owned(),
        )
        .await?;

    manager
        .create_table(
            Table::create()
                .table(RoleAssignments::Table)
                .col(
                    ColumnDef::new(RoleAssignments::Id)
                        .uuid()
                        .not_null()
                        .primary_key(),
                )
                .col(ColumnDef::new(RoleAssignments::UserId).uuid().not_null())
                .col(ColumnDef::new(RoleAssignments::RoleId).uuid().not_null())
                .foreign_key(
                    ForeignKey::create()
                        .name("fk_role_assignments_user")
                        .from(RoleAssignments::Table, RoleAssignments::UserId)
                        .to(Users::Table, Users::Id)
                        .on_delete(ForeignKeyAction::Cascade),
                )
                .foreign_key(
                    ForeignKey::create()
                        .name("fk_role_assignments_role")
                        .from(RoleAssignments::Table, RoleAssignments::RoleId)
                        .to(Roles::Table, Roles::Id)
                        .on_delete(ForeignKeyAction::Cascade),
                )
                .to_owned(),
        )
        .await?;

    manager
        .create_index(
            Index::create()
                .name("uq_role_assignments_user_role")
                .table(RoleAssignments::Table)
                .col(RoleAssignments::UserId)
                .col(RoleAssignments::RoleId)
                .unique()
                .to_owned(),
        )
        .await
}

async fn create_organizations(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_table(
            Table::create()
                .table(Organizations::Table)
                .col(
                    ColumnDef::new(Organizations::Id)
                        .uuid()
                        .not_null()
                        .primary_key(),
                )
                .col(
                    ColumnDef::new(Organizations::Slug)
                        .string()
                        .not_null()
                        .unique_key(),
                )
                .col(ColumnDef::new(Organizations::Name).string().not_null())
                .col(ColumnDef::new(Organizations::Logo).text().null())
                .to_owned(),
        )
        .await?;

    manager
        .create_table(
            Table::create()
                .table(OrganizationMembers::Table)
                .col(
                    ColumnDef::new(OrganizationMembers::Id)
                        .uuid()
                        .not_null()
                        .primary_key(),
                )
                .col(
                    ColumnDef::new(OrganizationMembers::OrganizationId)
                        .uuid()
                        .not_null(),
                )
                .col(
                    ColumnDef::new(OrganizationMembers::UserId)
                        .uuid()
                        .not_null(),
                )
                .col(
                    ColumnDef::new(OrganizationMembers::Role)
                        .string()
                        .not_null(),
                )
                .col(
                    ColumnDef::new(OrganizationMembers::JoinedAt)
                        .timestamp_with_time_zone()
                        .not_null(),
                )
                .foreign_key(
                    ForeignKey::create()
                        .name("fk_organization_members_organization")
                        .from(
                            OrganizationMembers::Table,
                            OrganizationMembers::OrganizationId,
                        )
                        .to(Organizations::Table, Organizations::Id)
                        .on_delete(ForeignKeyAction::Cascade),
                )
                .foreign_key(
                    ForeignKey::create()
                        .name("fk_organization_members_user")
                        .from(OrganizationMembers::Table, OrganizationMembers::UserId)
                        .to(Users::Table, Users::Id)
                        .on_delete(ForeignKeyAction::Cascade),
                )
                .to_owned(),
        )
        .await?;

    manager
        .create_index(
            Index::create()
                .name("uq_organization_members_org_user")
                .table(OrganizationMembers::Table)
                .col(OrganizationMembers::OrganizationId)
                .col(OrganizationMembers::UserId)
                .unique()
                .to_owned(),
        )
        .await?;

    create_invitations_table(manager).await
}

async fn create_invitations_table(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_table(
            Table::create()
                .table(OrganizationInvitations::Table)
                .col(
                    ColumnDef::new(OrganizationInvitations::Id)
                        .uuid()
                        .not_null()
                        .primary_key(),
                )
                .col(
                    ColumnDef::new(OrganizationInvitations::OrganizationId)
                        .uuid()
                        .not_null(),
                )
                .col(
                    ColumnDef::new(OrganizationInvitations::Email)
                        .string()
                        .not_null(),
                )
                .col(
                    ColumnDef::new(OrganizationInvitations::Role)
                        .string()
                        .not_null(),
                )
                .col(
                    ColumnDef::new(OrganizationInvitations::InvitedBy)
                        .uuid()
                        .not_null(),
                )
                .col(
                    ColumnDef::new(OrganizationInvitations::ExpiresAt)
                        .timestamp_with_time_zone()
                        .not_null(),
                )
                .col(
                    ColumnDef::new(OrganizationInvitations::AcceptedAt)
                        .timestamp_with_time_zone()
                        .null(),
                )
                .col(
                    ColumnDef::new(OrganizationInvitations::RejectedAt)
                        .timestamp_with_time_zone()
                        .null(),
                )
                .foreign_key(
                    ForeignKey::create()
                        .name("fk_organization_invitations_organization")
                        .from(
                            OrganizationInvitations::Table,
                            OrganizationInvitations::OrganizationId,
                        )
                        .to(Organizations::Table, Organizations::Id)
                        .on_delete(ForeignKeyAction::Cascade),
                )
                .to_owned(),
        )
        .await
}

async fn create_api_keys(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_table(
            Table::create()
                .table(ApiKeys::Table)
                .col(ColumnDef::new(ApiKeys::Id).uuid().not_null().primary_key())
                .col(ColumnDef::new(ApiKeys::OwnerType).string().not_null())
                .col(ColumnDef::new(ApiKeys::OwnerId).uuid().not_null())
                .col(ColumnDef::new(ApiKeys::CreatedBy).uuid().not_null())
                .col(ColumnDef::new(ApiKeys::Name).string().not_null())
                .col(
                    ColumnDef::new(ApiKeys::Prefix)
                        .string()
                        .not_null()
                        .unique_key(),
                )
                .col(ColumnDef::new(ApiKeys::SecretHash).text().not_null())
                .col(ColumnDef::new(ApiKeys::Scope).json_binary().not_null())
                .col(
                    ColumnDef::new(ApiKeys::ExpiresAt)
                        .timestamp_with_time_zone()
                        .null(),
                )
                .col(ColumnDef::new(ApiKeys::AllowedIps).json_binary().not_null())
                .col(
                    ColumnDef::new(ApiKeys::LastUsedAt)
                        .timestamp_with_time_zone()
                        .null(),
                )
                .col(
                    ColumnDef::new(ApiKeys::RevokedAt)
                        .timestamp_with_time_zone()
                        .null(),
                )
                .col(
                    ColumnDef::new(ApiKeys::CreatedAt)
                        .timestamp_with_time_zone()
                        .not_null(),
                )
                .to_owned(),
        )
        .await
}

async fn create_settings(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_table(
            Table::create()
                .table(Settings::Table)
                .col(
                    ColumnDef::new(Settings::Key)
                        .string()
                        .not_null()
                        .primary_key(),
                )
                .col(ColumnDef::new(Settings::Value).json_binary().not_null())
                .to_owned(),
        )
        .await
}

async fn create_auth_tables(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_table(
            Table::create()
                .table(AuthTokens::Table)
                .col(
                    ColumnDef::new(AuthTokens::Id)
                        .uuid()
                        .not_null()
                        .primary_key(),
                )
                .col(ColumnDef::new(AuthTokens::Kind).string().not_null())
                .col(ColumnDef::new(AuthTokens::UserId).uuid().not_null())
                .col(
                    ColumnDef::new(AuthTokens::TokenHash)
                        .text()
                        .not_null()
                        .unique_key(),
                )
                .col(
                    ColumnDef::new(AuthTokens::ExpiresAt)
                        .timestamp_with_time_zone()
                        .not_null(),
                )
                .col(
                    ColumnDef::new(AuthTokens::UsedAt)
                        .timestamp_with_time_zone()
                        .null(),
                )
                .col(
                    ColumnDef::new(AuthTokens::CreatedAt)
                        .timestamp_with_time_zone()
                        .not_null(),
                )
                .foreign_key(
                    ForeignKey::create()
                        .name("fk_auth_tokens_user")
                        .from(AuthTokens::Table, AuthTokens::UserId)
                        .to(Users::Table, Users::Id)
                        .on_delete(ForeignKeyAction::Cascade),
                )
                .to_owned(),
        )
        .await?;

    create_sso_tables(manager).await
}

async fn create_sso_tables(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_table(
            Table::create()
                .table(IdentityProviders::Table)
                .col(
                    ColumnDef::new(IdentityProviders::Id)
                        .uuid()
                        .not_null()
                        .primary_key(),
                )
                .col(ColumnDef::new(IdentityProviders::Kind).string().not_null())
                .col(
                    ColumnDef::new(IdentityProviders::ProviderId)
                        .string()
                        .not_null(),
                )
                .col(ColumnDef::new(IdentityProviders::Issuer).text().null())
                .col(
                    ColumnDef::new(IdentityProviders::ClientId)
                        .text()
                        .not_null(),
                )
                .col(
                    ColumnDef::new(IdentityProviders::ClientSecret)
                        .text()
                        .not_null(),
                )
                .col(ColumnDef::new(IdentityProviders::Scopes).text().not_null())
                .col(
                    ColumnDef::new(IdentityProviders::CallbackUrl)
                        .text()
                        .not_null(),
                )
                .col(
                    ColumnDef::new(IdentityProviders::Enabled)
                        .boolean()
                        .not_null()
                        .default(false),
                )
                .col(
                    ColumnDef::new(IdentityProviders::OrganizationId)
                        .uuid()
                        .null(),
                )
                .to_owned(),
        )
        .await?;

    create_linked_identity_tables(manager).await
}

async fn create_linked_identity_tables(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_table(
            Table::create()
                .table(LinkedIdentities::Table)
                .col(
                    ColumnDef::new(LinkedIdentities::Id)
                        .uuid()
                        .not_null()
                        .primary_key(),
                )
                .col(ColumnDef::new(LinkedIdentities::UserId).uuid().not_null())
                .col(
                    ColumnDef::new(LinkedIdentities::ProviderId)
                        .string()
                        .not_null(),
                )
                .col(
                    ColumnDef::new(LinkedIdentities::Subject)
                        .text()
                        .not_null()
                        .unique_key(),
                )
                .col(ColumnDef::new(LinkedIdentities::Email).string().null())
                .foreign_key(
                    ForeignKey::create()
                        .name("fk_linked_identities_user")
                        .from(LinkedIdentities::Table, LinkedIdentities::UserId)
                        .to(Users::Table, Users::Id)
                        .on_delete(ForeignKeyAction::Cascade),
                )
                .to_owned(),
        )
        .await?;

    manager
        .create_table(
            Table::create()
                .table(Passkeys::Table)
                .col(ColumnDef::new(Passkeys::Id).uuid().not_null().primary_key())
                .col(ColumnDef::new(Passkeys::UserId).uuid().not_null())
                .col(ColumnDef::new(Passkeys::Name).string().not_null())
                .col(ColumnDef::new(Passkeys::Credential).text().not_null())
                .col(
                    ColumnDef::new(Passkeys::CreatedAt)
                        .timestamp_with_time_zone()
                        .not_null(),
                )
                .foreign_key(
                    ForeignKey::create()
                        .name("fk_passkeys_user")
                        .from(Passkeys::Table, Passkeys::UserId)
                        .to(Users::Table, Users::Id)
                        .on_delete(ForeignKeyAction::Cascade),
                )
                .to_owned(),
        )
        .await?;

    manager
        .create_table(
            Table::create()
                .table(EmailChanges::Table)
                .col(
                    ColumnDef::new(EmailChanges::Id)
                        .uuid()
                        .not_null()
                        .primary_key(),
                )
                .col(ColumnDef::new(EmailChanges::UserId).uuid().not_null())
                .col(ColumnDef::new(EmailChanges::OldEmail).string().not_null())
                .col(ColumnDef::new(EmailChanges::NewEmail).string().not_null())
                .col(
                    ColumnDef::new(EmailChanges::ChangedAt)
                        .timestamp_with_time_zone()
                        .not_null(),
                )
                .foreign_key(
                    ForeignKey::create()
                        .name("fk_email_changes_user")
                        .from(EmailChanges::Table, EmailChanges::UserId)
                        .to(Users::Table, Users::Id)
                        .on_delete(ForeignKeyAction::Cascade),
                )
                .to_owned(),
        )
        .await?;

    create_sso_challenges(manager).await
}

async fn create_sso_challenges(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_table(
            Table::create()
                .table(SsoChallenges::Table)
                .col(
                    ColumnDef::new(SsoChallenges::Key)
                        .text()
                        .not_null()
                        .primary_key(),
                )
                .col(ColumnDef::new(SsoChallenges::Value).text().not_null())
                .col(
                    ColumnDef::new(SsoChallenges::CreatedAt)
                        .timestamp_with_time_zone()
                        .not_null(),
                )
                .to_owned(),
        )
        .await
}

#[derive(DeriveIden)]
enum Users {
    Table,
    Username,
    DisplayName,
    Language,
    Timezone,
    Appearance,
    Avatar,
    Customization,
    EmailVerified,
    ExternalId,
    ExternallyManaged,
    RecoveryCodes,
    EmailMfaEnabled,
    Id,
}

#[derive(DeriveIden)]
enum Servers {
    Table,
    OwnerType,
}

#[derive(DeriveIden)]
enum DeviceSessions {
    Table,
    Id,
    UserId,
    Name,
    Ip,
    UserAgent,
    CreatedAt,
    LastActiveAt,
    ExpiresAt,
    RememberMe,
}

#[derive(DeriveIden)]
enum Roles {
    Table,
    Id,
    Name,
    Permissions,
    NodeIds,
    BuiltIn,
}

#[derive(DeriveIden)]
enum RoleAssignments {
    Table,
    Id,
    UserId,
    RoleId,
}

#[derive(DeriveIden)]
enum Organizations {
    Table,
    Id,
    Slug,
    Name,
    Logo,
}

#[derive(DeriveIden)]
enum OrganizationMembers {
    Table,
    Id,
    OrganizationId,
    UserId,
    Role,
    JoinedAt,
}

#[derive(DeriveIden)]
enum OrganizationInvitations {
    Table,
    Id,
    OrganizationId,
    Email,
    Role,
    InvitedBy,
    ExpiresAt,
    AcceptedAt,
    RejectedAt,
}

#[derive(DeriveIden)]
enum ApiKeys {
    Table,
    Id,
    OwnerType,
    OwnerId,
    CreatedBy,
    Name,
    Prefix,
    SecretHash,
    Scope,
    ExpiresAt,
    AllowedIps,
    LastUsedAt,
    RevokedAt,
    CreatedAt,
}

#[derive(DeriveIden)]
enum Settings {
    Table,
    Key,
    Value,
}

#[derive(DeriveIden)]
enum AuthTokens {
    Table,
    Id,
    Kind,
    UserId,
    TokenHash,
    ExpiresAt,
    UsedAt,
    CreatedAt,
}

#[derive(DeriveIden)]
enum IdentityProviders {
    Table,
    Id,
    Kind,
    ProviderId,
    Issuer,
    ClientId,
    ClientSecret,
    Scopes,
    CallbackUrl,
    Enabled,
    OrganizationId,
}

#[derive(DeriveIden)]
enum LinkedIdentities {
    Table,
    Id,
    UserId,
    ProviderId,
    Subject,
    Email,
}

#[derive(DeriveIden)]
enum Passkeys {
    Table,
    Id,
    UserId,
    Name,
    Credential,
    CreatedAt,
}

#[derive(DeriveIden)]
enum EmailChanges {
    Table,
    Id,
    UserId,
    OldEmail,
    NewEmail,
    ChangedAt,
}

#[derive(DeriveIden)]
enum SsoChallenges {
    Table,
    Key,
    Value,
    CreatedAt,
}
