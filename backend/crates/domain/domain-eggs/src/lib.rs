//! Eggs: reusable game server templates and their validated variables.

pub mod egg;
pub mod ports;
pub mod variable;

#[cfg(feature = "fakes")]
pub mod fakes;

pub use egg::{
    ConfigFile, ConfigReplacement, Egg, EggSpec, InstallScript, LogConfiguration, StartupDetection,
    deserialize_done_lines,
};
pub use ports::{EggRepository, EggUsage, EggVariableRepository};
pub use variable::{
    EggVariable, RESERVED_ENV_NAMES, VariableSpec, deserialize_rules, is_reserved_env_name,
    validate_env_name,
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
