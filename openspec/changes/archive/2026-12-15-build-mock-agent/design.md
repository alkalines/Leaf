# Design

## Context

`docs/agents/node.md` fixes the runtime shape: the agent is a tonic server dispatching to providers, and `MockProvider` is the default mode of `just agent`. The messages and stubs come from `define-agent-protocol`; the ports come from `build-domain-model` (kernel ids, `Clock`).

## Goals / Non-Goals

**Goals:**
- `agent-core` free of transport: the port, the registry, and the mock live there and are unit-tested without gRPC.
- One place (the registry in `bins/agent`) that knows which provider serves which kind; Phase 10's real providers plug in there without touching `agent-grpc`.
- The binary refuses to start without certificates, so no TLS-less path can exist even accidentally.

**Non-Goals:**
- Real providers (Phase 10), persistence, or anything panel-side.

## Decisions

- **`InstanceProvider` as the one port** (create/delete/power/status/stats/console) rather than per-operation ports: a provider is a unit, the contract suite exercises it as one, and `MockProvider` shares that suite with Incus and Wings later.
- **`ProviderRegistry` with `kinds()`-based dispatch**: the agent asks the registry, not each provider, so adding a provider is registration, not branching. Alternative rejected: if/else over kinds in the service layer.
- **`MockProvider` state in memory** keyed by provider id: provisioning sleeps briefly and streams progress; stats are emitted on an interval; console echoes. This is what `just agent` (mock) serves and what E2E drives from Phase 8 on.
- **`bins/agent` from_config** reads its config (cert paths, provider mode) via figment and exits with a clear error when mTLS material is missing — mandatory, no dev flag, per the repo boundaries.

## Risks / Trade-offs

- [Mock drifts from real providers] → the shared `InstanceProvider` contract suite runs against every implementation.
- [In-memory mock state lost on restart] → acceptable: the mock is for development and tests only; real state lives in providers.
