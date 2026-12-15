# Proposal

## Why

The services and HTTP layers need panel-side machinery — certificates, a pooled agent connection, password and TOTP crypto, and a job queue — that does not belong in any of them. This is Phase 5 of the build-out described in `docs/agents/base.md`.

## What Changes

- `pki`: initialize a certificate authority and issue node and panel-client certificates into `PKI_DIR`.
- `crypto`: Argon2 password hashing and TOTP.
- `agent-client`: `AgentPool`, a lazy gRPC connection pool with reconnection, implementing the `NodeGateway` port against the mock agent.
- `jobs`: apalis-backed `JobQueue` adapter over Postgres.

## Capabilities

### New Capabilities
- `agent-protocol`: the panel's side of the wire — connection pooling and reconnection behavior toward a node agent.

### Modified Capabilities

(none — `agent-protocol` has no main spec yet; this delta extends it)

## Impact

`backend/crates/infra/pki`, `infra/crypto`, `infra/agent-client`, `infra/jobs`. Unblocks `build-app-services` (Phase 6), which receives these adapters as ports.
