# Design

## Context

`docker/backend.Dockerfile` keeps `CARGO_HOME` and `CARGO_TARGET_DIR` in the `cargo-cache` volume at `/cargo`. Cargo uses the new build-directory layout, so every crate and test target lives under `target/<profile>/build/<package>/<hash>/out`; a full workspace test build creates hundreds of large test binaries there. The dev profile also enables incremental compilation by default, producing a 32 GiB `target/debug/incremental` directory that is discarded on every toolchain change. The release image build (`docker/images.Dockerfile` `rust-build` stage) mounts `/workspace/backend/target` as a BuildKit cache, which grows without a bound.

The host has its own `backend/target` when Cargo runs outside the container. The README says host builds are not the supported path, but `just` recipes and rust-analyzer can still create host artifacts, so the cleanup commands cover both host and container target directories.

## Goals / Non-Goals

**Goals:**

- Bound persistent build storage to roughly 30 GiB: 10 GiB shared sccache cache, 15 GiB container Cargo target, 4 GiB release sccache cache, and the sub-1 GiB Cargo registry.
- Remove incremental compilation from the dev and test profiles and from the toolchain environment.
- Share one sccache cache between the toolchain container and host-native Cargo builds without running two sccache servers against the same local disk cache.
- Prune obsolete Cargo target artifacts automatically and expose explicit inspect, prune and clean commands.
- Preserve `just fmt`, `just lint`, `just test`, `just test-db`, `just e2e`, `just gen-api`, `just hakari`, `just migrate` and production image builds.

**Non-Goals:**

- Changing backend application code, APIs, runtime image contents or production behavior.
- Deleting the existing `cargo-cache` volume, any Docker volume, application data or the global `~/.cache/sccache` directory as part of this change.
- Bounding Go or Bun caches; the report and scope are the Rust build caches.

## Decisions

- **Disable incremental compilation in the dev profile and the toolchain environment.** `[profile.dev] incremental = false` in `backend/.cargo/config.toml` covers dev and test builds; `CARGO_INCREMENTAL=0` in `docker/backend.Dockerfile` makes the toolchain environment explicit. This removes the 32 GiB incremental directory and is required for sccache to cache Rust compilation units. *Alternative rejected: keeping incremental and pruning it periodically* — incremental artifacts are large, unusable across the pinned toolchain and release builds, and incompatible with sccache hits.
- **Use sccache through a Rust wrapper script in `backend/.cargo/config.toml`.** `build.rustc-wrapper` points at `backend/.cargo/sccache-wrapper.sh`, which falls back to direct `exec "$@"` when sccache is not installed or `SCCACHE_DISABLE=1` is set. This keeps host builds working on machines without sccache while the toolchain and release images install it. The wrapper sets `SCCACHE_CACHE_SIZE=10G` by default, `SCCACHE_CLIENT_SIDE=1`, a cache-local Unix socket and a lock file.
- **Share one cache and one server by absolute path.** The default cache directory is `${LEAF_SCCACHE_DIR:-$HOME/.cache/leaf-sccache}`. `docker-compose.yml` mounts that host directory into the backend container at the same absolute path and sets `SCCACHE_DIR` and `SCCACHE_SERVER_UDS` to the same values. Compose resolves the default home through `${SUDO_USER:-${USER}}` because `LEAF_DOCKER='sudo docker'` resets `HOME` to `/root` while the container runs as the dev user; the toolchain image sets `HOME=/home/dev` for direct container invocations, and the wrapper falls back to direct rustc when the cache directory is not writable. Both namespaces therefore see the same cache files, lock file and Unix socket path. sccache's local disk cache supports only one server; the wrapper checks server liveness with `sccache --show-stats --stats-format json` and starts a server under `flock` only when none is running. `SCCACHE_CLIENT_SIDE=1` runs the compiler in the client process, so a server started in the host namespace can serve container builds and vice versa, while local cache paths returned to the client are valid in both namespaces.
- **Pin sccache 0.19.0 from the official musl release with per-architecture SHA-256 checksums.** Both the toolchain image and the release `rust-build` stage install the same binary, so the shared client/server protocol matches. The image adds `curl` and `util-linux` for installation and `flock`.
- **Release builds use sccache without a persistent Cargo target cache.** The `rust-build` stage mounts a BuildKit cache at `/sccache` with `SCCACHE_DIR=/sccache` and `SCCACHE_CACHE_SIZE=4G`, sets `CARGO_TARGET_DIR=/tmp/leaf-target`, copies the binaries to `/out/bin`, stops the sccache server and removes the scratch target inside the same `RUN`. Rebuilds reuse cached library compilations while the builder cache cannot accumulate an unbounded target tree. *Alternative rejected: keeping the target cache mount and adding a time-based prune inside `RUN`* — BuildKit cache mounts have no size limit and time-based pruning inside an image build is non-deterministic.
- **Prune Cargo target directories with a size- and age-based script.** `scripts/cache-prune.sh` removes `target/*/incremental` directories, removes unit directories under `target/*/build/<package>/<hash>` and old-layout `deps`/`fingerprint` entries older than 14 days, and removes oldest unit directories until the target directory is under 15 GiB. It skips when a Cargo lock file is held and can be throttled with a marker file. `scripts/cargo-run.sh` runs the prune quietly before `just` cargo commands at most once per hour and then execs the requested command.
- **`just cache-clean` preserves volumes, registry and application data.** It stops the sccache server, removes the shared sccache cache and `backend/target`, and runs `cargo clean` inside the toolchain container, which clears `/cargo/target` but keeps `/cargo/registry`, `/cargo/git` and the `cargo-cache` volume itself. `just cache-clean-builder` is a separate explicit command for `docker builder prune`, because it affects every Docker project on the host.
- **Migrate the existing 84 GiB volume once, without deleting the volume.** The runbook tells the operator to stop the dev stack, run `just cache-clean` or `docker compose run --rm -T --no-deps backend cargo clean` to remove the old target tree while keeping the registry, and optionally remove the host `backend/target` and the global `~/.cache/sccache` if no other project uses it.

## Risks / Trade-offs

- [Docker is unreachable from the agent terminal] → the image builds, container sccache installation and the compose mount cannot be executed here. The change is validated with `docker compose config`, `bash -n`, host tests of the wrapper and prune script, `just --dry-run`, and `openspec validate --all --strict`; the Docker build and `just verify` remain blocked until an operator with Docker access runs them.
- [Host and container sccache versions diverge] → sccache rejects mismatched client/server protocol versions; the wrapper falls back to direct rustc when the server cannot start, and the docs pin the image version to the host version.
- [Pruning removes an artifact a later build needs] → Cargo rebuilds missing artifacts and sccache restores cached library compilations. The prune skips when a Cargo lock is held and keeps recent artifacts unless the size cap requires removing the oldest units.
- [Removing the release target cache mount slows a cold release build] → the first release build after this change compiles from scratch; later builds hit the sccache cache for library crates. The release cache is capped at 4 GiB and self-evicts.
- [Host-native builds still create `backend/target`] → the host path is not the supported toolchain path; `just cache-prune` and `just cache-clean` cover it, and the runbook documents the cleanup.
