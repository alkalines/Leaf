//! Configuration for the panel binaries, loaded with figment.

use figment::Figment;
use figment::providers::{Env, Format, Serialized, Yaml};
use serde::{Deserialize, Serialize};

/// Everything `leaf-api` needs to run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiConfig {
    /// Where the HTTP listener binds.
    pub bind: String,
    /// The Postgres connection string.
    pub database_url: String,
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
}

impl Default for ApiConfig {
    fn default() -> Self {
        Self {
            bind: "127.0.0.1:8080".to_owned(),
            database_url: "postgres://leaf:leaf@localhost:5432/leaf".to_owned(),
            pki_dir: "./data/pki".to_owned(),
            cors_origins: vec!["http://localhost:5173".to_owned()],
            stats_interval_ms: 1_000,
            secret_key: "leaf-development-secret".to_owned(),
            update_url: None,
            update_key: "leaf-update-key".to_owned(),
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

/// Everything `leaf-worker` needs to run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkerConfig {
    /// The Postgres connection string.
    pub database_url: String,
    /// Where the CA and the panel's client certificate live.
    pub pki_dir: String,
    /// How often the node heartbeat runs, in seconds.
    pub heartbeat_seconds: u64,
    /// How long the job backend waits between fetches, in milliseconds.
    ///
    /// This is the worker's job latency: a job waits at most this long after it
    /// is enqueued. The apalis default of 30s makes every action feel hung.
    pub job_poll_interval_ms: u64,
}

impl Default for WorkerConfig {
    fn default() -> Self {
        Self {
            database_url: "postgres://leaf:leaf@localhost:5432/leaf".to_owned(),
            pki_dir: "./data/pki".to_owned(),
            heartbeat_seconds: 30,
            job_poll_interval_ms: 500,
        }
    }
}

impl WorkerConfig {
    /// Load the config from `WORKER_` environment variables, `worker.yml`, or the
    /// defaults, in that order of priority.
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
    }

    #[test]
    fn the_worker_heartbeat_defaults_to_thirty_seconds() {
        assert_eq!(WorkerConfig::default().heartbeat_seconds, 30);
    }

    #[test]
    fn the_job_poll_interval_stays_under_a_second() {
        let interval = WorkerConfig::default().job_poll_interval_ms;

        assert!(
            (1..1_000).contains(&interval),
            "a job must not wait a second to be picked up, got {interval}ms"
        );
    }
}
