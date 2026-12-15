# Tasks

## 1. Images

- [x] 1.1 Write `docker/backend.Dockerfile`: pinned nightly with `rustc-codegen-cranelift` from `backend/rust-toolchain.toml`, mold, clang, protoc, `cargo-nextest` and `cargo-hakari`, and a `dev` user matching the host uid/gid
- [x] 1.2 Write `.dockerignore` so the build context stays small
- [x] 1.3 Verify `docker compose build backend` succeeds and `docker compose run --rm backend -- cargo --version` reports the pinned nightly

## 2. Compose and recipes

- [x] 2.1 Add the `backend` service with the `/cargo` cache volume, and the `wings-build` Go service with its own cache volumes
- [x] 2.2 Route `migrate`, `api`, `worker`, `agent`, `gen-api`, `hakari`, `fmt`, `fmt-check`, `lint` and `test` through `docker compose run`, and add `build-toolchain` and `wings-build`

## 3. Documentation

- [x] 3.1 Rewrite `docs/agents/environment.md` around the Docker toolchain, keeping the WSL2 guest only for Incus and the Wings runtime
- [x] 3.2 Update the prerequisites in `README.md` and the `set-up-node-environment` row in `docs/agents/base.md`
- [x] 3.3 Run `openspec validate --all --strict`

## 4. The backend dev stack

- [ ] 4.1 Add the `panel` compose service (profile `dev`) running `docker/stack-init.sh`: migrations, dev certificates when missing, then the mock agent, the API and the worker under one supervisor loop, with the API published on `127.0.0.1:8080`
- [ ] 4.2 Write `docker/stack-init.sh`: any child exit fails the container and prints the offending log
- [ ] 4.3 Replace the `api`, `worker` and `agent` recipes with `dev-up`, `dev-logs` and `dev-down`; `dev-up` waits for the health route and seeds the mock node `agent` at `agent:7171`
- [ ] 4.4 Delete `scripts/demo-stack.sh` and point `scripts/capture-screens.sh` at the `panel` stack
- [ ] 4.5 Update `README.md` and `docs/agents/environment.md` to the one-command dev loop
- [ ] 4.6 Verify `just dev-up` brings the stack up on a clean volume, the Vite proxy answers `/api/v1/users/me` with `401`, and a second `just dev-up` after `just dev-down` reuses the cargo cache
