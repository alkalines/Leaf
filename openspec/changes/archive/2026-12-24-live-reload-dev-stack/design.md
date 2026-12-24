# Design

## Context

See `proposal.md` for the motivation. The repository already has a `backend` toolchain container with the pinned nightly, Cranelift, mold, protoc, sccache, and a `cargo-cache` volume holding `/cargo/target`; `just test` and `just lint` populate that target with the dev profile. The release panel image is built separately by `docker/images.Dockerfile` and is used by `just dev-up`, `just screenshots`, and `just build-images`. The frontend already runs on Bun with Vite, and its proxy target is currently hardcoded to `http://localhost:8080`.

## Goals / Non-Goals

**Goals:**

- Make `just dev` one attached command whose services log concurrently with colored service prefixes.
- Make backend source edits restart the API or worker without rebuilding a Docker image.
- Keep the node optional on first boot and when host virtualization sockets are unavailable.
- Keep the existing mock stack (`just dev-up`, `just agent-up`) and release image builds working.

**Non-Goals:**

- Changing backend application behavior, runtime images, or production deployment.
- Adding a process supervisor on the host or requiring new host tooling beyond Docker and Bun for the frontend build/tests.
- Rebuilding the node image inside the development watch loop.

## Decisions

- **Run API and worker as separate compose services on the toolchain image.** Both use `image: leaf-backend:dev`, the bind-mounted repository, the `cargo-cache` volume, the shared sccache mount, and the `./data:/data` mount so their environment matches the panel service. `api` publishes `127.0.0.1:8080` and carries the panel's `extra_hosts`; `worker` runs with the worker environment. *Alternative rejected: keep the release `panel` container and rebuild it with `--build`* — that recompiles release into a scratch target on every backend edit and hides the change behind a Docker build.
- **Install pinned `cargo-watch` in the toolchain image.** The API and worker commands are `cargo watch -w crates -w bins -w Cargo.toml -x 'run -p leaf-api'` and the equivalent for `leaf-worker`. Cargo's target lock serializes the two watchers; the first compiles a shared crate change and the second reuses the fresh artifacts before restarting its process. *Alternative rejected: a host-side process runner calling `docker compose exec`* — it adds a host dependency and loses the container's file-watch and signal handling. *Alternative rejected: two independent `cargo build` loops* — they duplicate work and fight over the target lock.
- **Prepare migrations and certificates in a one-shot compose service.** `prep` depends on Postgres being healthy, runs `cargo run -q -p db-migration`, then `cargo run -q -p leaf-api -- pki init`, and exits. `api` and `worker` depend on `prep` with `service_completed_successfully`. `pki init` preserves an existing CA, so running it on every start is safe. *Alternative rejected: run preparation from the `just dev` recipe* — it would serialize the setup outside the attached stack and could race the watchers.
- **Run Vite in a pinned Bun container and make its proxy target configurable.** The `web` service uses `oven/bun:1.5.0`, mounts `./frontend:/app`, installs dependencies when `node_modules` is absent, and runs `bun run dev -- --host 0.0.0.0 --port 5173` as the host uid/gid. `frontend/vite.config.ts` reads `VITE_API_PROXY_TARGET` and defaults to `http://localhost:8080`, so `just web` on the host keeps working while compose sets the target to `http://api:8080`. *Alternative rejected: host networking for the web container* — it only works on Linux and bypasses the compose network.
- **Keep the node conditional in `just dev`.** The recipe checks `data/node-config.yml`, `/var/lib/incus/unix.socket`, and `/var/run/docker.sock`. When all are present it runs `docker compose --profile watch --profile node up`; otherwise it prints the relevant instructions and runs `docker compose --profile watch up`. `just node-up` remains the explicit command that checks the same preconditions and starts the node container. *Alternative rejected: make the node service wait for its configuration* — the production node entrypoint must fail fast when its configuration is missing, and a dev-only wait loop would change the container contract.
- **Separate compose profiles so `up` starts only the intended stack.** The toolchain service moves to profile `tools`; every `just` recipe and script that runs Cargo through it passes `--profile tools`. The live-reload services use profile `watch`, the mock panel and agent keep profile `dev`, and the node keeps profile `node`. `just dev` builds the toolchain image only when `leaf-backend:dev` is missing, so starting the stack does not rebuild images.
- **Collapse the old real-node recipes.** `just dev-real` and `just dev-node` are removed; `just dev` covers the panel, worker, web, and optional node. `just dev-logs` follows all enabled profiles, and `just dev-down` stops all enabled services while preserving volumes and `data/`.

## Risks / Trade-offs

- [Docker is unreachable from the agent terminal] → compose file syntax, `just --dry-run`, and OpenSpec validation run without the daemon, but the stack, image build, and live reload cannot be executed here. The operator must run `just build-toolchain` and `just dev` once to verify.
- [Two watchers compile on the same target directory] → Cargo's lock serializes compilation and sccache covers repeat compilations; a source change can briefly restart both services. This is acceptable for dev and avoids a custom supervisor.
- [The Bun container tag or host `node_modules` platform differs] → the image is pinned to the host Bun version and the service installs dependencies when the mount lacks `node_modules`; a lockfile or platform mismatch surfaces in the `web` log prefix.
- [The node image build fails when the node configuration exists] → the node profile is included only when its configuration and host sockets exist; the node build is cached after the first run, and `just node-up` remains the explicit recovery path.
- [Moving the toolchain service to a profile breaks callers that omit the profile] → every repository recipe and script is updated in the same change, and the runbook commands show `--profile tools`.
