# Proposal

## Why

The backend toolchain (pinned nightly with the Cranelift codegen backend, mold, protoc, `cargo-nextest`, `cargo-hakari`) and the Wings Go build currently require a hand-provisioned WSL2 guest via `scripts/setup-wsl.sh`. The workstation running the agents is plain Linux with no `rustup`, `just` or `go`, so those commands cannot run there at all. Docker is available on the host, and compiling needs no host services beyond that: the toolchain can live in images instead of a VM, reproducible for every agent and developer.

## What Changes

- `docker/backend.Dockerfile`: the nightly pinned in `backend/rust-toolchain.toml` with `rustc-codegen-cranelift`, mold, clang, protoc, `cargo-nextest` and `cargo-hakari`, and a `dev` user matching the host uid/gid.
- `docker-compose.yml`: a `backend` service that runs the workspace through the image with `cargo-*` volumes for registry and target caching, a `wings-build` service building the Wings fork with a persistent Go module cache, and a `panel` dev-stack service (profile `dev`) that runs the mock agent, the API and the worker in one container behind `docker/stack-init.sh`, publishing the API on host loopback for the Vite dev server.
- `justfile`: every cargo recipe runs `docker compose run backend --rm` instead of host cargo; `build-toolchain` and `wings-build` recipes; `dev-up` / `dev-logs` / `dev-down` start, follow and stop the whole backend stack, replacing the separate `api`, `worker` and `agent` recipes; `setup-node`/`incus-status`/`wings` stay on WSL because Incus and a privileged Wings are host daemons, not builds.
- `scripts/demo-stack.sh` is deleted: its job moved into the `panel` compose service and `docker/stack-init.sh`, and `scripts/capture-screens.sh` now uses that stack.

## Capabilities

### New Capabilities

(none — this change moves the build toolchain into Docker images and compose services; it delivers no product behavior)

### Modified Capabilities

(none)

## Impact

Build and dev-loop commands; no product behavior changes. The dev stack publishes the panel API on `127.0.0.1:8080` (host loopback only) and starts the dev Postgres it already depended on. Requires Docker from the host (any user in the `docker` group) and network access to pull the base images and crates on first build.
