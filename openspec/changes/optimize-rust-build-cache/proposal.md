# Proposal

## Why

The `alkalines-leaf_cargo-cache` Docker volume grew to 84 GiB in seven days: 52 GiB under `target/debug/build` and 32 GiB under `target/debug/incremental`. The host checkout also carries a 14 GiB `backend/target`, and release image builds keep an unbounded Cargo target cache in BuildKit. Incremental compilation accounts for the largest single directory and is not reusable across the toolchain container, host builds and release builds. The repository has no bounded compilation cache and no supported way to inspect or reclaim build storage without deleting the whole volume.

## What Changes

- Disable incremental compilation for the dev and test profiles and set `CARGO_INCREMENTAL=0` in the toolchain image, so Cargo stops creating `target/debug/incremental` and sccache can cache compilation units.
- Add sccache to the toolchain image and the release image build stage, pinned to one version. The toolchain container and host-native Cargo builds share one cache directory and one sccache server over a Unix socket, using client-side compilation so a server started in either namespace can serve the other. The shared cache is capped at 10 GiB.
- Keep the `cargo-cache` volume for `CARGO_HOME` and `/cargo/target`, but prune obsolete artifacts automatically before Cargo commands: remove incremental directories, remove artifacts older than the age limit, and keep the target directory under 15 GiB.
- Replace the unbounded release-build target cache mount with a scratch target directory removed before the build layer finishes, and cap the release sccache cache mount at 4 GiB.
- Add `just cache-inspect`, `just cache-prune`, `just cache-clean` and `just cache-clean-builder` recipes and the scripts behind them. `cache-clean` removes build artifacts while preserving the `cargo-cache` volume, the Cargo registry, application data and every Docker volume.
- Document the cache layout, budgets, commands and the one-time migration of the existing 84 GiB volume and host caches in `docs/agents/environment.md`.

## Capabilities

### Modified Capabilities

- `dev-environment`: backend builds use a bounded shared compilation cache, disable incremental artifacts, prune stale Cargo artifacts automatically, and expose commands to inspect and clean build caches without touching volumes or application data.

## Impact

- `backend/.cargo/config.toml`, `backend/.cargo/sccache-wrapper.sh`, `backend/Cargo.toml` (profiles remain in the Cargo config).
- `docker/backend.Dockerfile`, `docker/images.Dockerfile`, `docker-compose.yml`.
- `justfile`, `scripts/cache-prune.sh`, `scripts/cache-inspect.sh`, `scripts/cargo-run.sh`.
- `docs/agents/environment.md`, `openspec/specs/dev-environment/spec.md`.
- Backend application behavior and runtime images are unchanged. Existing Docker volumes and application data are not deleted by this change; the migration is documented for the operator to run.
