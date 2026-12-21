//! Configuration for the panel binaries, loaded with figment.

use figment::Figment;
use figment::providers::{Env, Format, Serialized, Yaml};
use serde::{Deserialize, Serialize};

/// Everything `leaf-api` needs to run.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the configuration struct carries independent feature and security flags"
)]
pub struct ApiConfig {
    /// Where the HTTP listener binds.
    pub bind: String,
    /// The Postgres connection string.
    pub database_url: String,
    /// The installation default language, applied when panel settings are
    /// first created.
    pub default_language: String,
    /// Where the CA and the panel's client certificate live.
    pub pki_dir: String,
    /// The origins the browser may call from.
    pub cors_origins: Vec<String>,
    /// How many seconds a stats stream waits between readings.
    pub stats_interval_ms: u64,
    /// Secret used to encrypt stored credentials at rest.
    pub secret_key: String,
    /// Optional URL of the signed update manifest.
    pub update_url: Option<String>,
    /// HMAC key that verifies update packages.
    pub update_key: String,
    /// How long an idle session stays valid, in seconds.
    pub session_inactivity_seconds: i64,
    /// The absolute lifetime of a remember-me session, in seconds.
    pub session_remember_me_seconds: i64,
    /// The installation two-factor requirement: `none`, `admins`, or `all`.
    pub two_factor_requirement: String,
    /// Whether the session cookie carries the `Secure` attribute.
    ///
    /// Keep `true` behind HTTPS; the development stack serves plain HTTP on
    /// localhost and sets it `false`.
    pub session_cookie_secure: bool,
    /// The secret key used to sign handoff tokens.
    pub handoff_secret: String,
    /// The secret key used to sign legacy instance transfer and backup
    /// credentials. File transfers use panel-signed asymmetric grants.
    pub signed_url_secret: String,
    /// How long a panel-signed file grant stays valid, in seconds.
    pub signed_url_ttl_seconds: i64,
    /// Whether owners may edit server descriptions.
    pub editable_descriptions: bool,
    /// Whether the panel runs in demo mode: settings are locked, token
    /// creation is refused, and accounts keep only read-only server
    /// permissions.
    pub demo_mode: bool,
    /// Whether the configuration source marks runtime settings read-only.
    pub settings_read_only: bool,
    /// Where the installer keeps its installation marker file.
    pub installer_marker_path: String,
    /// Where the installer writes the environment configuration.
    pub installer_environment_file: String,
    /// The egg catalog document the installer's content step offers.
    pub installer_egg_catalog_file: String,
    /// The maximum number of tasks one schedule may hold.
    pub schedule_task_limit: u32,
    /// The panel environment (`production`, `local`, ...).
    pub environment: String,
    /// Whether debug mode is enabled.
    pub debug: bool,
    /// Optional secret that protects the public health endpoint.
    pub health_secret: Option<String>,
    /// The oldest node software version accepted by the health checks.
    pub minimum_node_version: String,
    /// The oldest runtime version accepted by the health checks.
    pub minimum_runtime_version: String,
    /// Runtime extensions the health checks require.
    pub required_extensions: Vec<String>,
    /// How long the scheduler may stay silent before health fails, in seconds.
    pub scheduler_window_seconds: i64,
    /// The lowest acceptable free disk percentage.
    pub disk_free_percent_threshold: u8,
    /// Where the panel keeps data, the installation marker, and the scheduler
    /// heartbeat.
    pub data_dir: String,
    /// Where the panel writes its log files.
    pub log_dir: String,
    /// Optional support endpoint that accepts uploaded panel logs and returns
    /// a link.
    pub support_upload_url: Option<String>,
    /// Outbound mail settings.
    pub mail: MailConfig,
}

/// Build the local development database URL for the published Postgres port.
fn database_url_for_port(port: &str) -> String {
    format!("postgres://leaf:leaf@localhost:{port}/leaf")
}

/// The host Postgres port, from `POSTGRES_PORT` or the development default.
fn postgres_port() -> String {
    std::env::var("POSTGRES_PORT")
        .ok()
        .map(|port| port.trim().to_owned())
        .filter(|port| !port.is_empty())
        .unwrap_or_else(|| "5434".to_owned())
}

fn default_database_url() -> String {
    database_url_for_port(&postgres_port())
}

