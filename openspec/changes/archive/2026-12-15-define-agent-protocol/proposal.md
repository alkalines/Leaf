# Proposal

## Why

The panel and the node agent need a shared wire contract before either side can be built. This is Phase 3 of the build-out described in `docs/agents/base.md`.

## What Changes

- `proto/agent/v1/agent.proto` defining the `agent.v1.NodeAgent` service: node info, node and instance stats streams, instance create (progress stream), delete, power action, status, and a bidirectional console stream.
- `InstanceKind` (VM, container, game) and message shapes carrying cpu, memory, disk, image, and provider extras.
- Codegen in the `proto` crate plus gRPC health checking.

## Capabilities

### New Capabilities
- `agent-protocol`: the gRPC contract between panel and node agent, and the guarantees each side can rely on.

### Modified Capabilities

(none)

## Impact

`backend/crates/proto`. The agent (Phase 4), the panel's `agent-client` (Phase 5), and every panel↔node interaction afterwards build on these messages.
