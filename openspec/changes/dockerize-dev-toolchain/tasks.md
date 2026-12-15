# Tasks

## 1. Images

- [x] 1.1 Write `docker/backend.Dockerfile`: pinned nightly with `rustc-codegen-cranelift` from `backend/rust-toolchain.toml`, mold, clang, protoc, `cargo-nextest` and `cargo-hakari`, and a `dev` user matching the host uid/gid
- [x] 1.2 Write `.dockerignore` so the build context stays small
- [ ] 1.3 Verify `docker compose build backend` succeeds and `docker compose run --rm backend -- cargo --version` reports the pinned nightly

## 2. Compose and recipes

- [x] 2.1 Add the `backend` service with the `/cargo` cache volume, and the `wings-build` Go service with its own cache volumes
- [x] 2.2 Route `migrate`, `api`, `worker`, `agent`, `gen-api`, `hakari`, `fmt`, `fmt-check`, `lint` and `test` through `docker compose run`, and add `build-toolchain` and `wings-build`
- [ ] 2.3 Verify `just fmt-check`, `just lint`, `just test` and `just gen-api` run from a clean checkout without host cargo, and that a second `just test` reuses the cached dependency build

## 3. Documentation

- [x] 3.1 Rewrite `docs/agents/environment.md` around the Docker toolchain, keeping the WSL2 guest only for Incus and the Wings runtime
- [x] 3.2 Update the prerequisites in `README.md` and the `set-up-node-environment` row in `docs/agents/base.md`
- [x] 3.3 Run `openspec validate --all --strict`