/// The installation default language, from `APP_LANGUAGE` or the built-in
/// default.
fn installation_language() -> String {
    language_or_default(std::env::var("APP_LANGUAGE").ok().as_deref())
}

/// Trim an installation language value, falling back when it is absent or
/// blank.
fn language_or_default(value: Option<&str>) -> String {
    value
        .map(str::trim)
        .filter(|language| !language.is_empty())
        .unwrap_or(leaf_kernel::language::DEFAULT_LANGUAGE)
        .to_owned()
}

impl Default for ApiConfig {
    fn default() -> Self {
        Self {
            bind: "127.0.0.1:8080".to_owned(),
            database_url: default_database_url(),
            default_language: installation_language(),
            pki_dir: "./data/pki".to_owned(),
            cors_origins: vec!["http://localhost:5173".to_owned()],
            stats_interval_ms: 200,
            secret_key: "leaf-development-secret".to_owned(),
            update_url: None,
            update_key: "leaf-update-key".to_owned(),
            session_inactivity_seconds: 60 * 60 * 12,
            session_remember_me_seconds: 60 * 60 * 24 * 30,
            two_factor_requirement: "none".to_owned(),
            session_cookie_secure: true,
            handoff_secret: "leaf-dev-handoff-secret".to_owned(),
            signed_url_secret: "leaf-dev-signed-url-secret".to_owned(),
            signed_url_ttl_seconds: 900,
            editable_descriptions: true,
            demo_mode: false,
            settings_read_only: false,
            installer_marker_path: "./data/installed".to_owned(),
            installer_environment_file: "./.env".to_owned(),
            installer_egg_catalog_file: "./data/egg-catalog.json".to_owned(),
            schedule_task_limit: 10,
            mail: MailConfig::default(),
            environment: "production".to_owned(),
            debug: false,
            health_secret: None,
            minimum_node_version: "0.0.0".to_owned(),
            minimum_runtime_version: "0.0.0".to_owned(),
            required_extensions: vec!["postgres".to_owned()],
            scheduler_window_seconds: 300,
            disk_free_percent_threshold: 5,
            data_dir: "./data".to_owned(),
            log_dir: "./data/logs".to_owned(),
            support_upload_url: None,
        }
    }
}

impl ApiConfig {
    /// Load the config from `API_` environment variables, `api.yml`, or the
    /// defaults, in that order of priority.
    ///
    /// # Errors
    ///
    /// Returns the figment error when a source is unreadable or a value does not
    /// fit.
    pub fn load() -> Result<Self, Box<figment::Error>> {
        Figment::from(Serialized::defaults(ApiConfig::default()))
            .merge(Yaml::file("api.yml"))
            .merge(Env::prefixed("API_").split("__"))
            .extract()
            .map_err(Box::new)
    }
}

/// Outbound mail configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MailConfig {
    /// The SMTP relay URL; empty logs mail instead of sending.
    pub smtp_url: String,
    /// The relay username, when it authenticates.
    pub username: String,
    /// The relay password.
    pub password: String,
    /// The From address.
    pub from: String,
    /// The panel's public base URL, used in emailed links.
    pub public_url: String,
}

impl Default for MailConfig {
    fn default() -> Self {
        Self {
            smtp_url: String::new(),
            username: String::new(),
            password: String::new(),
            from: "panel@localhost".to_owned(),
            public_url: "http://localhost:5173".to_owned(),
        }
    }
}

/// Everything `leaf-worker` needs to run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkerConfig {
    /// The Postgres connection string.
    pub database_url: String,
    /// The installation default language, applied when panel settings are
    /// first created.
    pub default_language: String,
    /// Where the CA and the panel's client certificate live.
    pub pki_dir: String,
    /// Where the panel keeps data, including managed extensions and the
    /// scheduler heartbeat.
    pub data_dir: String,
    /// How often the node heartbeat runs, in seconds.
    pub heartbeat_seconds: u64,
    /// How long the job backend waits between fetches, in milliseconds.
    ///
    /// This is the worker's job latency: a job waits at most this long after it
    /// is enqueued. The apalis default of 30s makes every action feel hung.
    pub job_poll_interval_ms: u64,
    /// How often the worker scans for due schedules, in seconds.
    pub schedule_poll_seconds: u64,
    /// How often the worker prunes stale in-progress backups, in seconds.
    pub backup_prune_seconds: u64,
    /// How often the worker prunes activity records and webhook deliveries,
    /// in seconds.
    pub retention_prune_seconds: u64,
    /// Secret used to decrypt stored credentials, shared with the panel.
    pub secret_key: String,
    /// Secret key used to sign legacy instance transfer credentials.
    pub signed_url_secret: String,
    /// How long an instance transfer credential stays valid, in seconds.
    pub signed_url_ttl_seconds: i64,
    /// Where the worker writes its log files.
    pub log_dir: String,
}

