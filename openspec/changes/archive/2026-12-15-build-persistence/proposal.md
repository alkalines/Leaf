# Proposal

## Why

The domain defines ports with no adapters; the panel needs durable storage before any service can run. This is Phase 2 of the build-out described in `docs/agents/base.md`.

## What Changes

- SeaORM migrations for all tables: `users`, `nodes`, `servers`, `allocations`, `power_actions`, plus the schema's job tables.
- SeaORM entities for those tables.
- `persistence` crate with `Pg*Repository` adapters for the domain ports, each validated by the same contract suite as its fake.

## Capabilities

### New Capabilities
- `users`: users persist across restarts, addressed and unique by email.
- `nodes`: nodes persist across restarts with liveness status.
- `servers`: servers and their allocations and power actions persist across restarts.

### Modified Capabilities

(none — no main specs exist yet)

## Impact

`backend/crates/infra/db-entities`, `db-migration`, `persistence`. Postgres via SeaORM 2.x; the `just migrate` and `just test-db` recipes become real.
