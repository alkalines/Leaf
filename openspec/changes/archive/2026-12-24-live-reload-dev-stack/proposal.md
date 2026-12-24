# Proposal

## Why

`just dev` rebuilds every release Docker image on each invocation, runs the steps sequentially, then blocks on the Vite server with no backend logs in the same terminal. The release image build recompiles Rust into a scratch target on every backend edit, so the inner loop is slow and grows the Docker build cache. The node container is also part of the same chain, so a first boot without `data/node-config.yml` turns the whole command into a failed or noisy start instead of a panel and web stack that still works.

## What Changes

- Replace `just dev` with one attached `docker compose up` stack: Postgres, a one-shot preparation service that applies migrations and issues the development certificates when missing, the API, the job worker, and the Vite web server.
- Run the API and worker from the bind-mounted working tree inside the backend toolchain container under `cargo watch`, reusing the `cargo-cache` target volume and the shared sccache cache. Editing backend source recompiles only the changed crates and restarts the affected process; no Docker image is rebuilt.
- Run the Vite dev server in a pinned Bun container in the same compose stack so its logs share the colored service prefixes, with the API proxy target set to the compose `api` service.
- Keep the node container optional in `just dev`: when `data/node-config.yml` is missing or the host Incus and Docker sockets are unavailable, start Postgres, the API, the worker, and the web server, print how to create the node and start it later with `just node-up`, and do not treat the missing node as a failure. When the configuration and host sockets exist, include the node profile in the same stack.
- Remove `just dev-real` and `just dev-node`; keep `just dev-up` and `just agent-up` for the mock stack, `just node-up` for the real node, and update `just dev-logs` and `just dev-down` to cover the live-reload services.
- Put the backend toolchain service behind a `tools` profile so `docker compose --profile watch up` does not start an idle toolchain container, and update every recipe and script that runs Cargo through it.
- Update `docs/agents/environment.md`, `docs/agents/node.md`, and `README.md` to describe the live-reload stack and the optional node behavior.

## Capabilities

### Modified Capabilities

- `dev-environment`: the development stack runs live-reloading API, worker, and web services from one attached compose command, keeps the node optional on first boot, and keeps the release image builds separate from the inner loop.

## Impact

- `docker-compose.yml`, `docker/backend.Dockerfile`, `justfile`, `scripts/cache-inspect.sh`, `frontend/vite.config.ts`.
- `README.md`, `docs/agents/environment.md`, `docs/agents/node.md`.
- `openspec/specs/dev-environment/spec.md`.
- Backend application behavior, runtime images, and production deployment are unchanged. The mock stack (`just dev-up`, `just agent-up`) and the real node (`just node-up`) keep their entry points.