impl Default for WorkerConfig {
    fn default() -> Self {
        Self {
            database_url: default_database_url(),
            default_language: installation_language(),
            pki_dir: "./data/pki".to_owned(),
            data_dir: "./data".to_owned(),
            heartbeat_seconds: 30,
            job_poll_interval_ms: 500,
            schedule_poll_seconds: 15,
            backup_prune_seconds: 60,
            retention_prune_seconds: 3600,
            secret_key: "leaf-development-secret".to_owned(),
            signed_url_secret: "leaf-dev-signed-url-secret".to_owned(),
            signed_url_ttl_seconds: 900,
            log_dir: "./data/logs".to_owned(),
        }
    }
}

impl WorkerConfig {
    /// Load the config from `WORKER_` environment variables, `worker.yml`, or
    /// the defaults, in that order of priority.
    ///
    /// # Errors
    ///
    /// Returns the figment error when a source is unreadable or a value does not
    /// fit.
    pub fn load() -> Result<Self, Box<figment::Error>> {
        Figment::from(Serialized::defaults(WorkerConfig::default()))
            .merge(Yaml::file("worker.yml"))
            .merge(Env::prefixed("WORKER_").split("__"))
            .extract()
            .map_err(Box::new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_api_defaults_are_complete() {
        let config = ApiConfig::default();

        assert!(config.bind.contains(':'));
        assert!(config.database_url.starts_with("postgres://"));
        assert_eq!(config.cors_origins, ["http://localhost:5173"]);
        assert!(config.stats_interval_ms > 0);
        assert!(config.session_inactivity_seconds > 0);
        assert_eq!(config.schedule_task_limit, 10);
        assert!(config.session_remember_me_seconds > config.session_inactivity_seconds);
        assert_eq!(config.two_factor_requirement, "none");
        assert_ne!(config.handoff_secret, "");
    }

    #[test]
    fn the_session_cookie_is_secure_by_default() {
        assert!(ApiConfig::default().session_cookie_secure);
    }

    #[test]
    fn the_worker_defaults_are_complete() {
        let config = WorkerConfig::default();

        assert!(config.database_url.starts_with("postgres://"));
        assert_eq!(config.heartbeat_seconds, 30);
        assert_eq!(config.job_poll_interval_ms, 500);
        assert_eq!(config.retention_prune_seconds, 3600);
    }

    #[test]
    fn the_default_database_url_uses_the_published_postgres_port() {
        assert_eq!(
            database_url_for_port("5434"),
            "postgres://leaf:leaf@localhost:5434/leaf"
        );
        assert_eq!(
            database_url_for_port("6000"),
            "postgres://leaf:leaf@localhost:6000/leaf"
        );
        assert!(
            ApiConfig::default()
                .database_url
                .starts_with("postgres://leaf:leaf@localhost:")
        );
        assert_eq!(
            ApiConfig::default().database_url,
            WorkerConfig::default().database_url
        );
    }

    #[test]
    fn the_installation_language_defaults_to_the_built_in_language_and_honours_app_language() {
        assert_eq!(
            language_or_default(None),
            leaf_kernel::language::DEFAULT_LANGUAGE
        );
        assert_eq!(language_or_default(Some(" pt-BR ")), "pt-BR");
        assert_eq!(
            language_or_default(Some("   ")),
            leaf_kernel::language::DEFAULT_LANGUAGE
        );
    }

    #[test]
    fn the_api_and_worker_defaults_carry_the_installation_language() {
        assert_eq!(
            ApiConfig::default().default_language,
            WorkerConfig::default().default_language
        );
        if std::env::var_os("APP_LANGUAGE").is_none() {
            assert_eq!(
                ApiConfig::default().default_language,
                leaf_kernel::language::DEFAULT_LANGUAGE
            );
        }
    }
}
