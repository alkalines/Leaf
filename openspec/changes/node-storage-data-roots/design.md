# Design

## Context

The node's desired configuration already carries `DataRoot { name, path, purposes, reserve_bytes }` (`backend/crates/node/node-config/src/document.rs:19-55`), and the agent's `DataRootsApplier` creates and probes those directories (`backend/bins/agent/src/config_apply.rs:47-103`). Nothing else consumes them: Wings' config comes from the static `docker/wings-config.yml`, the Docker policy broker and the game executor read fixed env defaults (`/var/lib/pelican/...`), and the compose file binds `/var/lib/pelican` and `/tmp/pelican` from the host so the host Docker daemon can resolve game-container bind sources. That is why `scripts/setup-host.sh` and `just node-up` had to chown those host directories by hand.

The panel owns the node's configuration revisions (`app-nodes::update_desired_config`) but exposes no admin surface to define data roots or a storage path.

Constraints that shape the approach:

- The host Docker daemon resolves game-container bind sources on the host, and host Incus uses host paths directly, so any path Wings or the Incus executor writes must be the same absolute path on the host and inside the node container.
- Wings, the agent, and the game executor run as one uid (`10005`), because the `0600` node-local credential file is shared between the agent and Wings.
- The node agent has no host filesystem authority beyond its volumes and the mounted node storage path.

## Goals / Non-Goals

**Goals:**

- One panel-owned storage path per node; every node data path is derived from it.
- Wings, the Docker policy broker, and the game executor read their paths from the applied data roots.
- A fresh host needs only one directory owned by the node uid; no per-purpose chown, no hardcoded `/var/lib/pelican` or `/tmp/pelican`.

**Non-Goals:**

- Changing how Incus pools are created or where the Incus daemon stores its own state.
- Per-root free-form paths in the admin UI (the storage path is the single input; roots are derived).
- Moving the Wings process into the game executor (the standalone `wings` service stays).

## Decisions

- **One storage path on the node.** The node resource gains `storage_path: String` (absolute host directory, default `/var/lib/leaf`). Validation rejects relative paths, `/`, and system directories (`/etc`, `/usr`, `/bin`, `/sbin`, `/lib`, `/root`, `/proc`, `/sys`, `/dev`, `/var/lib/docker`, `/var/lib/incus`). Alternatives rejected: a free-form path per data root (more surface, and the node stack only needs one shared path for container visibility); a Docker named volume (the host Incus daemon needs a real host directory).
- **Data roots derived by the panel.** For each purpose (`volumes`, `backups`, `archives`, `temp`, `media`) the panel emits a root named after the purpose at `<storage_path>/<purpose>` into the desired `data_roots` subsystem. The node's existing `DataRoot` wire model is unchanged. The node validates that every root path is inside its configured storage path and rejects the document otherwise.
- **Same-path mount.** Every node service that touches node data mounts the node storage path at the same absolute path (`${LEAF_NODE_STORAGE_PATH}:${LEAF_NODE_STORAGE_PATH}` in compose). `just node-up` reads the node's `storage_path` from the panel database, seeds the dev default when absent, and exports `LEAF_NODE_STORAGE_PATH` before `compose up`. The node image no longer creates `/var/lib/pelican` directories; the agent creates the root directories on apply as the node uid.
- **Wings config rendered by the agent.** The agent composes the Wings runtime configuration from the base template (`docker/wings-config.yml` non-path settings) plus the applied data roots and the node-local credential, and writes it to the wings config volume on every apply. Mapping: `system.root_directory` and `system.data` = volumes root; `backup_directory` = backups root; `archive_directory` = archives root; `tmp_directory` = temp root; `log_directory` = `<volumes>/.leaf/logs`; `user.passwd.directory` = `<volumes>/.leaf/etc`; `machine_id.directory` = `<volumes>/.leaf/etc/machine-id`. The wings entrypoint runs Wings on the rendered file and restarts it when its digest changes. Alternatives rejected: substituting paths at container start (the container cannot know the panel's roots); the static template with environment overrides (Wings has no such overrides for every path).
- **Broker and game executor follow the applied roots.** The agent writes the applied allowed roots into the docker-broker-ipc volume as a policy file the broker re-reads per request and fails closed when absent, and sends the data and workload roots to the game executor over its existing game IPC socket. The static `LEAF_DOCKER_ALLOWED_ROOTS`, `LEAF_GAME_DATA_ROOT`, and `LEAF_GAME_WORKLOAD_ROOTS` defaults are removed. Alternatives rejected: executors reading the node config volume (they do not mount it and it would widen their mounts); re-reading environment on restart (the agent applies changes live).
- **One-time ownership.** The storage path must be owned by the node data uid (`10005`). `scripts/setup-host.sh` creates the dev default `/var/lib/leaf` owned by that uid; `just node-up` checks the path is a directory owned by that uid and names the storage path and the setup step when it is not. This replaces the five-directory chown.

## Risks / Trade-offs

- Existing hosts keep game data under `/var/lib/pelican`; setting the node's storage path to `/var/lib/pelican` preserves it without a move, and the panel's existing root migration handles a later move. → Document both paths in `docs/agents/environment.md`.
- A storage path the node cannot create directories in makes the data-roots apply fail; the panel shows the root unavailable with the reason and placement stops. → Reuse the existing apply failure and root-health reporting; surface the reason in the node detail screen.
- Restarting Wings on a data-root change briefly interrupts the Wings API; running game containers keep running because they are Docker containers owned by the host daemon. → Acceptable for a storage change; the restart only happens when the rendered configuration digest changes.
- Existing node rows have no `storage_path`; the migration backfills `/var/lib/leaf`. → Migration task; dev stacks seed the path from `LEAF_NODE_STORAGE_PATH`.
- The broker policy file is new state in the IPC volume; a broker started before the agent applies has no roots and refuses every mount. → Fail closed is intended; the broker reports the missing policy as its refusal reason.

## Migration Plan

1. Backfill `nodes.storage_path = '/var/lib/leaf'` for existing rows.
2. On an existing dev host, either `sudo chown -R 10005:10005 /var/lib/pelican` and set the node's storage path to `/var/lib/pelican`, or set it to `/var/lib/leaf` and create that directory owned by `10005` (`scripts/setup-host.sh` does it).
3. Roll back by restoring the previous compose binds and template; the panel's storage path field is additive.

## Open Questions

None.
