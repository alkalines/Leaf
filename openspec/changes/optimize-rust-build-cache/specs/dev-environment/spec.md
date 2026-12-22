# Spec Delta

## Purpose

The local Docker development workflow: images built from source inside Docker, a dev stack that runs prebuilt binaries, and the commands that build the images and start the frontend.

## ADDED Requirements

### Requirement: Rust build caches stay bounded

Backend Cargo commands SHALL run with incremental compilation disabled and a shared compilation cache capped at 10 GiB, shared by the toolchain container and host-native builds. Cargo target directories SHALL be pruned of incremental and obsolete artifacts automatically and kept under 15 GiB. Release image builds SHALL use a bounded compilation cache without persisting an unbounded Cargo target cache.

#### Scenario: Backend builds disable incremental artifacts and use the shared cache

- **WHEN** a backend Cargo command runs through `just` in the toolchain container or on the host
- **THEN** Cargo builds without an incremental directory and compilation goes through the shared cache directory under a 10 GiB limit

#### Scenario: Host and container share one cache server

- **WHEN** host-native Cargo and the toolchain container both compile against the same checkout
- **THEN** both use the same cache directory and Unix socket path, only one cache server owns the directory, and cache paths are valid in both namespaces

#### Scenario: Obsolete target artifacts are pruned automatically

- **WHEN** a backend Cargo command starts after the prune interval or the target directory exceeds its budget
- **THEN** incremental directories and artifacts older than the age limit are removed, oldest artifacts are removed until the target directory is under 15 GiB, and the command still runs

#### Scenario: Release image build uses a bounded cache

- **WHEN** `just build-images` builds the panel or node runtime image
- **THEN** the Rust build stage uses a 4 GiB sccache cache mount and removes its scratch target directory before the build layer finishes

#### Scenario: Operator user commands run in the panel container

- **WHEN** an operator runs `just user create|edit|delete|admin …` with the dev stack running
- **THEN** the command runs `leaf-api user …` inside the running panel container against the dev database without invoking Cargo

### Requirement: Cache commands inspect and clean build storage

`just cache-inspect` SHALL report build cache usage, `just cache-prune` SHALL prune obsolete artifacts, and `just cache-clean` SHALL remove build artifacts while preserving the `cargo-cache` volume, the Cargo registry, application data and all Docker volumes. `just cache-clean-builder` SHALL prune the Docker builder cache without removing volumes or application data.

#### Scenario: Cache commands inspect and clean without deleting volumes

- **WHEN** the operator runs `just cache-inspect`, `just cache-prune` or `just cache-clean`
- **THEN** `cache-inspect` reports host, container, sccache and Docker cache usage, `cache-prune` removes only obsolete artifacts, and `cache-clean` removes the shared sccache cache and host and container target directories while keeping the `cargo-cache` volume, `/cargo/registry`, `/cargo/git` and application data
