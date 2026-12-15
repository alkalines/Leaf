# Proposal

## Why

The backend toolchain (pinned nightly with the Cranelift codegen backend, mold, protoc, `cargo-nextest`, `cargo-hakari`) and the Wings Go build currently require a hand-provisioned WSL2 guest via `scripts/setup-wsl.sh`. The workstation running the agents is plain Linux with no `rustup`, `just` or `go`, so those commands cannot run there at all. Docker is available on the host, and compiling needs no host services beyond that: the toolchain can live in images instead of a VM, reproducible for every agent and developer.

## What Changes

- `docker/backend.Dockerfile`: the nightly pinned in `backend/rust-toolchain.toml` with `rustc-codegen-cranelift`, mold, clang, protoc, `cargo-nextest` and `cargo-hakari`, and a `dev` user matching the host uid/gid.
- `docker-compose.yml`: a `backend` service that runs the workspace through the image with `cargo-*` volumes for registry and target caching, and a `wings-build` service building the Wings fork with a persistent Go module cache.
- `justfile`: every cargo recipe runs `docker compose run backend --rm` instead of host cargo; new `build-toolchain` and `wings-build` recipes; `setup-node`/`incus-status`/`wings` stay on WSL because Incus and a privileged Wings are host daemons, not builds.
- `scripts/setup-wsl.sh` stays untouched as the Incus/Wings host setup; it no longer doubles as the compile toolchain.
- `README.md` and `docs/agents/environment.md` updated to the Docker-first layout.

## Capabilities

### New Capabilities

(none — this change moves the build toolchain into Docker images and compose services; it delivers no product behavior)

### Modified Capabilities

(none)

## Impact

Build commands only; no runtime behavior, no database, no ports. Requires Docker from the host (any user in the `docker` group) and network access to pull the base images and crates on first build.
