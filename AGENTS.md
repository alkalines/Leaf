# AGENTS.md

Hosting panel in the style of Virtualizor + Pelican: VPS (VMs and containers via Incus) and game servers (fork of Pelican Wings).

- `backend/`: Rust, cargo workspace of small crates (panel + node agents)
- `frontend/`: Vite + React + TanStack + shadcn on Bun. Interface only: all business rules live in the backend
- `node/wings/`: fork of Wings (Go), git submodule
- Current scope: no billing

## Definition of done

All code is born through **TDD**. If a TDD skill is available, load it and follow it. Otherwise the cycle is: **red** (a new test failing for the right reason) → **green** (the minimum code to pass) → refactor. A bug starts with a red test that reproduces it.

Scaffolding and configuration files (Cargo.toml, configs, codegen, shadcn components) are validated by the build and by E2E, without a red cycle.

A task is done when:
1. every new behavior was born from a red test;
2. `just verify` is **green**;
3. the report to the user shows the red test, then the green, and the `just verify` output.
4. there is a commit for it.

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
- Frontend: `bun` for everything.

## Git

- One commit per completed item of `TODO.md`, made after `just verify` is green, in Conventional Commits format (`feat(app-servers): ...`, `test(...)`, `chore(...)`).
- The item marked `[x]` in `TODO.md` goes in the same commit.
- Push only when the user asks.

## OpenSpec

Spec-driven workflow via [OpenSpec](https://github.com/Fission-AI/OpenSpec). The `openspec/` folder holds the specs and change proposals (`openspec/config.yaml`). Skills installed in `.agents/skills/` and `.claude/skills/`.

- New feature or behavior change → start with the `openspec-propose` skill (in most tools: `/openspec-propose "your idea"`; in Codex: `$openspec-propose`) and follow the flow before writing code.
- Work through an existing change with `openspec-continue`; finish with `openspec-verify` (archiving).
- Manage profiles and workflows with `openspec config profile`.
- Everything OpenSpec writes must be in English, per the Language section.

## New versions (your training may have the old ones)

- SeaORM 2.0: `#[sea_orm::model]`, relations on the `Model` itself.
- axum 0.8: routes with `/{id}`.
- tonic 0.14: codegen in `tonic-prost-build`, types in `tonic-prost`.
- Tailwind v4: `@tailwindcss/vite` + `@import "tailwindcss";`.

Before using a crate's API, confirm it on docs.rs for the installed version.

## Guardrails

- Secrets, `.env` and `data/pki/` stay out of git.
- Passwords with Argon2. Panel ↔ agent always over gRPC + mTLS, including in dev.
- Server access: only the owner or an admin (`CurrentUser` and `AdminOnly` extractors).
- Hard-to-reverse decision not covered here: ask first. The user's request in the chat prevails; if it is permanent, update this file.

## Read before…

- creating a crate, trait, service or provider → `docs/agents/architecture.md`
- creating or changing an HTTP route → `docs/agents/rest-api.md`
- writing a test (fakes, database, E2E) → `docs/agents/testing.md`
- touching `node/*`, Incus or Wings → `docs/agents/node.md`
- touching `frontend/` → `docs/agents/frontend.md`
- picking the next task → `TODO.md` (first unchecked item; the spec of each phase is in `docs/agents/base.md`)
- proposing or changing a spec → OpenSpec skills in `.agents/skills/`

Commands: `just --list`.
