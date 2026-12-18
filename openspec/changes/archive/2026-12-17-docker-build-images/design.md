# Design

## Context

`docker/backend.Dockerfile` is a development toolchain image: it installs the pinned nightly, Cranelift, mold, protoc, `cargo-nextest` and `cargo-hakari`, bind-mounts the repository at `/workspace`, and keeps `CARGO_HOME` and `target/` in the `cargo-cache` volume. The `panel` service currently reuses that image and runs `docker/stack-init.sh`, which invokes `cargo run` for migrations, certificates, the mock agent, the API and the worker. The node image carries no Rust or Go binary; `just agent-build` writes `leaf-agent` into the host checkout and `just wings-build` writes Wings into the `wings-out` volume.

## Goals / Non-Goals

**Goals:**

- Every runtime image is produced by a Docker build that compiles its binaries inside the build, with a build stage and a minimal runtime stage.
- Starting a container runs an already-built binary; no container compiles source at startup.
- The panel runtime image carries only the compiled binaries and the runtime dependencies they need.
- `just dev` builds every Docker image and then starts `just web`.

**Non-Goals:**

- Changing backend behavior, configuration variables or the gRPC/HTTP contracts.
- Replacing the development toolchain image used by `just test`, `just lint`, `just fmt` and `just e2e`.
- Hot reload for the backend binaries.
- Building the frontend into an image; Vite stays on the host.

## Decisions

- **One `docker/images.Dockerfile` with shared build stages.** The `rust-build` stage compiles all four panel binaries once; the `panel` and `node` targets both copy from it, and the `node` target also copies from `wings-build`. Building one target after the other reuses the `rust-build` cache because both use the same Dockerfile and context. *Alternative rejected: separate Dockerfiles for panel and node* — each would recompile the workspace, or need a cross-image dependency that compose cannot order on its own.
- **`gcr.io/distroless/cc-debian12` as the panel runtime.** It supplies glibc, libgcc and CA certificates without a shell, package manager or toolchain, and matches the Debian 12 glibc the `rust:1-slim-bookworm` build stage links against. The runtime runs as the host uid/gid passed as `DEV_UID`/`DEV_GID`, so files written into the bind-mounted PKI directory stay host-owned.
- **Split the dev stack into `panel`, `agent` and `worker` services.** A distroless image has no shell to run `stack-init.sh`, and a single service running three processes needs a supervisor that is not needed by the binaries. Each service runs one binary with the environment it needs; the API reaches the mock agent through the compose service name `agent`.
- **`just dev-up` orchestrates the one-shot steps.** It builds the panel image, starts Postgres, runs `leaf-api pki init` and `leaf-api pki issue-node agent` only when their files are missing, runs `db-migration`, starts the three services, waits for `GET /api/v1/health`, and seeds the mock node. The PKI directory is bind-mounted at `./data/pki` in every service that uses it, so the host can check for existing certificates without a shell inside the container.
- **Drop the panel healthcheck.** Distroless has no shell or HTTP client for a compose probe; `just dev-up` and `scripts/capture-screens.sh` already wait on the health route from the host.
- **Bake `leaf-agent` and Wings into the node image.** `rust-build` supplies the agent binary and `wings-build` supplies Wings; the node target copies both to `/usr/local/bin`. The node service no longer bind-mounts the repository or the `wings-out` volume. Rebuilding the node image is `just node-up`, which recreates the container.
- **Build images in order in `just build-images`.** The recipe builds `backend`, then `panel`, then `node`, so the second build hits the `rust-build` cache instead of racing a parallel build of the same stage.
- **Keep the toolchain image for cargo commands.** `just test`, `just lint`, `just fmt`, `just gen-api`, `just migrate` and `just e2e` still use `docker/backend.Dockerfile` and its cargo cache; they are development commands, not runtime image builds.

## Risks / Trade-offs

- [Docker daemon may be unreachable in an agent terminal] → the image builds and `just dev` cannot be executed there; the implementation is validated with `docker compose config`, shell syntax checks, `just --dry-run` and `openspec validate --all --strict`, and the Docker builds are reported as blocked until a user with Docker access runs `just build-images`.
- [The node image build needs the `node/wings` submodule] → `COPY node/wings/` fails if the submodule is not initialized; `README.md` already requires `git clone --recurse-submodules`.
- [The node image grows because it now contains the agent and Wings binaries] → the binaries are small next to the Incus/QEMU package set, and the image no longer needs a bind mount or a build volume.
- [Distroless has no shell for debugging] → `docker compose run --rm panel /usr/local/bin/<binary>` and `docker compose logs` cover the dev loop; the node image keeps bash for its systemd scripts.
