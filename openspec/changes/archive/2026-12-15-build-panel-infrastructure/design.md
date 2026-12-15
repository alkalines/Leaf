# Design

## Context

`docs/agents/base.md` Phase 5 and `docs/agents/architecture.md` fix the crate responsibilities. The `NodeGateway` port exists in `domain-nodes`; the mock agent from `build-mock-agent` is the contract-test peer. The panel↔agent channel is always mTLS with certificates from `PKI_DIR`, per the repo boundaries.

## Goals / Non-Goals

**Goals:**
- Every adapter here passes the same contract suite as its fake, so `build-app-services` can be written entirely over ports.
- `AgentPool` satisfies the `NodeGateway` suite against a live mock agent, proving the pool (not just a raw client) honors the port.

**Non-Goals:**
- Business rules: nothing here decides who may do what; that is Phase 6.
- Certificate rotation or production PKI operations: `pki init` and issuing the dev certificates is enough until deployment work exists.

## Decisions

- **`rcgen` for the CA and leaf certificates** in `PKI_DIR` (`init`, `issue_node_cert`, `issue_panel_client_cert`), matching `bins/api`'s future `pki` subcommands. Alternative rejected: openssl CLI wrappers — not portable and not testable.
- **`AgentPool` lazy with reconnection**: tonic clients are cheap to rebuild, the pool keys channels by node address and rebuilds on transport failure, so a node restart is invisible to callers. Alternative rejected: eager long-lived channels — first failure poisons them.
- **Argon2 and TOTP in `crypto`** behind the `PasswordHasher` port; nothing else in the panel touches the algorithms.
- **apalis-postgres for `jobs`** implementing `JobQueue`: durable enqueueing the worker (Phase 7) consumes; the job tables already exist from `build-persistence`.

## Risks / Trade-offs

- [Reconnection storms against a down node] → backoff before rebuild; a call during an outage still fails fast to the caller.
- [Fakes may not cover pool timing] → the `NodeGateway` suite runs against a real spawned mock agent, not just the fake, in this change's tests.
