# Tasks

## 1. Cargo and sccache configuration

- [x] 1.1 Disable incremental compilation in `backend/.cargo/config.toml` and wire `build.rustc-wrapper` to `backend/.cargo/sccache-wrapper.sh`
- [x] 1.2 Add `backend/.cargo/sccache-wrapper.sh` with bounded cache defaults, shared Unix socket, single-server lock and direct-rustc fallback

## 2. Images and compose

- [x] 2.1 Install pinned sccache 0.19.0 and `CARGO_INCREMENTAL=0` in `docker/backend.Dockerfile`
- [x] 2.2 Mount the shared sccache directory at the same absolute path and set sccache environment in `docker-compose.yml`
- [x] 2.3 Install pinned sccache in `docker/images.Dockerfile` and replace the release target cache mount with a capped sccache mount and scratch target directory

## 3. Cache commands

- [x] 3.1 Add `scripts/cache-prune.sh` for incremental removal, age pruning and target size enforcement
- [x] 3.2 Add `scripts/cargo-run.sh` and wire `just` cargo recipes through it with throttled pruning
- [x] 3.3 Add `scripts/cache-inspect.sh` and `just cache-inspect`, `just cache-prune`, `just cache-clean` and `just cache-clean-builder` recipes
- [x] 3.4 Add `just cache-init` and make backend recipes create the shared sccache directory

## 4. Documentation and spec

- [x] 4.1 Update `docs/agents/environment.md` with cache layout, budgets, commands and one-time migration steps
- [x] 4.2 Update the `dev-environment` spec with the bounded build-cache requirement and scenarios

## 5. Verification

- [x] 5.1 Run host tests for the sccache wrapper and cache prune script, `bash -n`, `docker compose config`, `just --dry-run` and `openspec validate --all --strict`
- [ ] 5.2 Build the toolchain and release images and run `just verify` on a host with Docker access (blocked: Docker daemon unreachable in this terminal)
