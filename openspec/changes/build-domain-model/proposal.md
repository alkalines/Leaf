# Proposal

## Why

The scaffold declares an empty crate graph; the domain layer must exist before persistence, services, and HTTP can be built against it. This is Phase 1 of the build-out described in `docs/agents/base.md`.

## What Changes

- `kernel`: typed ids, `DomainError`, and the `Clock` port shared by every layer.
- `domain-users`, `domain-nodes`, `domain-servers`: entities, value objects, repository/gateway ports, each with a `fakes` feature for tests.
- The `Server` state machine: `provisioning → running ⇄ stopped`, and from any state to `error` or `deleting`, with invalid transitions rejected.

## Capabilities

### New Capabilities
- `users`: accounts that log into the panel, own servers, and administer the installation.
- `nodes`: compute nodes that host server instances and run the panel's agent.
- `servers`: server instances (VMs, containers, game servers) users create and control.

### Modified Capabilities

(none — no main specs exist yet)

## Impact

`backend/crates/shared/kernel`, `backend/crates/domain/*`. Pure Rust plus `serde`, `thiserror`, `async-trait`, `futures`; no IO. Everything downstream (persistence, services, HTTP) is written against these ports.
