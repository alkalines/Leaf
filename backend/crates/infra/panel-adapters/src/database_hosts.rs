//! MySQL and MariaDB database host adapter through `sqlx`.
//!
//! This is the only place the panel talks to a non-node host. Every statement
//! quotes its identifiers and literals, and each operation opens a short-lived
//! connection with the host's administrator credentials.

use domain_databases::host::DatabaseHost as HostRecord;
use domain_databases::naming::{quote_identifier, quote_literal};
use domain_databases::ports::DatabaseHost;
use leaf_kernel::error::DomainError;
use sqlx::Connection as _;
use sqlx::mysql::{MySqlConnectOptions, MySqlConnection};
use tokio::process::Command;

/// Runs database, user, grant, and password DDL against a configured host.
#[derive(Debug, Clone, Copy, Default)]
pub struct SqlxDatabaseHost;

impl SqlxDatabaseHost {
    /// Build the adapter.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    async fn execute(
        &self,
        host: &HostRecord,
        admin_password: &str,
        statement: &str,
    ) -> Result<(), DomainError> {
        let options = MySqlConnectOptions::new()
            .host(host.hostname())
            .port(host.port())
            .username(host.admin_username())
            .password(admin_password);
        let mut connection = MySqlConnection::connect_with(&options)
            .await
            .map_err(|error| DomainError::unavailable(format!("database host: {error}")))?;
        // Every identifier and literal in the generated statement is quoted
        // above, so the dynamic SQL is safe to hand to sqlx.
        let result = sqlx::query(sqlx::AssertSqlSafe(statement.to_owned()))
            .execute(&mut connection)
            .await;
        let _ = connection.close().await;
        result
            .map(|_| ())
            .map_err(|error| DomainError::unavailable(format!("database host: {error}")))
    }
}

#[async_trait::async_trait]
impl DatabaseHost for SqlxDatabaseHost {
    async fn create_database(
        &self,
        host: &HostRecord,
        admin_password: &str,
        database: &str,
    ) -> Result<(), DomainError> {
        self.execute(host, admin_password, &create_database_sql(database))
            .await
    }

    async fn create_user(
        &self,
        host: &HostRecord,
        admin_password: &str,
        username: &str,
        remote: &str,
        password: &str,
    ) -> Result<(), DomainError> {
        self.execute(
            host,
            admin_password,
            &create_user_sql(username, remote, password),
        )
        .await
    }

    async fn set_connection_limit(
        &self,
        host: &HostRecord,
        admin_password: &str,
        username: &str,
        remote: &str,
        max_connections: Option<u32>,
    ) -> Result<(), DomainError> {
        let limit = max_connections.unwrap_or(0);
        self.execute(
            host,
            admin_password,
            &set_connection_limit_sql(username, remote, limit),
        )
        .await
    }

    async fn grant(
        &self,
        host: &HostRecord,
        admin_password: &str,
        database: &str,
        username: &str,
        remote: &str,
    ) -> Result<(), DomainError> {
        self.execute(host, admin_password, &grant_sql(database, username, remote))
            .await
    }

    async fn rotate_password(
        &self,
        host: &HostRecord,
        admin_password: &str,
        username: &str,
        remote: &str,
        new_password: &str,
    ) -> Result<(), DomainError> {
        self.execute(
            host,
            admin_password,
            &rotate_password_sql(username, remote, new_password),
        )
        .await
    }

    async fn drop_database(
        &self,
        host: &HostRecord,
        admin_password: &str,
        database: &str,
    ) -> Result<(), DomainError> {
        self.execute(host, admin_password, &drop_database_sql(database))
            .await
    }

    async fn drop_user(
        &self,
        host: &HostRecord,
        admin_password: &str,
        username: &str,
        remote: &str,
    ) -> Result<(), DomainError> {
        self.execute(host, admin_password, &drop_user_sql(username, remote))
            .await
    }

    async fn dump_database(
        &self,
        host: &HostRecord,
        admin_password: &str,
        database: &str,
    ) -> Result<Vec<u8>, DomainError> {
        let output = Command::new("mysqldump")
            .arg("--host")
            .arg(host.hostname())
            .arg("--port")
            .arg(host.port().to_string())
            .arg("--user")
            .arg(host.admin_username())
            .arg("--single-transaction")
            .arg("--skip-lock-tables")
            .arg(database)
            .env("MYSQL_PWD", admin_password)
            .output()
            .await
            .map_err(|error| DomainError::unavailable(format!("mysqldump: {error}")))?;
        if !output.status.success() {
            return Err(DomainError::unavailable(format!(
                "mysqldump failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        Ok(output.stdout)
    }
}

fn create_database_sql(database: &str) -> String {
    format!("CREATE DATABASE {}", quote_identifier(database))
}

fn create_user_sql(username: &str, remote: &str, password: &str) -> String {
    format!(
        "CREATE USER {}@{} IDENTIFIED BY {}",
        quote_literal(username),
        quote_literal(remote),
        quote_literal(password)
    )
}

fn set_connection_limit_sql(username: &str, remote: &str, limit: u32) -> String {
    format!(
        "ALTER USER {}@{} WITH MAX_USER_CONNECTIONS {limit}",
        quote_literal(username),
        quote_literal(remote)
    )
}

fn grant_sql(database: &str, username: &str, remote: &str) -> String {
    format!(
        "GRANT ALL PRIVILEGES ON {}.* TO {}@{}",
        quote_identifier(database),
        quote_literal(username),
        quote_literal(remote)
    )
}

fn rotate_password_sql(username: &str, remote: &str, new_password: &str) -> String {
    format!(
        "ALTER USER {}@{} IDENTIFIED BY {}",
        quote_literal(username),
        quote_literal(remote),
        quote_literal(new_password)
    )
}

fn drop_database_sql(database: &str) -> String {
    format!("DROP DATABASE IF EXISTS {}", quote_identifier(database))
}

fn drop_user_sql(username: &str, remote: &str) -> String {
    format!(
        "DROP USER IF EXISTS {}@{}",
        quote_literal(username),
        quote_literal(remote)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_are_quoted_even_when_they_need_backticks() {
        assert_eq!(
            create_database_sql("abc12345_app"),
            "CREATE DATABASE `abc12345_app`"
        );
        assert_eq!(
            create_database_sql("abc12345_app-db"),
            "CREATE DATABASE `abc12345_app-db`"
        );
        assert_eq!(
            grant_sql("abc12345_app-db", "abc12345_app-db", "%"),
            "GRANT ALL PRIVILEGES ON `abc12345_app-db`.* TO 'abc12345_app-db'@'%'"
        );
        assert_eq!(
            drop_database_sql("abc12345_app-db"),
            "DROP DATABASE IF EXISTS `abc12345_app-db`"
        );
    }

    #[test]
    fn literals_cannot_break_out_of_the_statement() {
        assert_eq!(
            create_user_sql("user", "%", "p'ass"),
            "CREATE USER 'user'@'%' IDENTIFIED BY 'p''ass'"
        );
        assert_eq!(
            rotate_password_sql("user", "127.0.0.1", "a\\b"),
            "ALTER USER 'user'@'127.0.0.1' IDENTIFIED BY 'a\\\\b'"
        );
        assert_eq!(drop_user_sql("user", "%"), "DROP USER IF EXISTS 'user'@'%'");
    }

    #[test]
    fn the_connection_limit_is_an_integer_in_the_statement() {
        assert_eq!(
            set_connection_limit_sql("user", "%", 50),
            "ALTER USER 'user'@'%' WITH MAX_USER_CONNECTIONS 50"
        );
    }
}
