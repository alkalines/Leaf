//! tracing initialisation shared by every binary.

use tracing_subscriber::EnvFilter;

/// Install the tracing subscriber the binaries log through.
///
/// The filter comes from `RUST_LOG`, defaulting to `info` for the panel and
/// `warn` for its dependencies, so a normal run is quiet without configuration.
pub fn init() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,hyper=warn,sqlx=warn,sea_orm=warn"));

    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .compact()
        .init();
}
