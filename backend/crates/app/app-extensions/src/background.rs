//! Runs background tasks registered by enabled extensions.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use domain_extensions::{ExtensionExecutor, ExtensionPointRegistry};
use leaf_kernel::clock::Clock;

/// The outcome of one background task invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundTaskOutcome {
    /// The extension that contributed the task.
    pub extension: String,
    /// The task name.
    pub task: String,
    /// Whether the run succeeded.
    pub result: Result<(), String>,
}

/// Runs registered extension background tasks when their interval elapses.
pub struct BackgroundTaskRunner {
    registry: Arc<ExtensionPointRegistry>,
    executor: Arc<dyn ExtensionExecutor>,
    clock: Arc<dyn Clock>,
    last_runs: Mutex<BTreeMap<String, i64>>,
}

impl BackgroundTaskRunner {
    /// Build the runner over the extension point registry and executor.
    #[must_use]
    pub fn new(
        registry: Arc<ExtensionPointRegistry>,
        executor: Arc<dyn ExtensionExecutor>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            registry,
            executor,
            clock,
            last_runs: Mutex::new(BTreeMap::new()),
        }
    }

    /// Run every registered background task whose interval has elapsed,
    /// recording one outcome per invocation. A failing task does not stop the
    /// remaining tasks.
    pub fn run_due(&self) -> Vec<BackgroundTaskOutcome> {
        let now = self.clock.now().as_second();
        let mut outcomes = Vec::new();
        for (extension, task) in self.registry.background_tasks_with_owner() {
            let interval = i64::try_from(task.interval_seconds).unwrap_or(i64::MAX);
            let key = format!("{extension}:{}", task.name);
            let due = {
                let mut last_runs = self
                    .last_runs
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                let due = last_runs
                    .get(&key)
                    .is_none_or(|last| now.saturating_sub(*last) >= interval);
                if due {
                    last_runs.insert(key, now);
                }
                due
            };
            if !due {
                continue;
            }
            let result = self
                .executor
                .execute_background_task(&extension, &task.name)
                .map_err(|error| error.to_string());
            outcomes.push(BackgroundTaskOutcome {
                extension,
                task: task.name,
                result,
            });
        }
        outcomes
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use domain_access::ServerPermission;
    use domain_extensions::{ExtensionExecutor, ResolvedExtensionPoints, TaskTypeDefinition};
    use leaf_kernel::error::DomainError;
    use leaf_kernel::fakes::FixedClock;

    use super::*;

    #[derive(Default)]
    struct RecordingExecutor {
        tasks: Mutex<Vec<(String, String, String)>>,
        background: Mutex<Vec<(String, String)>>,
        fail: bool,
    }

    impl ExtensionExecutor for RecordingExecutor {
        fn execute_task(
            &self,
            extension: &str,
            action: &str,
            payload: &str,
        ) -> Result<(), DomainError> {
            self.tasks.lock().expect("lock").push((
                extension.to_owned(),
                action.to_owned(),
                payload.to_owned(),
            ));
            Ok(())
        }

        fn execute_background_task(&self, extension: &str, name: &str) -> Result<(), DomainError> {
            self.background
                .lock()
                .expect("lock")
                .push((extension.to_owned(), name.to_owned()));
            if self.fail {
                Err(DomainError::unavailable("extension failed"))
            } else {
                Ok(())
            }
        }
    }

    fn registry_with_prune() -> Arc<ExtensionPointRegistry> {
        let registry = Arc::new(ExtensionPointRegistry::new());
        registry
            .register(
                "audit",
                ResolvedExtensionPoints {
                    task_types: vec![TaskTypeDefinition {
                        action: "audit_flush".into(),
                        permission: ServerPermission::StartupUpdate,
                    }],
                    background_tasks: vec![domain_extensions::BackgroundTaskDefinition {
                        name: "audit_prune".into(),
                        interval_seconds: 60,
                    }],
                    ..ResolvedExtensionPoints::default()
                },
            )
            .expect("points register");
        registry
    }

    #[test]
    fn background_tasks_run_on_their_interval() {
        let registry = registry_with_prune();
        let executor = Arc::new(RecordingExecutor::default());
        let clock = FixedClock::new("2026-12-15T10:00:00Z".parse().expect("instant"));
        let runner = BackgroundTaskRunner::new(
            Arc::clone(&registry),
            executor.clone(),
            Arc::new(clock.clone()),
        );

        let first = runner.run_due();
        assert_eq!(
            first,
            vec![BackgroundTaskOutcome {
                extension: "audit".to_owned(),
                task: "audit_prune".to_owned(),
                result: Ok(()),
            }]
        );
        assert!(runner.run_due().is_empty(), "not due again immediately");

        clock.advance(59);
        assert!(runner.run_due().is_empty(), "still inside the interval");

        clock.advance(1);
        assert_eq!(runner.run_due().len(), 1, "due after 60 seconds");
        assert_eq!(
            executor.background.lock().expect("lock").clone(),
            vec![
                ("audit".to_owned(), "audit_prune".to_owned()),
                ("audit".to_owned(), "audit_prune".to_owned()),
            ]
        );

        registry.unregister("audit");
        clock.advance(60);
        assert!(runner.run_due().is_empty(), "unregistered tasks do not run");
    }

    #[test]
    fn failing_background_task_records_failure_and_keeps_running() {
        let registry = registry_with_prune();
        let executor = Arc::new(RecordingExecutor {
            fail: true,
            ..RecordingExecutor::default()
        });
        let clock = FixedClock::new("2026-12-15T10:00:00Z".parse().expect("instant"));
        let runner = BackgroundTaskRunner::new(registry, executor, Arc::new(clock.clone()));

        let first = runner.run_due();
        assert_eq!(first.len(), 1);
        assert!(first[0].result.is_err());

        clock.advance(60);
        assert_eq!(
            runner.run_due().len(),
            1,
            "the task runs again after its interval"
        );
    }
}
