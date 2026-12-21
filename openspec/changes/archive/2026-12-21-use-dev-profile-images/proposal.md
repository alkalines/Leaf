## Why

The dev stack images compile the backend with `--release`, which uses LLVM with full optimization and no incremental compilation. A benchmark on the pinned toolchain (20 cores) measured a public API change in the `kernel` crate at about 80s to rebuild in release and about 6s in the `dev` profile, which compiles workspace crates with Cranelift. A cold build drops from 359s to 141s.

## What Changes

- `docker/images.Dockerfile` compiles the panel and node binaries with the `dev` profile (Cranelift for workspace crates, LLVM `opt-level = 1` for dependencies) by default, selected by a `BUILD_PROFILE` build argument that still accepts `release`.
- `AGENTS.md` records that the dev environment builds with the Cranelift `dev` profile and that `release` is only for shipped artifacts.
- `docs/agents/environment.md` describes the profile the dev images use.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. This change only affects build tooling; `skip_specs: true` is set because no observable panel or node behavior changes.

## Impact

- `docker/images.Dockerfile`, `AGENTS.md`, `docs/agents/environment.md`.
- Dev binaries run with debug assertions and overflow checks on and are larger and slower than release binaries.
