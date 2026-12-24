# Tasks

## 1. Compose stack and toolchain

- [x] 1.1 Add pinned `cargo-watch` to `docker/backend.Dockerfile`, tag the toolchain image as `leaf-backend:dev`, and move the `backend` compose service behind the `tools` profile
- [x] 1.2 Add compose anchors for the shared toolchain volumes and panel environment, then add the `watch` profile services: one-shot `prep`, live-reloading `api` and `worker`, and the Bun `web` service with the `5173` port and proxy target
- [x] 1.3 Add `VITE_API_PROXY_TARGET` support to `frontend/vite.config.ts` with the existing `http://localhost:8080` default

## 2. Just recipes and scripts

- [x] 2.1 Pass `--profile tools` in every `just` recipe and script that runs Cargo through the `backend` service
- [x] 2.2 Replace `just dev` with the attached `watch` stack, building `leaf-backend:dev` only when missing, and include the `node` profile only when `data/node-config.yml` and the host Incus and Docker sockets exist; print first-boot and missing-socket instructions otherwise
- [x] 2.3 Remove `dev-real` and `dev-node`, and update `dev-logs` and `dev-down` to cover the live-reload services while keeping `dev-up`, `agent-up`, and `node-up`

## 3. Documentation

- [x] 3.1 Update `docs/agents/environment.md`, `docs/agents/node.md`, and `README.md` for the live-reload stack, the optional first-boot node, and the `--profile tools` toolchain commands
- [x] 3.2 Confirm the `dev-environment` delta spec and docs describe the same observable behavior

## 4. Verification

- [x] 4.1 Run `docker compose --profile watch config`, `docker compose --profile dev config`, `docker compose --profile node config`, `bash -n` on touched scripts, `just --dry-run dev`, and `openspec validate --all --strict`
- [ ] 4.2 Build the toolchain image and run `just dev` on a host with Docker access to verify colored logs, live reload, and first-boot node skipping (blocked in the agent terminal: Docker socket permission denied)
