---
name: code-practices
description: Write, refactor, review, lint, or test code in this project. Use for any coding task — new features, bug fixes, refactors, reviews, test writing, or lint/format fixes — and whenever deciding between inline code and a helper, typing a boundary, suppressing a lint error, or adding a dependency. Encodes Leaf's code-clarity rules, the Rust and TypeScript lint discipline, the TDD loop, and the OpenSpec-first workflow; complementary to the documentation skill (artifact writing) and the git-commits skill (commit shape).
---

# Code practices

Prefer straightforward code over both dense clusters and fragmented call chains. Optimize for understanding, not minimum line count or maximum abstraction.

## OpenSpec first, for everything

- Behavior lives in `openspec/specs/<capability>/spec.md`; a planned behavior change starts as a change under `openspec/changes/<name>/` (proposal, delta specs, design, checkbox tasks) before code is written. Implement task by task, then `openspec validate --all --strict`, then archive so the delta merges into the specs.
- Specs state observable behavior with WHEN/THEN scenarios mapped to tests. Implementation choices belong in the change's `design.md`, never in a spec. Pure refactors and pure docs changes may set `skip_specs: true` with the reason recorded — everything else needs scenarios before implementation.
- When you change behavior, update the owning spec in the same change. When code and spec disagree, surface the conflict instead of silently deciding which is correct.
- The `openspec-propose` / `openspec-apply-change` skills drive the workflow steps; this skill governs how the resulting code is written. See the documentation skill for writing the artifacts themselves.

## TDD loop

- Every new behavior is born from a **red** test that fails for the right reason, then **green** with the minimum code, then refactor. A bug starts with a red test that reproduces it.
- Scaffolding and configuration files (Cargo.toml, configs, codegen, shadcn components) are validated by the build and E2E, without a red cycle.
- A failing test is information: fix the code, or fix the test with justification. Never weaken an assert, add `#[ignore]`, `.skip`, or a focused test to get green.

## Structure and helpers

- Use descriptive names, ordinary control flow, and whitespace between meaningful phases. Avoid clever expression chains, deeply nested `match`/`if` towers, and packing unrelated work into one statement.
- Before adding a helper, search the owning crate and the layer below for the same behavior, including differently named equivalents. Reuse or extend a compatible helper without weakening its contract; never copy a helper into another crate. Promote genuinely shared behavior to its nearest common owner (`kernel` first), not a catch-all utilities crate.
- Inline one-expression local helpers that only rename or forward a value. Keep a short helper when it names a meaningful formula or domain rule, preserves a type guard or callback identity, defines an API or test seam, or keeps three or more call sites in sync.
- Extract a function when it owns a meaningful policy, isolates a complex operation, or removes real duplication. Split by responsibility, not by an arbitrary line limit; a file past ~300 lines is a signal to split.
- Finish internal refactors by migrating callers and removing obsolete aliases. Keep a deprecated API only when an external contract or a documented compatibility window requires it, and explain that requirement at the declaration.

## Types and boundaries

- Newtypes travel between layers: `UserId`, `Email`, `MemoryMb`. Never pass a raw `String`/`u64` where a value object exists.
- Keep struct fields private and validate invariants in the constructor. State changes through methods (`server.mark_running()`), never by assigning public fields.
- Dependencies enter as `Arc<dyn Port>` with `#[async_trait]`. Services depend on ports, never on concrete infra types.
- No `unwrap()`/`expect()` outside tests and `main`; propagate with `?`. `thiserror` in libs, `anyhow` in bins.
- No `unsafe` (`unsafe_code = "forbid"`). If a dependency forces it, isolate it in one adapter crate and explain why.
- Avoid `as` casts as a shortcut and avoid `clone()` to dodge the borrow checker; restructure the ownership instead. Do not silence a type problem with `#[allow]`.
- Parse untrusted input at the boundary (serde + `garde`), then work with domain types. Never trust client-supplied ids or ownership.
- Every adapter maps explicitly: SeaORM ↔ domain ↔ HTTP DTO ↔ proto. Do not leak `sqlx` rows, `axum` types or proto types into `domain`/`app`.

## Lint and format discipline

- Backend: `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` (both inside `just verify`). Frontend: `bun run lint` (Oxlint and the Leaf plugin rules) and `bun run format:check` (Prettier), both inside `just verify`.
- Fix the warnings your change introduces. Complexity, nesting-depth, unused-code and dead-code warnings are review signals: simplify the logic or delete the code, never shuffle it into a helper or rename it to dodge the lint.
- Suppression is one specific rule on one specific line, with a reason: `#[expect(clippy::…, reason = "…")]` (prefer `expect` over `allow`; an unfulfilled expectation is reported) and `// oxlint-disable-next-line <rule> -- reason` on the line above (or an `oxlint-disable` / `oxlint-enable` region around a multi-line JSX element). Do not weaken `[workspace.lints]`, add crate-wide `#![allow]`, or exclude hand-written code to make a check pass.
- Use an underscore prefix only for intentionally unused bindings required by a contract.
- No `dbg!`, `println!`, `eprintln!` or `console.log` in library/application code; use `tracing` with structured fields, or the frontend's logging helper.
- No commented-out code and no stale comments in logic you touch.
- Keep generated files in sync through their generators and never hand-edit them: `frontend/src/routeTree.gen.ts`, `frontend/src/client/`, `backend/crates/workspace-hack/`, `Cargo.lock`, `frontend/openapi.json`. `backend/crates/workspace-hack` is regenerated with `just hakari`, the client with `just gen-api`.

