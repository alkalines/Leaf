# Proposal

## Why

The node runtime hardcodes `/var/lib/pelican` and `/tmp/pelican` in the Wings template, the compose host binds, the Docker policy broker allowlist, and the game executor, so a fresh host only works after hand-chowned host directories. The node configuration already carries panel-owned data roots, but nothing consumes them: the panel cannot define a node's storage, and Wings, the broker, and the game executor never learn where the node is supposed to keep its data.

## What Changes

- A node carries one panel-defined **storage path** (an absolute host directory, default `/var/lib/leaf`) that the admin sets in the node form. The panel derives the node's data roots (`volumes`, `backups`, `archives`, `temp`, `media`) under that path and pushes them as the desired `data_roots` subsystem.
- The node agent renders the Wings runtime configuration from the applied data roots on every apply — data, backup, archive, temp, log, passwd, and machine-id paths all come from the roots — instead of a static template with baked-in host paths, and restarts Wings when the rendered configuration changes.
- The Docker policy broker's allowed roots and the game executor's data and workload roots come from the applied data roots; their hardcoded `/var/lib/pelican` defaults are removed.
- The node services mount the node storage path at the same absolute path, so the host Docker daemon resolves every game-container bind source and the host Incus daemon sees the same directory. `just node-up` reads the node's storage path from the panel and exports it for compose.
- **BREAKING** The `/var/lib/pelican` and `/tmp/pelican` host binds, the hardcoded path block in `docker/wings-config.yml`, the `PELICAN_DIRS` chown in `scripts/setup-host.sh`, and the `node-up` guard on those paths are removed. Existing hosts keep their data by setting the node's storage path to `/var/lib/pelican` (or move it under the new path).
- The admin node screen shows the storage path and each data root with its observed health, and edits the storage path in the node edit sheet.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `node-configuration`: data roots are derived from the node's panel-defined storage path, the node creates and probes them, and a root outside the storage path is rejected.
- `node-runtime`: Wings, the Docker policy broker, and the game executor take their paths from the applied data roots; the node services mount the storage path at the same absolute path; bring-up no longer chowns per-purpose raw host paths.
- `nodes`: the node carries a storage path, the configuration document carries the derived data roots, and updating the storage path saves and pushes a desired revision.
- `interface`: the admin node detail screen shows the storage path and data roots, and the node edit sheet edits the storage path.

## Impact

- Panel: node entity, storage migration, node create/update DTOs, node configuration document, audit properties.
- Agent: Wings config rendering from data roots, config publication to the broker and game executor, Wings restart on change.
- Node executors: `docker-policy-broker` allowed roots, `game-executor` data and workload roots.
- Deployment: `docker-compose.yml` node services, `docker/wings-config.yml`, `docker/node-entrypoint.sh`, `docker/images.Dockerfile`, `justfile` (`node-up`), `scripts/setup-host.sh`.
- Frontend: admin node detail screen and node edit sheet.
- Docs: `docs/agents/environment.md`, `docs/agents/node.md`, `docs/agents/rest-api.md`.
