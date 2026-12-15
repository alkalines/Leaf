# Proposal

## Why

The API works only if its pieces work together; nothing today proves that a fresh stack — database, migrations, certificates, mock agent, api, worker — comes up green end to end. This is Phase 8 of the build-out described in `docs/agents/base.md`.

## What Changes

- The `e2e` crate: API end-to-end tests driving the full flow with `reqwest` + `tokio-tungstenite`.
- The API part of `just e2e`: brings the stack up from scratch, waits for health, runs the suite, tears everything down even on failure.

## Capabilities

### New Capabilities

(none — this change adds a test harness; it changes no observable behavior beyond what `build-http-api` already specified)

### Modified Capabilities

(none)

## Impact

`backend/crates/e2e`, the `justfile`. The API E2E enters `just verify` at the end of this change, per `docs/agents/base.md`.
