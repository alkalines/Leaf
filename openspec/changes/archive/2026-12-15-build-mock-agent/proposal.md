# Proposal

## Why

The protocol exists but nothing serves it; an agent in mock mode lets the panel's whole stack be built and tested before any real provider (Incus, Wings) is wired. This is Phase 4 of the build-out described in `docs/agents/base.md`.

## What Changes

- `agent-core`: the `InstanceProvider` port, the `ProviderRegistry` that dispatches by instance kind, and a `MockProvider` that simulates provisioning, emits stats, and echoes the console.
- `agent-grpc`: the `NodeAgent` gRPC service over the registry, speaking the messages from `define-agent-protocol`.
- `bins/agent`: the agent binary with configuration, mandatory mTLS, health, and reflection.

## Capabilities

### New Capabilities
- `agent-protocol`: the agent answers the calls the protocol defines, with mock behavior.

### Modified Capabilities

(none — the capability is new; the delta below is its first requirement set)

## Impact

`backend/crates/node/agent-core`, `node/agent-grpc`, `bins/agent`. Unblocks `build-panel-infrastructure` (Phase 5), which tests `AgentPool` against this agent.
