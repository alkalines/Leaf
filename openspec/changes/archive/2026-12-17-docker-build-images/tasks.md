# Tasks

## 1. Images

- [x] 1.1 Add `docker/images.Dockerfile` with `rust-build`, `wings-build`, `panel` and `node` stages
- [x] 1.2 Update `docker-compose.yml`: panel/agent/worker services on the panel image, node service on the node target, remove the wings-build service and build volumes
- [x] 1.3 Update `docker/node-agent.sh`, `docker/node-wings.sh`, `docker/node-init.sh` and `docker/node-init.service` for the baked binaries and `/data/pki`
- [x] 1.4 Delete `docker/node.Dockerfile` and `docker/stack-init.sh`; update `.dockerignore` so `node/wings` is in the build context

## 2. Recipes and scripts

- [x] 2.1 Add `dev` and `build-images` to `justfile`; update `dev-up`, `dev-logs` and `dev-down` for the split stack
- [x] 2.2 Remove `agent-build`, `wings-build` and `cargo-build-node`; update `agent-real`, `node-up`, `pki-init` and `agent-issue-cert`
- [x] 2.3 Update `scripts/capture-screens.sh` for the split stack and prebuilt image

## 3. Documentation and specs

- [x] 3.1 Update `README.md` and `docs/agents/environment.md`; remove the first-boot compile wording
- [x] 3.2 Add the `dev-environment` spec delta and the `node-runtime` spec delta

## 4. Verification

- [x] 4.1 Run `openspec validate --all --strict`, `docker compose config`, `bash -n` on changed scripts and `just --dry-run` for the changed recipes
- [ ] 4.2 Build the images with `just build-images` and verify `just dev-up` starts the prebuilt stack
