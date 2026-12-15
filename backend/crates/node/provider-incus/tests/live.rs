//! A live check against the node's Incus: create, power, read and delete one
//! container through the provider.
//!
//! Ignored by default because it needs the daemon and the socket permissions; it
//! is the manual half of task 1.3, run on the node with
//! `cargo test -p provider-incus --test live -- --ignored --nocapture`.

#![cfg(unix)]

use std::sync::Arc;

use agent_core::kind::InstanceKind;
use agent_core::provider::{
    ConsoleInput, ExternalId, InstanceProvider, PowerAction, RecordingSink,
};
use agent_core::state::InstanceState;
use provider_incus::{IncusApi, IncusProvider, UnixSocketTransport};

#[tokio::test]
#[ignore = "needs the node's Incus daemon"]
async fn a_container_lives_through_the_provider() {
    let transport = UnixSocketTransport::connect().expect("the incus socket is reachable");
    let provider = IncusProvider::new(Arc::new(IncusApi::new(Arc::new(transport))));

    // A real image, because this runs against a real daemon: the contract suite's
    // placeholder name is not something Incus can fetch.
    let spec = agent_core::spec::InstanceSpec::new(
        InstanceKind::Container,
        1,
        512,
        5,
        "images:alpine/3.22",
        std::collections::BTreeMap::new(),
    )
    .expect("a valid spec");
    let mut sink = RecordingSink::default();
    let id = provider
        .create(spec, Box::new(std::mem::take(&mut sink)))
        .await
        .expect("the container is created");

    println!("created {id}");
    assert_eq!(
        provider.status(&id).await.expect("created"),
        InstanceState::Running
    );

    provider
        .power(&id, PowerAction::Stop)
        .await
        .expect("stopped");
    assert_eq!(
        provider.status(&id).await.expect("stopped"),
        InstanceState::Stopped
    );

    provider
        .power(&id, PowerAction::Start)
        .await
        .expect("started");
    assert_eq!(
        provider.status(&id).await.expect("started"),
        InstanceState::Running
    );

    let session = provider.console(&id).await.expect("a console");
    session
        .input
        .send(ConsoleInput::Data(b"echo hi\n".to_vec()))
        .await
        .expect("the session is open");

    provider.delete(&id).await.expect("deleted");
    assert!(matches!(
        provider
            .status(&ExternalId::new(id.as_str()))
            .await
            .expect_err("gone"),
        leaf_kernel::error::DomainError::NotFound { .. }
    ));
}
