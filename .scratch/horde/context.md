# Horde context: Leaf parity port

You are implementing one unit of an OpenSpec change in the Leaf hosting panel.

## Repository

- Root: `C:/Users/User/RustroverProjects/Leaf` (your isolated checkout contains the whole tree).
- Backend: Rust workspace in `backend/` (edition 2024, nightly pinned in `backend/rust-toolchain.toml`).
  Layers: `domain/*` (entities, value objects, ports; no IO), `app/*` (services over ports), `infra/*`
  (adapters: persistence, db-entities, db-migration, crypto, pki, jobs, agent-client, plugin-host, ...),
  `http/*` (axum routers, one crate per resource), `node/*` (agent-core, agent-grpc, providers, wings-shim),
  `bins/*` (composition roots: api, worker, agent). Dependencies point inward:
  `bins -> http, infra -> app -> domain -> kernel`. `domain`/`app` never import `infra`, `http`,
  `sea-orm`, `axum` or `prost`; `node/*` never imports panel crates.
- Frontend: `frontend/` Vite + React + TanStack + shadcn on Bun. Interface only: all business rules
  live in the backend.
- Existing capability specs: `openspec/specs/` (`users`, `sessions`, `servers`, `nodes`, `provisioning`,
  `console`, `http-api`, `agent-protocol`).
- The change being implemented: `openspec/changes/<change>/` with `proposal.md`, `design.md`,
  `tasks.md` and delta specs in `specs/<capability>/spec.md`.

## Where the behavior comes from

1. The capability spec in `openspec/changes/<change>/specs/<capability>/spec.md` is the contract:
   every `### Requirement` and its `#### Scenario` blocks are observable behavior that MUST be
   implemented and covered by a test. A scenario in the spec is the oracle: test expectations come
   from the scenario, never invented.
2. `design.md` fixes the architecture decisions (crate boundaries, ports, permission vocabulary,
   state model). Follow them; when a design decision conflicts with your convenience, the design wins.
3. Reference sources for behavior details:
   - Pelican Panel (PHP/Laravel) source: `C:/Users/User/leaf-horde/refs/pelican/` (read-only).
     Look at `app/`, `routes/`, `database/migrations/`, `tests/` for exact rules, messages and edge
     cases. Do not copy PHP structure; port observable behavior.
   - Virtualizor reference: `C:/Users/User/leaf-horde/refs/virtualizor/` (read-only), plus
     `C:/Users/User/leaf-horde/virtualizor-deobf.md` when present. PHP files are ionCube-protected;
     use `virtualizor.sql` (76 tables), `languages/en.json` (9,170 keys), `sdk/admin.php`,
     `sdk/enduser.php`, `sdk/noc_api.inc`, `distro_list.php`, `docker_images.json`, `conf/` and
     `enduser/themes/` for observable surface. Where the protected code leaves a rule ambiguous,
     implement the spec scenario literally and note the assumption in your report.

## Conventions (enforced by `just lint` and review)

- OOP by composition: structs with private fields, constructors validate invariants, state changes
  through methods. Dependencies enter as `Arc<dyn Port>` with `#[async_trait]`.
- Value objects (newtypes) travel between layers.
- Explicit mapping at every adapter boundary: SeaORM <-> domain <-> HTTP DTO <-> proto.
- Errors: `thiserror` in libs; `DomainError` variants (`Validation`, `NotFound`, `Conflict`,
  `Forbidden`, `Unavailable`) in domain. No `unwrap()` outside tests.
- Logs with `tracing` and structured fields.
- Every `domain-*` exposes `fakes` behind the `fakes` feature; every port has a contract suite
  that runs against the fake and the real adapter.
- HTTP: `http-core::AppState`, `ApiError` (problem+json), `PageQuery`, `CurrentUser`, `AdminOnly`,
  `#[utoipa::path]` annotations. Handlers are thin; rules live in `app-*`.
- Authorization is derived from the verified session in the backend, never from client input.
- Tests: unit tests in the crate (in-memory, fakes, no Docker/DB/network). Router tests with
  `http_core::testing::Harness` and `tower::ServiceExt::oneshot`. Database tests only in
  `persistence/tests` behind `db-tests`. Do not add `#[ignore]`, `.skip`, or loosen asserts.
- English only: code, comments, identifiers, test names, docs.
- Never hand-edit generated files: `frontend/src/routeTree.gen.ts`, `frontend/src/client/`,
  `frontend/openapi.json`, `backend/crates/workspace-hack/`, `Cargo.lock`. Never edit
  `node/wings/` beyond what a task requires.
- New crates: the foundation already created the crate skeletons for both parity changes. Put your
  code in the crate your unit names. Do not create new crates unless the unit spec says so; if you
  must, add the member and workspace dependency yourself and run `cargo hakari generate` is NOT
  available to you, so prefer existing crates.
- Lint: workspace lints are `unsafe_code = "forbid"`, clippy `all` + `pedantic` warnings. Code must
  pass `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --check`.
- Do not weaken a check to pass: no `#[allow]` sweeps, no disabled lint, no deleted assertions.

## Your unit

The unit spec in your prompt names:
- the exact files you may edit or create (your patch is scoped to these paths; anything else is dropped);
- the test command the integration owner runs (for example `cargo nextest run -p domain-access`);
- the OpenSpec task text and the capability spec(s) that own the behavior.

You work in an isolated checkout. Produce a clean, compiling, tested patch. Run only type checks,
lint and your unit's test command locally; the integration owner runs the authoritative test through
the containerized runner.

## Definition of done for a unit

1. Every `### Requirement` scenario of the owning spec that belongs to the unit's task is covered by a
   test whose expectation follows the scenario (and the reference source where it adds detail).
2. `cargo nextest run -p <package> --no-tests=fail` passes, with zero skipped and zero ignored tests.
3. `cargo clippy -p <package> --all-targets -- -D warnings` and `cargo fmt --check` pass.
4. No stubs, placeholders, no-op paths or silent fallbacks: where the spec/reference rejects, return
   that error; where it accepts, implement the behavior.
5. The patch touches only the files your unit spec allows.

## Report format (last lines of your answer)

```
FILES: <comma-separated paths changed>
TESTS: <test file(s) and what they assert>
COMMANDS: <exact commands you ran and their result>
NOTES: <assumptions, ambiguities, or `none`>
```
