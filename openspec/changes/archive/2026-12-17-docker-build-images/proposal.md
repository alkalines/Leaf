# Proposal

## Why

The backend dev stack currently runs the `panel` service from the toolchain image and compiles the workspace on the container's first boot, and the node image depends on two separate build-time hacks: `just agent-build` compiles `leaf-agent` into the host checkout with cargo, and `just wings-build` compiles the Wings fork into a shared volume with a stock Go container. Both paths leave build tooling and source in the runtime story, make startup depend on a compile, and contradict the expectation that an image already contains what it runs. The repository also has no single command that builds the images and starts the frontend.

## What Changes

- New `docker/images.Dockerfile` with multi-stage builds: a shared `rust-build` stage compiles `leaf-api`, `leaf-agent`, `leaf-worker` and `db-migration`; a `wings-build` stage compiles the forked Wings; the `panel` target exports the binaries into a minimal distroless runtime image; the `node` target exports the agent and Wings binaries into the node runtime image.
- `docker-compose.yml`: the dev stack becomes three services (`panel`, `agent`, `worker`) running the prebuilt panel image, with Postgres, migrations, certificates and node seeding orchestrated by `just dev-up`. The `wings-build` service and the `wings-out`, `go-build-cache` and `go-mod-cache` volumes are removed; the node service drops its repository bind mount and mounts the shared `data/pki` directory at `/data/pki`.
- `justfile`: add `dev` (build every Docker image, then run `just web`) and `build-images`; update `dev-up`, `dev-logs` and `dev-down` for the split services; remove `agent-build`, `wings-build` and the `cargo-build-node` helper; `agent-real` no longer builds before running.
- `docker/node-*.sh` and `docker/node-init.service`: run `/usr/local/bin/leaf-agent` and `/usr/local/bin/wings` from the image and use `/data/pki`; delete `docker/stack-init.sh` and `docker/node.Dockerfile`.
- `scripts/capture-screens.sh`, `README.md` and `docs/agents/environment.md`: follow the split stack and the baked binaries; remove the first-boot compile wording.

## Capabilities

### New Capabilities

- `dev-environment`: the local Docker development workflow — building every image from source inside Docker, running the dev stack from prebuilt binaries, and starting the frontend with `just dev`.

### Modified Capabilities

- `node-runtime`: the node image now carries the agent and Wings binaries built during the image build instead of a host-built agent and a shared Wings build volume.

## Impact

- `docker/images.Dockerfile` (new), `docker/node.Dockerfile` and `docker/stack-init.sh` (removed), `docker/node-agent.sh`, `docker/node-wings.sh`, `docker/node-init.sh`, `docker/node-init.service`.
- `docker-compose.yml`, `justfile`, `scripts/capture-screens.sh`, `README.md`, `docs/agents/environment.md`.
- `backend/` code: none. The binaries already read their configuration from environment variables and the PKI directory.
- Building the images requires Docker with BuildKit and a checked-out `node/wings` submodule for the node target; the panel target does not need the submodule.
