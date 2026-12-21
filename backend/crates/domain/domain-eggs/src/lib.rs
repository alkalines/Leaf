//! Eggs: reusable game server templates and their validated variables.

pub mod catalog;
pub mod egg;
pub mod features;
pub mod ports;
pub mod variable;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use catalog::{
    CachedCatalog, CatalogEntry, DEFAULT_EGG_CATALOG_URL, EggCatalogIndex, GithubRepository,
    GithubSource, RepositoryDocument, parse_catalog_index, parse_github_repository,
    parse_github_source,
};
pub use egg::{
    ConfigFile, ConfigReplacement, DEFAULT_EGG_VERSION, Egg, EggSpec, InstallScript,
    LogConfiguration, StartupDetection, deserialize_done_lines,
};
pub use features::{
    DEFAULT_PID_LIMIT, EULA_ENV, EggFeatureRule, EnvironmentFeatureRule, FEATURE_EULA,
    FEATURE_GSL_TOKEN, FEATURE_JAVA_VERSION, FEATURE_PID_LIMIT, FEATURE_STEAM_DISK_SPACE,
    FeatureEffects, FeatureRegistry, GSL_TOKEN_ENV, GslTokenRule, JAVA_VERSION_ENV,
    JavaVersionRule, MinecraftEulaRule, PidLimitRule, STEAM_MIN_DISK_SPACE_MB, ServerFeatureInput,
    SteamDiskSpaceRule, java_major_version,
};
pub use ports::{
    EggCatalogCache, EggCatalogSource, EggRepository, EggUpdateSource, EggUsage,
    EggVariableRepository,
};
pub use variable::{
    EggVariable, RESERVED_ENV_NAMES, VariableSpec, deserialize_rules, is_reserved_env_name,
    resolve_values, validate_env_name, validate_value,
};

#[cfg(feature = "fakes")]
#[cfg(test)]
mod contract_tests {
    use std::sync::Arc;

    use super::fakes::{InMemoryEggRepository, InMemoryEggVariableRepository};
    use super::ports::{
        EggRepository, EggVariableRepository, run_egg_contract, run_egg_variable_contract,
    };

    #[tokio::test]
    async fn in_memory_egg_repository_honours_the_contract() {
        run_egg_contract(|| Arc::new(InMemoryEggRepository::default()) as Arc<dyn EggRepository>)
            .await;
    }

    #[tokio::test]
    async fn in_memory_egg_variable_repository_honours_the_contract() {
        run_egg_variable_contract(|| {
            Arc::new(InMemoryEggVariableRepository::default()) as Arc<dyn EggVariableRepository>
        })
        .await;
    }
}