## Comments and documentation in code

- Use `//!` at the top of every crate: one sentence stating the crate's responsibility, taken from the crate map in `docs/agents/architecture.md`.
- Use `///` beside exported APIs, shared contracts and non-obvious internal contracts. Explain purpose, ownership/authorization assumptions, inputs and outputs, side effects, failures, and retry/idempotency constraints; do not repeat the types or add boilerplate tags.
- Use short `//` comments immediately above the relevant block when names and control flow cannot explain why it exists: authorization checks, ordering or atomicity requirements, retry/streaming hazards, migration fallbacks, protocol quirks, bounds and units. Explain the invariant or consequence — never translate the following line into prose.
- Improve missing documentation in the code you touch instead of creating a Markdown mirror. Written documentation follows the documentation skill.

## Dependencies

- Add with `cargo add` / `bun add` (they pick the current version), declare in `[workspace.dependencies]`, then `just hakari`; run `cargo hakari verify` before committing.
- Prefer maintained libraries and existing workspace crates over homegrown infrastructure. Search the owning crate first and record why reuse does or does not fit.
- Check maintenance, license, versions, auth and migration implications before adopting a library. Add direct dependencies explicitly; avoid parallel implementations or abstractions that cost more maintenance than they save.
- Before using a crate's API, confirm it on docs.rs for the installed version — SeaORM 2.0, axum 0.8, tonic 0.14 and Tailwind v4 differ from older training data.

## Tests and verification

- Test observable behavior and meaningful failure/security boundaries, not implementation details, mock call counts, library behavior, or source-text assertions. Extend focused coverage for actual regressions; do not add suites simply to raise the count, and preserve useful coverage when consolidating.
- `domain`: rules directly (state transitions, value-object validation). `app`: services over **fakes** (`InMemoryUserRepository`, `FakeNodeGateway`, `FakeJobQueue`, `FixedClock`). `http`: routers in memory with `tower::ServiceExt::oneshot`. `node`: `MockProvider` and fakes of `IncusApi`/`WingsClient` behind traits.
- Every port has one contract suite that runs against the fake and against the real adapter. A new port implementation that does not pass it is incomplete.
- Await the event or promise that signals completion, or drive time with `tokio::time::pause` / a fake clock. No `sleep`-based synchronization, no real delays in unit tests, no tautologies, no focused tests.
- A unit test that needs a database is in the wrong layer: move it to the service with fakes. `persistence/tests/` is the only DB-backed suite and uses the real Postgres from `just dev-db`.
- Distinguish unit, database-backed, E2E (API) and browser verification in every report, and state exactly which checks ran. A mocked or offline test is a fast regression check, not integration proof.
- Docker, Incus, `sudo` and the WSL2 guest may or may not be reachable from your terminal; it depends on the environment, so probe instead of assuming. Try the command (or a cheap probe such as `docker ps`) when a step needs it: if it works, use it; if it fails on permission or access, hand the exact command to the user, wait for confirmation, and never escalate with `sudo` yourself. Never assume a container or daemon is running because a compose file exists, and state in your report which steps you ran versus which the user ran (see `AGENTS.md`).

## Leaf profile

- Layers: `bins → http, infra → app → domain → kernel`; `node/*` crates only use `proto`, `kernel`, `pki`. A dependency pointing outward is a bug, not a shortcut. Check with `cargo tree -p <crate>`.
- Backend is a cargo workspace under `backend/`; frontend is Vite + React + TanStack on Bun under `frontend/`. All business rules live in the backend — the frontend only renders and calls the API.
- Commands: `just build-toolchain` once, then `just fmt`, `just lint`, `just test`, `just test-db`, `just e2e`, `just verify`. Cargo runs inside the `backend` container built from `docker/backend.Dockerfile`, which installs the pinned nightly from `backend/rust-toolchain.toml`; if Docker is unreachable, report backend checks as blocked instead of switching channels or installing a toolchain on the host.
- Frontend: `bun` for everything; `src/client/` is generated from the OpenAPI document and must not be edited; route files are generated by the TanStack plugin.
- Everything in the repository is written in English (EN-US), including identifiers, comments, test names and UI strings. See the Language section of `AGENTS.md`.
