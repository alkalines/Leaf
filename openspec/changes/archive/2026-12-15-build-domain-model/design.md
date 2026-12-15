# Design

## Context

`docs/agents/base.md` Phase 1 and `docs/agents/architecture.md` fix the crate map and dependency graph. `kernel` holds ids, `DomainError`, and the `Clock` port; `domain-*` depend only on `kernel` and plain crates. The scaffold already created these crates empty, with the `fakes` feature reserved.

## Goals / Non-Goals

**Goals:**
- Ports (`UserRepository`, `NodeRepository`, `NodeGateway`, `ServerRepository`, `JobQueue`) defined in `domain`, so persistence, services, and HTTP build against them without touching adapters.
- Every port's fake lives in its own `domain-*` crate behind `fakes`, so app and HTTP tests assemble services over fakes with no IO.
- Value objects validate at construction, so an invalid value cannot travel between layers.

**Non-Goals:**
- Persistence, service logic, and transport. Phase 1 has no IO.
- Allocation modeling beyond what Phase 2's table needs; allocations are added with persistence.

## Decisions

- **Newtypes for ids and resources** (`UserId`, `NodeId`, `ServerId`, `MemoryMb`, `DiskGb`, `CpuCores`) instead of bare `Uuid`/`u64`: a wrong argument is a compile error, and construction validates range. Alternative rejected: primitives plus runtime checks in every service.
- **State machine on the entity** (`Server::mark_running` and friends), returning `DomainError::Conflict` on an invalid transition. Alternative rejected: a separate transition table, which splits the rule from the data it guards.
- **Ports are small and specific** (`NodeGateway` for agent calls, `JobQueue` for enqueueing) rather than one god trait: each adapter implements one contract suite, per `docs/agents/testing.md`.
- **`Clock` port in `kernel`** so liveness stamps and timestamps come from a `FixedClock` in tests. Alternative rejected: `jiff::Timestamp::now()` inline, which makes time-dependent tests flaky.
- **`ServerSpec` built through a builder** because most fields are optional; the builder validates the resource values once.

## Risks / Trade-offs

- [Fakes drift from real adapters] → the same contract suite runs against the fake and the real adapter at the database level (Phase 2).
- [State machine too strict for later features] → transitions are methods on the entity, so adding one is a local change with its own test.
