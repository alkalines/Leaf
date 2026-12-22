# Tasks

## 1. Panel storage path and derived data roots

- [ ] 1.1 Add a red domain test that a node stores an absolute storage path, defaults to `/var/lib/leaf`, and rejects a relative path, `/`, and system directories; add `storage_path` to the node entity, the migration backfill, and the create/update DTOs; verify `cargo test -p domain-nodes -p http-nodes` passes (report blocked when Docker is unreachable).
- [ ] 1.2 Add a red `app-nodes` test that the configuration document carries the storage path and the volumes, backups, archives, temp, and media roots under it, and that changing the storage path saves and pushes a desired revision; derive the roots in the panel and verify `cargo test -p app-nodes` passes (report blocked when Docker is unreachable).
- [ ] 1.3 Update `docs/agents/rest-api.md` with the node storage path field and the configuration document's data roots; verify the route map names it.

## 2. Node apply: validate, publish, render

- [ ] 2.1 Add a red `node-config` test that a desired data root outside the node's storage path is rejected and names the root; implement the check in the data-roots validation and verify `cargo test -p node-config` passes (report blocked when Docker is unreachable).
- [ ] 2.2 Add a red agent test that the Wings configuration rendered from the applied data roots sets data, backup, archive, temp, log, passwd, and machine-id inside those roots and carries the node-local credential and shim remote; implement the renderer and write it into the wings config volume on apply; verify `cargo test -p leaf-agent` passes (report blocked when Docker is unreachable).
- [ ] 2.3 Add a red `docker-policy-broker` test that the allowed roots come from the policy file the agent writes, that a missing policy refuses mounts, and that a changed policy applies without a restart; remove the static `LEAF_DOCKER_ALLOWED_ROOTS` default and verify `cargo test -p docker-policy-broker` passes (report blocked when Docker is unreachable).
- [ ] 2.4 Add a red `game-executor` test that its data and workload roots come from the agent's config message on the game IPC socket and that the static defaults are gone; implement the config message and verify `cargo test -p game-executor` passes (report blocked when Docker is unreachable).

## 3. Node runtime deployment

- [ ] 3.1 Add a red `deployment_spec` test that the wings entrypoint runs Wings on the agent-rendered config and restarts it when the file digest changes; implement the restart loop in `docker/node-entrypoint.sh`, drop the static path block from `docker/wings-config.yml`, and verify `cargo test -p e2e --test deployment_spec` passes (report blocked when Docker is unreachable) plus `bash -n docker/node-entrypoint.sh`.
- [ ] 3.2 Add a red `deployment_spec` test that the node services mount `${LEAF_NODE_STORAGE_PATH}` at the same absolute path and that no service carries `/var/lib/pelican` or `/tmp/pelican` binds or static root env values; update `docker-compose.yml` and verify `docker compose --profile node config` shows the same-path mount (report blocked when Docker is unreachable).
- [ ] 3.3 Add a red `deployment_spec` test that `just node-up` reads the node's storage path from the panel, exports it, and checks it is owned by the node uid, and that `scripts/setup-host.sh` creates and chowns only the storage path; implement both and verify `just --dry-run node-up` and `bash -n scripts/setup-host.sh`.
- [ ] 3.4 Remove the `/var/lib/pelican` directories from `docker/images.Dockerfile` and verify the node image builds with `just build-panel` (report blocked when Docker is unreachable).

## 4. Admin interface

- [ ] 4.1 Add a red frontend test that the node detail screen shows the storage path and each data root with purpose, path, and observed health, read-only without node update permission; implement in `frontend/src/components/admin/node-detail.tsx` and verify the focused test passes.
- [ ] 4.2 Add a red frontend test that the node edit sheet carries the storage path field and sends it on save; implement the field and verify the focused test passes.
- [ ] 4.3 Update `docs/agents/interface-design.md` and `openspec/specs/interface/spec.md` for the storage path row and data roots table; verify `bun run lint` passes.

## 5. Documentation

- [ ] 5.1 Update `docs/agents/environment.md` and `docs/agents/node.md`: the node storage path, the same-path mount, the one-time ownership, the Wings path derivation from the applied data roots, and the migration note for existing `/var/lib/pelican` data; verify `openspec validate --all --strict` passes.

## 6. Integration

- [ ] 6.1 Run `just node-up` and `just dev` on a host with Docker and host Incus; verify `node-1` comes online, Wings boots against the shim, and a game server container is created with its data under the node's storage path (report blocked when Docker is unreachable).
