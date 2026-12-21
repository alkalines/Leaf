# AGENTS.md

Hosting panel in the style of Virtualizor + Pelican: VPS (VMs and containers via Incus) and game servers (fork of Pelican Wings).

- `backend/`: Rust, cargo workspace of small crates (panel + node agents)
- `frontend/`: Vite + React + TanStack + shadcn on Bun. Interface only: all business rules live in the backend
- `node/wings/`: fork of Wings (Go), git submodule
- Current scope: no billing

## Definition of done
All code is born through **TDD**. If a TDD skill is available, load it and follow it. Otherwise the cycle is: **red** (a new test failing for the right reason) → **green** (the minimum code to pass) → **refactor**. A bug starts with a red test that reproduces it.

Scaffolding and configuration files (Cargo.toml, configs, codegen, shadcn components) are validated by the build and by E2E, without a red cycle.

A task is done when:
1. the behavior it implements is written in an OpenSpec change or spec (see [OpenSpec](#openspec));
2. every new behavior was born from a red test;
3. `just verify` is **green**;
4. the report to the user shows the red test, then the green, and the `just verify` output;
5. there is a commit for it, on a task branch;
6. the change's delta specs are synced and the change is archived in the same pull request once its tasks are complete, or every incomplete or blocked task is named in the report.

A failing test is information: fix the code, or fix the test with justification. Keep every test active: no `#[ignore]`, no `.skip`, no loosened asserts. If something cannot run, report the task as incomplete.

## Language

**Everything in this repository is written in English (EN-US)**: documentation, comments, commit messages, identifiers, variable names, test descriptions, UI strings, `justfile` output, and files under `openspec/` and `docs/`. Portuguese or any other language must never appear in files, code or identifiers. If you catch yourself writing or generating non-English content, stop and rewrite it in English before committing. The user chatting with you in another language does not change this: the repository stays English-only.

## Architecture

Ports & adapters, with dependencies pointing inward:
`bins → http, infra → app → domain → kernel`. The `node/*` crates are isolated from the panel and only use `proto`, `kernel` and `pki`.

- `domain`: entities, value objects and **ports** (traits). Pure Rust, no IO.
- `app`: services that receive ports in their constructors.
- `infra`, `http`, `node/provider-*`: **adapters**.
- `bins/*`: **composition roots**, the only place that knows concrete types.

## Conventions

- OOP by composition: struct with private fields and a constructor that validates invariants. State changes through methods (`server.mark_running()`). Dependencies enter as `Arc<dyn Port>`, with `#[async_trait]`.
- Value objects (newtypes) travel between layers: `UserId`, `Email`, `MemoryMb`.
- Every adapter does explicit mapping: SeaORM ↔ domain ↔ HTTP DTO ↔ proto.
- Errors: `thiserror` in libs, `anyhow` in bins, `?` instead of `unwrap()` outside tests.
- Logs with `tracing` and structured fields.
- Dependencies: add with `cargo add`/`bun add` (they pick the current version), declare in `[workspace.dependencies]` and run `cargo hakari generate`.
- Dev builds use Cranelift: `just test`, `just lint` and the dev stack images (`docker/images.Dockerfile`, `BUILD_PROFILE=dev`) compile with the Cargo `dev` profile, which puts workspace crates on Cranelift. Keep the dev environment off `--release`: a change in a base crate rebuilds in ~6s on `dev` and ~80s on `release`. `release` (LLVM) is only for shipped artifacts and load measurements.
- Frontend: `bun` for everything. Every screen and component follows the shared interface specification in `openspec/specs/interface/spec.md`, the guide in `docs/agents/interface.md`, and the design contract in `docs/agents/interface-design.md`: use the shared primitives and shells, keep page-level navigation free of tabs, keep administration navigation in permission-filtered categories, keep motion to color and opacity feedback (the sidebar category disclosure is the one documented exception), page single-endpoint lists on the server through `fetchPage`, and run the interface guards through `bun run lint`. The design contract is normative: any change to visuals, motion, navigation, tables, or copy updates `docs/agents/interface-design.md` and the interface spec in the same change, and every machine-checkable rule gets a lint guard instead of prose alone.

## Git

- Branch per OpenSpec change off `main` (`<type>/<change-name>`), integrated through a pull request targeting `main`. Never commit directly to `main`.
- One commit per completed task group of the change (`tasks.md` checkbox), made after `just verify` is green, in Conventional Commits format (`feat(app-servers): ...`, `test(...)`, `chore(...)`).
- The task marked `[x]` in the change's `tasks.md` goes in the same commit.
- Every AI-assisted commit ends with an `Assisted-by: <Agent>:<model>` trailer (Linux Kernel AI assistant rules). Ask the user for the exact identity when you do not know it; never invent one. Details in the `git-commits` skill.
- Commit, push, and open a pull request only when the user asks.

## OpenSpec

Spec-driven development via [OpenSpec](https://github.com/Fission-AI/OpenSpec): **OpenSpec first, for everything**. Behavior lives in `openspec/specs/<capability>/spec.md`; a planned change starts as `openspec/changes/<name>/` (proposal, delta specs, design, tasks) before code is written. `openspec/config.yaml` holds the project context. Skills live in `.agents/skills/` and `.claude/skills/`.

- Propose: `openspec-propose` (`/openspec-propose "your idea"`; `$openspec-propose` in Codex). Explore before proposing with `openspec-explore`.
- Implement: `openspec-apply-change`, one task at a time; amend the plan with `openspec-update-change`.
- Finish: `openspec validate --all --strict`, then `openspec-archive-change` so the delta merges into `openspec/specs/`. Keep specs in sync with `openspec-sync-specs`. Archive a change as soon as its tasks are complete: never leave a completed change active across sessions or pull requests, and never merge a pull request that implements a change without archiving it or recording why it stays open.
- One change per feature: never append unrelated feature work to an active change just because it is open; create a new change off `main` when the work is not part of the active change's proposal.
- Decisions agreed in chat belong in the change's `design.md`, the owning spec, `docs/agents/interface-design.md`, and a lint guard when machine-checkable — written in the same change, not left implicit in code.
- Specs state observable behavior with WHEN/THEN scenarios mapped to tests. Implementation choices belong in the change's `design.md`, never in a spec. Pure refactors and pure docs changes may set `skip_specs: true` with the reason recorded.
- When behavior changes, update the owning spec in the same change. When code and spec disagree, fix the code or amend the delta spec with the decision recorded before archiving; never silently decide which is right.
- A task stays unchecked when its named verification could not run; state the blocked command and why in the report instead of marking it complete.
- Manage profiles and workflows with `openspec config profile`.
- Everything OpenSpec writes is in English, per the Language section.

## Skills

Project skills live in `.agents/skills/` (mirrored in `.claude/skills/`). Load the matching one before the work it governs:

- `code-practices` — any coding, refactor, review, lint, test or dependency task: code clarity, type boundaries, lint discipline, TDD loop, verification honesty.
- `documentation` — specs, proposals, designs, runbooks, READMEs, bug assessments: where each fact lives, OpenSpec rules, prose style (never hard-wrapped).
- `git-commits` — any `git commit`, amend or squash: Conventional Commits shape, one logical change per commit, the `Assisted-by` trailer.
- `openspec-*` — the OpenSpec workflow steps.

When a skill and this file disagree on general practice, the skill wins and this file gets fixed to match. This file keeps only Leaf-specific product, wiring, and authorization context.

## New versions (your training may have the old ones)

- SeaORM 2.0: `#[sea_orm::model]`, relations on the `Model` itself.
- axum 0.8: routes with `/{id}`.
- tonic 0.14: codegen in `tonic-prost-build`, types in `tonic-prost`.
- Tailwind v4: `@tailwindcss/vite` + `@import "tailwindcss";`.

Before using a crate's API, confirm it on docs.rs for the installed version.

## Boundaries

- **Never commit, push, open a pull request, deploy, publish, or run migrations against a real database without explicit authorization.** Inspect the target and the command before operating on it.
- **Probe, don't assume, for privileged operations.** Docker, Incus, `sudo`, and the WSL2 guest are not always reachable from an agent terminal — it depends on the environment. Before a step that needs one, check whether you actually can run it (for example, run the command or a cheap probe like `docker ps` and look at the result). If it works, proceed; if it fails with a permission or access error, that is a capability limit, not a permission to request — give the user the exact command to run themselves and wait for their confirmation, and never retry with `sudo` to escalate yourself. Either way, never assume a container or daemon is running just because a compose file exists, and report exactly which steps you ran yourself versus which the user ran.
- **Never hand-edit generated files**: `frontend/src/routeTree.gen.ts`, `frontend/src/client/`, `frontend/openapi.json`, `backend/crates/workspace-hack/`, `Cargo.lock`. Regenerate with the owning generator (`just gen-api`, `just hakari`, `cargo build`).
- **Secrets stay out of git**: `.env`, `data/pki/`, tokens and certificates. Never paste a secret into docs, specs, commit messages or logs.
- **The backend owns all business rules.** The frontend renders and calls the API; a rule implemented only in React is a bug.
- **Authorization is checked in the backend, per request.** Server access is limited to the owner or an admin (`CurrentUser` and `AdminOnly` extractors). Never trust a client-supplied user or owner id; derive identity from the verified session.
- **Passwords with Argon2; panel ↔ agent always over gRPC + mTLS, including in dev.** Never add a plaintext or TLS-less path between panel and node, not even behind a dev flag.
- **The dependency direction is inward.** `domain`/`app` never import `infra`, `http`, `sea-orm`, `axum` or `prost`; `node/*` never imports panel crates. A new outward edge needs a design decision, not a `use`.
- **Do not weaken a check to pass**: no `#[allow]`/`#![allow]` sweeps, no Oxlint rule exclusions, no disabled lint in `[workspace.lints]`, no `#[ignore]`, no deleted assertions. Fix the code or justify the exception on that line.
- **No production data.** Use the dev Postgres from `just dev-db` and the dev certificates; never point tests at a real deployment.
- **Do not modify `node/wings/` beyond what the task requires.** It is a submodule fork; changes there are separate work with its own commit in that repository.
- Hard-to-reverse decision not covered here: ask first. The user's request in the chat prevails; if it is permanent, update this file.

## Read before…

- creating a crate, trait, service or provider → `docs/agents/architecture.md`
- creating or changing an HTTP route → `docs/agents/rest-api.md`
- writing a test (fakes, database, E2E) → `docs/agents/testing.md`
- touching `node/*`, Incus or Wings → `docs/agents/node.md`
- creating or changing any interface screen or component → `openspec/specs/interface/spec.md`, `docs/agents/interface.md`, `docs/agents/interface-design.md`, and `docs/agents/frontend.md`
- picking the next task → `openspec/changes/` for active work (earliest unstarted change in build order; its `tasks.md` is the checklist, `design.md` the how), and `openspec/specs/` for the behavior already delivered; the whole build order is in `docs/agents/base.md`
- writing any code → `code-practices` skill; writing docs/specs → `documentation` skill; committing → `git-commits` skill
- proposing or changing a spec → `openspec-propose` / `openspec-apply-change` / `openspec-archive-change`

Commands: `just --list`.
