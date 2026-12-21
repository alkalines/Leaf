# Tasks

## 1. Domain capacity shortages

- [x] 1.1 Add `Node::capacity_shortages` returning per-resource shortages (requested and available amounts, honoring overallocation) and unit tests for each resource, unlimited overallocation, and no shortage
- [x] 1.2 Use the shortages in `app-servers` `create` so the conflict names the node and each blocking resource with amounts, and name the node in the no-free-allocation and offline-node refusals; update service tests

## 2. Failure reasons in the interface

- [x] 2.1 Show a failed server's `error_reason` under the status badge in the server list's status column; test renders it and hides it when empty
- [x] 2.2 Show `error_reason` below the name and status in the server-scoped sidebar; test renders it and hides it when empty
- [x] 2.3 Update `docs/agents/interface-design.md` with the failure-reason line convention

## 3. Verification

- [x] 3.1 `openspec validate --all --strict` passes
- [x] 3.2 Frontend `bun run lint`, `bun run format:check`, and `bun test` pass
- [x] 3.3 Backend checks: touched crates formatted, clippy-clean, and tested on the host toolchain; container-only `just verify` (test-db, e2e) blocked because Docker is unreachable
