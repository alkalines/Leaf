//! Shared fakes for the host facts tests.

use std::sync::Mutex;

use async_trait::async_trait;
use host_facts::{HostFacts, HostFactsError, HostFactsSource, LoadAverage};

/// A source that returns canned facts or a canned failure and counts reads.
pub struct FakeSource {
    outcome: Mutex<Result<HostFacts, String>>,
    calls: Mutex<usize>,
}

impl FakeSource {
    #[must_use]
    pub fn healthy(facts: HostFacts) -> Self {
        Self {
            outcome: Mutex::new(Ok(facts)),
            calls: Mutex::new(0),
        }
    }

    #[must_use]
    pub fn failing(reason: &str) -> Self {
        Self {
            outcome: Mutex::new(Err(reason.to_owned())),
            calls: Mutex::new(0),
        }
    }

    #[must_use]
    pub fn calls(&self) -> usize {
        *self.calls.lock().expect("not poisoned")
    }
}

#[async_trait]
impl HostFactsSource for FakeSource {
    async fn facts(&self) -> Result<HostFacts, HostFactsError> {
        *self.calls.lock().expect("not poisoned") += 1;
        match &*self.outcome.lock().expect("not poisoned") {
            Ok(facts) => Ok(facts.clone()),
            Err(reason) => Err(HostFactsError::Unavailable {
                reason: reason.clone(),
            }),
        }
    }
}

/// Facts with an unnormalized IPv6 address and a duplicate entry.
pub fn sample_facts() -> HostFacts {
    HostFacts::new(
        12.5,
        LoadAverage::new(0.5, 0.25, 0.1).expect("sample load average is valid"),
        8192,
        2048,
        vec![
            "127.0.0.1".to_owned(),
            "2001:0db8::1".to_owned(),
            "127.0.0.1".to_owned(),
        ],
        "6.12.1",
        "x86_64",
    )
    .expect("sample facts are valid")
}
