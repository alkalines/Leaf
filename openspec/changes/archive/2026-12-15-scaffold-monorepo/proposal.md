# Proposal

## Why

Every crate, config, and script the project needs must exist and compile before logic is written against them. This is Phase 0 of the build-out described in `docs/agents/base.md`, and it is already done.

## What Changes

- Repository basics: `.gitignore`, `.editorconfig`, `CLAUDE.md` link to `AGENTS.md`.
- Wings fork as the `node/wings` submodule.
- Backend workspace: `rust-toolchain.toml`, `.cargo/config.toml` (Cranelift + mold), every crate in the architecture map with its internal graph declared, external dependencies, `cargo hakari`, `bacon.toml`.
- Frontend: Vite + React + TanStack, shadcn, Tailwind v4, Biome, folder structure, one placeholder route, scripts.
- Root: `docker-compose.yml`, `.env.example`, `justfile`, initial `README.md`.

## Capabilities

### New Capabilities

(none — this change is scaffolding; it delivers no observable behavior)

### Modified Capabilities

(none)

## Impact

The whole monorepo skeleton. It is complete and committed (`chore: initial monorepo scaffold`); later phases fill the crates.
